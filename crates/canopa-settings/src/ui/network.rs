//! The Network page: a status line, airplane mode, Wi-Fi (one row per
//! network; a click connects, or asks for a password inside the row), wired
//! links, VPNs and a hotspot, each opening a details subpage
//! ([`details`]). NetworkManager's questions for secrets appear at the top.
//! Changes apply at once. On iwd and systemd-networkd the page keeps its
//! shape without what needs NetworkManager. What the rows list and do comes
//! from [`crate::network::model`].
mod details;

use super::{Message, State, focus, kit, live_page::LivePage, pick, toggle};
use crate::{
    live::{Event, LiveAction},
    network::{
        Backend, IwdAction, ManagerState, NetworkAction, NetworkService, NetworkState, Question,
        choose_file,
        model::{self, Click, Link, NetworkLink, RouteStep, Source, Subpage, WifiId, WifiRow},
    },
};
use canopa_services::network::{
    manager::{
        Change, Connection, ConnectionKind, DeviceKind, IpConfig, Metered, Proxy, Security, Target,
    },
    profiles::{EapMethod, Enterprise, Peer, Phase2, SecretStorage, WifiSecurity, WireGuard},
    wifi::passphrase_is_valid,
};
use canopa_ui::{
    accessibility::{Node, semantic},
    direction,
    network_glyphs::Glyph,
};
use iced::{
    Alignment, Element, Length, Task, Theme,
    widget::{column, container, svg, text, text_input},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) type NetworkPage = LivePage<NetworkService>;

pub(super) fn message(event: Event<NetworkService>) -> Message {
    Message::Network(event)
}

fn apply(action: NetworkAction) -> Message {
    message(Event::Apply(action))
}

fn edit(edit: Edit) -> Message {
    Message::NetworkForm(edit)
}

/// Where a form inside the Wi-Fi card starts: at the rows' text column.
const FORM_INSET: iced::Padding = iced::Padding {
    top: 0.0,
    right: 8.0,
    bottom: 6.0,
    left: 38.0,
};
/// The width of a row's chevron button, kept free on rows without one.
const CHEVRON: f32 = 28.0;
/// How long entering or leaving a subpage slides.
const SLIDE: Duration = Duration::from_millis(180);
/// How far a subpage slides in, in logical pixels.
const SLIDE_DISTANCE: f32 = 24.0;

/// A text field the page's forms hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Ssid,
    Password,
    Identity,
    Anonymous,
    Ca,
    Domain,
    ClientCertificate,
    PrivateKey,
    KeyPassword,
    Ip4Address,
    Ip4Gateway,
    Ip4Dns,
    Ip6Address,
    Ip6Gateway,
    Ip6Dns,
    Proxy,
    WgName,
    WgPrivate,
    WgAddress,
    WgDns,
    WgPeer,
    WgEndpoint,
    WgAllowed,
    HotspotSsid,
    HotspotPassword,
}

/// A choice the page's forms hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Security,
    Method,
    Phase2,
    Ip4,
    Ip6,
    Proxy,
}

/// The join form that is open: inside a network's row, or for a hidden one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Join {
    Row(WifiId),
    Hidden,
}

/// A deep link waiting for its network to show up.
#[derive(Clone, Debug)]
struct PendingRoute {
    link: NetworkLink,
    since: Instant,
    /// A station was seen scanning since the link arrived.
    saw_scan: bool,
    /// It arrived, or was due, while a join was tried: its wait starts
    /// when the attempt ends.
    deferred: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Edit {
    Text(Field, String),
    /// A choice by its identifier (see the constants below), never its label.
    Choose(Pick, String),
    Answer(String, String),
    Remember(bool),
    /// A Wi-Fi row was clicked.
    Row(WifiId),
    /// Connect from a network's details: at once when it is saved or open,
    /// otherwise back in the list with its join form open.
    Join(WifiId),
    JoinHidden,
    CloseJoin,
    SubmitJoin,
    ShowAll,
    /// Open a subpage, or go back to the list.
    Open(Option<Subpage>),
    /// Show or hide the ways to add a VPN.
    AddVpn(bool),
    WireGuard(bool),
    SubmitWireGuard,
    /// Choose a VPN file to import.
    Import,
    Imported(Option<PathBuf>),
    StartHotspot,
    SubmitAnswer,
    ChooseFile(Field),
    FileChosen(Field, Option<PathBuf>),
    ApplyIp(&'static str),
    ApplyProxy,
    /// Read a saved Wi-Fi profile's password to share it, by settings path.
    Share(String),
    /// A password reply, for the share request it answers.
    Shared(u64, String, Result<Option<String>, String>),
    RevealPassword,
    /// Hide the shared code, dropping the password read for it.
    HideShare,
    /// Show or hide what a password field holds.
    RevealField,
    /// Copy a value; the button with this focus id confirms it.
    Copy(String, String),
    /// A deep link waited long enough.
    RouteExpired,
    /// Escape: close the open form, or leave the subpage.
    Escape,
    Frame(Instant),
}

// Choices are held by these stable identifiers and shown through their
// translated labels.
const SECURITY: [&str; 4] = ["open", "personal", "sae", "enterprise"];
const METHODS: [(&str, EapMethod); 3] = [
    ("peap", EapMethod::Peap),
    ("ttls", EapMethod::Ttls),
    ("tls", EapMethod::Tls),
];
const PHASE2: [(&str, Phase2); 5] = [
    ("MSCHAPv2", Phase2::Mschapv2),
    ("PAP", Phase2::Pap),
    ("GTC", Phase2::Gtc),
    ("MSCHAP", Phase2::Mschap),
    ("CHAP", Phase2::Chap),
];
/// NetworkManager's address methods.
const IP_METHODS: [&str; 3] = ["auto", "manual", "disabled"];
const PROXY: [&str; 3] = ["none", "auto", "manual"];
const METERED: [Metered; 3] = [Metered::Automatic, Metered::Yes, Metered::No];

fn security_choice(id: &str) -> String {
    match id {
        "open" => fl!("settings-network-security-open"),
        "sae" => fl!("settings-network-security-sae"),
        "enterprise" => fl!("settings-network-security-enterprise"),
        _ => fl!("settings-network-security-personal"),
    }
}

fn method_label(id: &str) -> String {
    match id {
        "peap" => "PEAP".into(),
        "ttls" => "TTLS".into(),
        _ => fl!("settings-network-eap-tls"),
    }
}

fn ip_label(family: &str, id: &str) -> String {
    match (family, id) {
        ("ipv4", "auto") => fl!("settings-network-ip-dhcp"),
        (_, "auto") => fl!("settings-network-ip-auto"),
        (_, "manual") => fl!("settings-network-ip-manual"),
        _ => fl!("settings-network-ip-disabled"),
    }
}

fn proxy_label(id: &str) -> String {
    match id {
        "auto" => fl!("settings-network-proxy-auto"),
        "manual" => fl!("settings-network-proxy-manual"),
        _ => fl!("settings-network-proxy-none"),
    }
}

fn metered_label(metered: Metered) -> String {
    match metered {
        Metered::Yes => fl!("settings-network-metered-yes"),
        Metered::No => fl!("settings-network-metered-no"),
        _ => fl!("settings-network-metered-auto"),
    }
}

/// The network name and what the row's glyphs and status convey.
fn wifi_row_label(
    name: &str,
    security: Security,
    bars: Option<u8>,
    status: Option<&str>,
) -> String {
    let mut parts = vec![
        name.to_owned(),
        if security == Security::Open {
            fl!("settings-network-a11y-open")
        } else {
            fl!("settings-network-a11y-secured")
        },
    ];
    if let Some(bars) = bars {
        parts.push(match bars {
            4 => fl!("settings-network-signal-strong"),
            3 => fl!("settings-network-signal-good"),
            2 => fl!("settings-network-signal-fair"),
            _ => fl!("settings-network-signal-weak"),
        });
    }
    parts.extend(status.map(str::to_owned));
    parts.join(", ")
}

/// Identifiers with their labels, for [`pick`].
fn options(ids: &[&str], label: impl Fn(&str) -> String) -> Vec<(String, String)> {
    ids.iter().map(|id| ((*id).to_owned(), label(id))).collect()
}

/// An entering or leaving subpage, while it slides.
#[derive(Clone, Copy, Debug)]
struct Slide {
    start: Instant,
    now: Instant,
    /// Into a subpage (from the trailing side) or back out of it.
    forward: bool,
}

/// An unchanged password draft was submitted, possibly to answer an agent request.
struct PasswordSubmission {
    answered_question: Option<u64>,
}

/// The page's unsaved form input and where it is. Secrets typed here go
/// to the network daemons and are cleared when a form closes.
#[derive(Default)]
pub(super) struct NetworkForms {
    text: HashMap<Field, String>,
    security: String,
    method: String,
    phase2: String,
    ip4: String,
    ip6: String,
    proxy: String,
    remember: bool,
    join: Option<Join>,
    /// Why the join form's password was not sent (checked here first).
    join_error: Option<String>,
    password_submission: Option<PasswordSubmission>,
    /// The open password field shows what it holds.
    reveal_field: bool,
    /// Every network in range is listed, not only the first few.
    show_all: bool,
    subpage: Option<Subpage>,
    /// The subpage left last, whose row takes the focus back.
    left: Option<Subpage>,
    add_vpn: bool,
    wireguard: bool,
    answers: HashMap<String, String>,
    /// A deep link waiting for its network.
    route: Option<PendingRoute>,
    /// A shared network's password, by connection path, once read.
    shared: Option<(String, Result<Option<String>, String>)>,
    reveal: bool,
    /// The focus id of the Copy button used last, which confirms it.
    copied: Option<String>,
    slide: Option<Slide>,
    /// The last animation frame, which turns the joining row's spinner.
    frame: Option<Instant>,
    /// Where a deep link still means to land once its form shows.
    landing: Option<Landing>,
    /// The control that opened the subpage, which takes the focus back.
    opener: Option<String>,
    /// The share request whose password reply may still be shown.
    share_request: u64,
}

impl NetworkForms {
    fn get(&self, field: Field) -> &str {
        self.text.get(&field).map_or("", String::as_str)
    }
    fn set(&mut self, field: Field, value: &str) {
        self.text.insert(field, value.to_owned());
    }
    pub(super) fn clear_secrets(&mut self) {
        for field in [Field::Password, Field::KeyPassword, Field::WgPrivate] {
            self.text.remove(&field);
        }
        self.answers.clear();
        self.shared = None;
        // A password still being read belongs to a request now ended.
        self.share_request += 1;
        self.reveal = false;
        self.reveal_field = false;
        self.join_error = None;
        self.password_submission = None;
    }
    /// A form or a subpage that Escape closes is open.
    pub(super) fn escapable(&self) -> bool {
        self.join.is_some() || self.add_vpn || self.wireguard || self.subpage.is_some()
    }
    /// A subpage is sliding in or out.
    pub(super) fn sliding(&self) -> bool {
        self.slide.is_some()
    }
    /// The page leaves Network: a waiting deep link no longer applies.
    pub(super) fn forget_route(&mut self) {
        self.route = None;
        self.landing = None;
    }
    /// A focus context for the subpage, and the control that takes the
    /// focus when it changes: the way back, or the row of the subpage left.
    pub(super) fn focus(&self) -> (String, String) {
        let context = format!("{:?}", self.subpage);
        let target = match (&self.subpage, &self.left) {
            (Some(_), _) => "network-back".into(),
            (None, Some(left)) => self.opener.clone().unwrap_or_else(|| subpage_key(left)),
            (None, None) => String::new(),
        };
        (context, target)
    }
}

/// The focus id of the control that opens `subpage`.
fn subpage_key(subpage: &Subpage) -> String {
    match subpage {
        Subpage::Wifi(id) => format!("network-details-{}", id.control()),
        Subpage::Ethernet(interface) => format!("network-ethernet-{interface}"),
        Subpage::Vpn(uuid) => format!("network-vpn-details-{uuid}"),
        Subpage::Hotspot => "network-hotspot-details".into(),
        Subpage::Known => "network-known".into(),
    }
}

fn list(text: &str) -> Vec<String> {
    text.split([',', ' '])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

fn muted<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(label)
        .size(kit::size::BODY)
        .style(canopa_ui::muted)
        .into()
}

/// A network glyph in the page's text colour, or the accent while in use.
fn glyph<'a>(glyph: Glyph, size: f32, tint: kit::Tint) -> Element<'a, Message> {
    kit::svg_glyph(glyph.source(), size, tint)
}

/// A button with a focus id of its own, for rows with repeated labels.
fn row_button<'a>(
    id: String,
    label: String,
    message: Option<Message>,
    treatment: kit::Treatment,
) -> Element<'a, Message> {
    semantic(
        Node::button(label.clone())
            .key(id.clone())
            .disabled(message.is_none())
            .on_click(message.clone()),
        focus::control(
            id,
            message.clone(),
            None,
            None,
            false,
            iced::widget::button(text(label))
                .on_press_maybe(message)
                .style(move |theme, status| kit::button_style(theme, status, treatment))
                .padding([6, 14]),
        ),
    )
}

/// A quiet borderless action such as "Copy" or "Add VPN…".
fn link_button<'a>(id: String, label: String, message: Message) -> Element<'a, Message> {
    padded_link(id, label, message, [3, 6])
}

/// A [`link_button`] whose text starts at its own edge, to align with text
/// above it.
fn flush_link<'a>(id: String, label: String, message: Message) -> Element<'a, Message> {
    padded_link(id, label, message, [3, 0])
}

fn padded_link<'a>(
    id: String,
    label: String,
    message: Message,
    padding: [u16; 2],
) -> Element<'a, Message> {
    semantic(
        Node::button(label.clone())
            .key(id.clone())
            .on_click(Some(message.clone())),
        focus::control(
            id,
            Some(message.clone()),
            None,
            None,
            false,
            iced::widget::button(text(label).size(kit::size::CAPTION).style(|theme: &Theme| {
                text::Style {
                    color: Some(canopa_ui::colors(theme).accent),
                }
            }))
            .on_press(message)
            .style(|theme, status| kit::button_style(theme, status, kit::Treatment::Flat))
            .padding(padding),
        ),
    )
}

/// A row's chevron: the way into its details.
fn chevron<'a>(id: String, label: String, message: Message) -> Element<'a, Message> {
    semantic(
        Node::button(label)
            .key(id.clone())
            .on_click(Some(message.clone())),
        focus::control(
            id,
            Some(message.clone()),
            None,
            None,
            false,
            iced::widget::button(kit::glyph("chevron-right", 16.0, kit::Tint::Muted))
                .on_press(message)
                .style(|theme, status| kit::button_style(theme, status, kit::Treatment::Flat))
                .padding([2, 6]),
        ),
    )
}

/// A chevron drawn in the column of the rows' chevron buttons, for rows
/// that are one button. Every card's chevrons share one column: 8 px in
/// from the row's edge, [`CHEVRON`] wide.
pub(super) fn trailing_chevron<'a>() -> Element<'a, Message> {
    container(kit::glyph("chevron-right", 16.0, kit::Tint::Muted))
        .width(CHEVRON)
        .center_x(CHEVRON)
        .into()
}

/// The glyph slot of a network being joined: an arc that turns while
/// frames arrive (none with reduced motion).
fn spinner<'a>(frame: Option<Instant>) -> Element<'a, Message> {
    const SOURCE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round"><circle cx="12" cy="12" r="8" opacity="0.25"/><path d="M12 4a8 8 0 0 1 8 8"/></svg>"#;
    // One turn every 0.9 s, from a fixed origin so frames agree.
    let turn = frame.map_or(0.0, |frame| {
        let origin = *SPIN_ORIGIN.get_or_init(Instant::now);
        frame.duration_since(origin).as_secs_f32() / 0.9
    });
    svg(svg::Handle::from_memory(SOURCE.as_bytes()))
        .width(18)
        .height(18)
        .rotation(iced::Radians(turn.fract() * std::f32::consts::TAU))
        .style(|theme: &Theme, _| svg::Style {
            color: Some(canopa_ui::colors(theme).accent),
        })
        .into()
}

/// When spinners started turning, shared by every frame.
static SPIN_ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// A network's name, with its state as a quiet suffix ("Home · Connected");
/// the network in use stands out in a medium weight.
pub(super) fn named<'a>(
    name: &str,
    suffix: Option<(String, bool)>,
    current: bool,
) -> Element<'a, Message> {
    let mut words = vec![
        text(name.to_owned())
            .size(kit::size::BODY)
            .font(if current {
                kit::strong_font(iced::font::Weight::Medium)
            } else {
                kit::font()
            })
            .into(),
    ];
    if let Some((suffix, warning)) = suffix {
        words.push(
            text(format!(" · {suffix}"))
                .size(kit::size::BODY)
                .style(move |theme: &Theme| text::Style {
                    color: Some(if warning {
                        canopa_ui::colors(theme).warning
                    } else {
                        canopa_ui::colors(theme).muted
                    }),
                })
                .into(),
        );
    }
    direction::row(words).into()
}

/// The lock of a secured network, or its empty column.
pub(super) fn lock_slot<'a>(security: Security) -> Element<'a, Message> {
    if security == Security::Open {
        iced::widget::space().width(14).into()
    } else {
        glyph(Glyph::Lock, 14.0, kit::Tint::Muted)
    }
}

/// A switch without a label of its own; `label` names it for assistive
/// technology.
fn bare_switch<'a>(
    id: String,
    label: String,
    value: bool,
    message: Message,
) -> Element<'a, Message> {
    inert_switch(id, label, value, Some(message))
}

/// A [`bare_switch`] that is inert, and drawn so, while `message` is `None`
/// (a join is tried), for the pointer, the keyboard and assistive technology.
fn inert_switch<'a>(
    id: String,
    label: String,
    value: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    semantic(
        Node::switch(label, value)
            .key(id.clone())
            .disabled(message.is_none())
            .on_click(message.clone()),
        focus::control(
            id,
            message.clone(),
            None,
            None,
            false,
            iced::widget::toggler(value)
                .size(20)
                .on_toggle_maybe(message.map(|message| move |_| message.clone()))
                .style(kit::switch_style),
        ),
    )
}

/// A row that is one button: a glyph, a title with an optional quiet
/// subtitle, and trailing parts such as a lock or a chevron.
fn button_row<'a>(
    id: String,
    label: String,
    lead: Element<'a, Message>,
    words: Element<'a, Message>,
    trailing: Vec<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    inert_row(id, label, lead, words, trailing, Some(message), false)
}

/// A [`button_row`] that does nothing while `message` is `None` (another
/// action is under way): without hover, and disabled for the pointer, the
/// keyboard and assistive technology alike. `dim` quiets its text; the row
/// being joined and the row in use keep full contrast.
fn inert_row<'a>(
    id: String,
    label: String,
    lead: Element<'a, Message>,
    words: Element<'a, Message>,
    trailing: Vec<Element<'a, Message>>,
    message: Option<Message>,
    dim: bool,
) -> Element<'a, Message> {
    let mut parts = vec![lead, container(words).width(Length::Fill).into()];
    parts.extend(trailing);
    semantic(
        Node::button(label)
            .key(id.clone())
            .disabled(message.is_none())
            .on_click(message.clone()),
        focus::control(
            id,
            message.clone(),
            None,
            None,
            false,
            iced::widget::button(direction::row(parts).spacing(12).align_y(Alignment::Center))
                .on_press_maybe(message)
                .width(Length::Fill)
                .style(move |theme, status| {
                    if status == iced::widget::button::Status::Disabled {
                        // The row's own look, no box; its text dimmed if asked.
                        let mut style = kit::button_style(
                            theme,
                            iced::widget::button::Status::Active,
                            kit::Treatment::Flat,
                        );
                        if dim {
                            style.text_color = canopa_ui::colors(theme).muted;
                        }
                        style
                    } else {
                        kit::button_style(theme, status, kit::Treatment::Flat)
                    }
                })
                .padding([6, 8]),
        ),
    )
}

/// A title over a quiet subtitle.
fn titled<'a>(title: String, subtitle: Option<String>) -> Element<'a, Message> {
    let mut words = column![
        text(title)
            .size(kit::size::BODY)
            .width(Length::Fill)
            .align_x(direction::text_start())
    ]
    .spacing(2);
    if let Some(subtitle) = subtitle.filter(|subtitle| !subtitle.is_empty()) {
        words = words.push(kit::caption(subtitle));
    }
    words.into()
}

/// A section of the page: its title (with an optional trailing control)
/// above a card of rows, then footnotes.
fn section<'a>(
    title: String,
    trailing: Option<Element<'a, Message>>,
    rows: Vec<Element<'a, Message>>,
    notes: Vec<String>,
) -> Element<'a, Message> {
    section_with(title, trailing, kit::rows(rows), notes)
}

/// A [`section`] whose card holds `body` as built.
fn section_with<'a>(
    title: String,
    trailing: Option<Element<'a, Message>>,
    body: Element<'a, Message>,
    notes: Vec<String>,
) -> Element<'a, Message> {
    let mut head = vec![semantic(
        Node::heading(title.clone(), 2),
        kit::section_heading(title.clone()),
    )];
    head.extend(trailing);
    let mut body = column![
        direction::row(head).spacing(12).align_y(Alignment::Center),
        container(body)
            .padding(kit::ROW_PADDING)
            .width(Length::Fill)
            .style(kit::card),
    ]
    .spacing(10);
    for note in notes {
        body = body.push(kit::footnote(note));
    }
    semantic(Node::group(title), body)
}

/// A quiet break between groups of rows in one card: a slightly firmer
/// divider with more air than the rows' own.
fn group_break<'a>() -> Element<'a, Message> {
    container(iced::widget::rule::horizontal(1).style(|theme: &Theme| {
        let p = canopa_ui::colors(theme);
        iced::widget::rule::Style {
            color: kit::blend(kit::hairline(theme), p.border, 0.5),
            ..kit::divider(theme)
        }
    }))
    .padding([10, 0])
    .into()
}

/// A card of rows without a title.
fn card<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    container(kit::rows(rows))
        .padding(kit::ROW_PADDING)
        .width(Length::Fill)
        .style(kit::card)
        .into()
}

/// How a password field looks: with an eye button that shows what it holds
/// (`reveal`, `Some(shown)`), and read-only while a join is tried.
#[derive(Clone, Copy, Debug, Default)]
struct FieldLook {
    reveal: Option<bool>,
    read_only: bool,
}

impl FieldLook {
    fn revealable(shown: bool) -> Self {
        Self {
            reveal: Some(shown),
            read_only: false,
        }
    }
}

/// A password field. With `reveal` (`Some(shown)`), an eye button at its
/// trailing edge shows or hides what it holds. While `read_only` (a join
/// being tried) it keeps its text and the focus but looks dimmed, without
/// the focus ring.
fn secret<'a>(
    id: &str,
    label: Option<String>,
    placeholder: String,
    value: &str,
    change: impl Fn(String) -> Message + 'a,
    submit: Option<Message>,
    look: FieldLook,
) -> Element<'a, Message> {
    let FieldLook { reveal, read_only } = look;
    let name = label.clone().unwrap_or_else(|| placeholder.clone());
    let mut input = text_input(&placeholder, value)
        .id(format!("network-{id}"))
        .secure(reveal != Some(true))
        .on_input(change)
        .align_x(direction::start())
        .padding(direction::padding(
            6.0,
            if reveal.is_some() { 40.0 } else { 12.0 },
            6.0,
            12.0,
        ))
        .style(move |theme: &Theme, status| {
            if read_only {
                kit::text_input_style(theme, text_input::Status::Disabled)
            } else {
                kit::text_input_style(theme, status)
            }
        });
    if let Some(submit) = submit {
        input = input.on_submit(submit);
    }
    let input: Element<'a, Message> = match reveal {
        None => input.into(),
        Some(shown) => {
            let label = if shown {
                fl!("settings-network-hide-password")
            } else {
                fl!("settings-network-show-password")
            };
            let key = format!("network-{id}-reveal");
            let eye = semantic(
                Node::button(label)
                    .key(key.clone())
                    .on_click(Some(edit(Edit::RevealField))),
                focus::control(
                    key,
                    Some(edit(Edit::RevealField)),
                    None,
                    None,
                    false,
                    iced::widget::button(glyph(
                        if shown { Glyph::Conceal } else { Glyph::Reveal },
                        16.0,
                        kit::Tint::Muted,
                    ))
                    .on_press(edit(Edit::RevealField))
                    .style(|theme, status| kit::button_style(theme, status, kit::Treatment::Flat))
                    .padding(5),
                ),
            );
            iced::widget::stack![
                input,
                container(eye)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(direction::end())
                    .align_y(iced::alignment::Vertical::Center)
                    .padding(direction::padding(0.0, 4.0, 0.0, 0.0)),
            ]
            .into()
        }
    };
    let mut field = column![].spacing(7).width(Length::Fill);
    if let Some(label) = label {
        field = field.push(text(label));
    }
    // The secret itself never enters the accessibility tree: only its length.
    semantic(
        Node::new(canopa_ui::accessibility::Role::PasswordInput)
            .label(name)
            .value("•".repeat(value.chars().count()))
            .key(format!("network-{id}-field")),
        field.push(input),
    )
}

fn text_field<'a>(forms: &NetworkForms, field: Field, label: String) -> Element<'a, Message> {
    super::field(
        format!("network-{field:?}").to_lowercase(),
        label,
        forms.get(field),
        move |value| edit(Edit::Text(field, value)),
    )
}

/// The Wi-Fi device's path, from NetworkManager.
fn wifi_device(state: &ManagerState) -> Option<&str> {
    state
        .overview
        .devices
        .iter()
        .find(|device| device.kind == DeviceKind::Wifi)
        .map(|device| device.path.as_str())
}

/// The saved NetworkManager connection a subpage edits.
fn subpage_connection<'a>(state: &'a NetworkState, subpage: &Subpage) -> Option<&'a Connection> {
    let manager = state.manager()?;
    match subpage {
        Subpage::Wifi(id) => {
            model::wifi_details(state, id).and_then(|details| match details.saved?.source {
                model::Saved::Manager(connection) => Some(connection),
                model::Saved::Iwd(_) => None,
            })
        }
        Subpage::Ethernet(interface) => model::wired(state)
            .into_iter()
            .find(|link| link.interface == *interface)
            .and_then(|link| link.connection),
        Subpage::Vpn(uuid) => manager
            .overview
            .connections
            .iter()
            .find(|c| c.uuid == *uuid),
        Subpage::Hotspot => hotspot(manager),
        Subpage::Known => None,
    }
}

/// The hotspot profile: the active one, or the last saved.
fn hotspot(state: &ManagerState) -> Option<&Connection> {
    let hotspots =
        state.overview.connections.iter().filter(|connection| {
            matches!(connection.kind, ConnectionKind::Wifi { hotspot: true, .. })
        });
    hotspots
        .clone()
        .find(|connection| connection.active.is_some())
        .or_else(|| hotspots.clone().next_back())
}

impl State {
    /// Show a deep link's network, now or once a scan finds it
    /// ([`model::ROUTE_WAIT`] at most). The returned task ends the wait.
    pub(super) fn deep_link(&mut self, link: NetworkLink) -> Task<Message> {
        // A join being tried keeps its form, progress and retry: the link
        // waits for it to end.
        let busy = self.join_busy();
        let forms = &mut self.network_forms;
        if !busy {
            forms.subpage = None;
            forms.join = None;
        }
        forms.route = Some(PendingRoute {
            link,
            since: Instant::now(),
            saw_scan: false,
            deferred: busy,
        });
        Task::batch([self.resolve_route(), route_timer()])
    }

    /// Open what a waiting deep link asks for once its network is known;
    /// after a finished scan or the wait without it, stay on the list.
    fn resolve_route(&mut self) -> Task<Message> {
        if self.network_forms.route.is_some() && self.join_busy() {
            if let Some(pending) = &mut self.network_forms.route {
                pending.deferred = true;
            }
            return Task::none();
        }
        let Some(state) = self.network.live.state() else {
            return Task::none();
        };
        let Some(pending) = self.network_forms.route.as_mut() else {
            return Task::none();
        };
        // Its wait starts once a join it waited for has ended.
        let mut timer = Task::none();
        if pending.deferred {
            pending.deferred = false;
            pending.since = Instant::now();
            timer = route_timer();
        }
        let scanning = model::scanning(state);
        pending.saw_scan |= scanning;
        let step = model::route_step(
            state,
            &pending.link,
            pending.since.elapsed(),
            pending.saw_scan && !scanning,
        );
        let step = match step {
            RouteStep::Wait => Task::none(),
            RouteStep::List => {
                self.network_forms.route = None;
                Task::none()
            }
            RouteStep::Go(route) => {
                let ssid = self
                    .network_forms
                    .route
                    .take()
                    .map(|pending| pending.link.ssid)
                    .unwrap_or_default();
                let landing = landing(state, &route);
                let opened = if route.hidden {
                    let task = self.network_edit(Edit::JoinHidden);
                    self.network_forms.set(Field::Ssid, &ssid);
                    if landing == Landing::Field("network-wifi") {
                        self.network_forms.landing = Some(Landing::Field("network-ssid"));
                    }
                    task
                } else if let Some(join) = route.join {
                    // A form already open for it stays open.
                    if self.network_forms.join == Some(Join::Row(join.clone())) {
                        Task::none()
                    } else {
                        self.network_edit(Edit::Row(join))
                    }
                } else if let Some(subpage) = route.subpage {
                    self.network_edit(Edit::Open(Some(subpage)))
                } else {
                    Task::none()
                };
                // The view rebuilds before these run, so what was opened is there.
                Task::batch([opened, land(landing)])
            }
        };
        Task::batch([timer, step])
    }

    /// A join is being tried: its change is in flight, or its network is
    /// still connecting.
    fn join_busy(&self) -> bool {
        let Some(join) = &self.network_forms.join else {
            return false;
        };
        let control = match join {
            Join::Row(id) => id.control(),
            Join::Hidden => "wifi-join".into(),
        };
        if self.network.live.pending(&control).is_some() {
            return true;
        }
        let Join::Row(id) = join else {
            return false;
        };
        self.network.live.state().is_some_and(|state| {
            model::wifi_rows(state)
                .iter()
                .any(|row| row.id == *id && row.link == Link::Connecting)
        })
    }

    /// Whether the page animates: a subpage slides, or a network is being
    /// joined (its spinner turns, unless motion is reduced).
    pub(super) fn network_animating(&self) -> bool {
        if self.network_forms.sliding() {
            return true;
        }
        if self.personal.value.values.reduced_motion {
            return false;
        }
        self.network.live.state().is_some_and(|state| {
            model::wifi_rows(state).iter().any(|row| {
                row.link == Link::Connecting
                    || (!row.link.in_use()
                        && self.network.live.pending(&row.id.control()).is_some())
            })
        })
    }

    /// Follow a page event after the live page took it: close a join form
    /// once its network is in use, and resolve a waiting deep link.
    pub(super) fn network_event(&mut self, event: &Event<NetworkService>) -> Task<Message> {
        let forms = &mut self.network_forms;
        match event {
            // A hidden network has no row to watch: its reply closes it.
            Event::Applied(action, Ok(_))
                if forms.join == Some(Join::Hidden) && action.control() == "wifi-join" =>
            {
                forms.join = None;
                forms.clear_secrets();
            }
            Event::Applied(
                NetworkAction::Forget(_) | NetworkAction::Iwd(IwdAction::Forget(_)),
                Ok(_),
            ) => {
                if matches!(forms.subpage, Some(Subpage::Vpn(_) | Subpage::Hotspot)) {
                    forms.subpage = None;
                }
            }
            _ => {}
        }
        // NetworkManager accepts a new profile before it knows whether the
        // password works, then asks again through the agent: the form stays
        // open until the network is in use.
        if let (Some(Join::Row(id)), Some(state)) = (&forms.join, self.network.live.state())
            && model::wifi_rows(state)
                .iter()
                .any(|row| row.id == *id && row.link.in_use())
        {
            forms.join = None;
            forms.clear_secrets();
        }
        match event {
            // A reply either way may end a join a deep link waits for.
            Event::Loaded(Ok(_)) | Event::Changed(Ok(_)) | Event::Applied(..) => {
                Task::batch([self.resolve_route(), self.finish_landing()])
            }
            _ => Task::none(),
        }
    }

    /// Land where a deep link meant to once its form shows: the
    /// hidden-network form appears when Wi-Fi comes on.
    fn finish_landing(&mut self) -> Task<Message> {
        let forms = &mut self.network_forms;
        if forms.join != Some(Join::Hidden) {
            forms.landing = None;
            return Task::none();
        }
        match self.network.live.state() {
            Some(state) if model::wifi_on(state) => {
                forms.landing.take().map_or_else(Task::none, land)
            }
            _ => Task::none(),
        }
    }

    pub(super) fn network_edit(&mut self, change: Edit) -> Task<Message> {
        let state = self.network.live.state().cloned();
        let forms = &mut self.network_forms;
        let send = |action| Task::done(apply(action));
        match change {
            Edit::Text(field, value) => {
                // A join being tried keeps what it sends: its fields are read-only.
                if JOIN_FIELDS.contains(&field) && self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                let value: String = value.chars().take(1024).collect();
                if value == forms.get(field) {
                    return Task::none();
                }
                forms.text.insert(field, value);
                // Typing again clears the last refusal, here and in the service.
                if field == Field::Password
                    && let Some(join) = &forms.join
                {
                    forms.join_error = None;
                    forms.password_submission = None;
                    let control = match join {
                        Join::Row(id) => id.control(),
                        Join::Hidden => "wifi-join".into(),
                    };
                    if self.network.live.control(&control) != crate::live::ControlStatus::Idle {
                        return Task::done(message(Event::Dismiss(control)));
                    }
                }
            }
            Edit::Choose(pick, value) => {
                let target = match pick {
                    Pick::Security => &mut forms.security,
                    Pick::Method => &mut forms.method,
                    Pick::Phase2 => &mut forms.phase2,
                    Pick::Ip4 => &mut forms.ip4,
                    Pick::Ip6 => &mut forms.ip6,
                    Pick::Proxy => &mut forms.proxy,
                };
                *target = value;
            }
            Edit::Answer(key, value) => {
                forms.answers.insert(key, value);
            }
            Edit::Remember(value) => forms.remember = value,
            Edit::Row(id) => {
                // A join being tried keeps its form: other rows wait.
                if self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                forms.route = None;
                let Some(state) = &state else {
                    return Task::none();
                };
                let rows = model::wifi_rows(state);
                let Some(row) = rows.iter().find(|row| row.id == id) else {
                    return Task::none();
                };
                match row.click() {
                    Click::Details => {
                        // The row itself opened the details: Back returns to it.
                        let opener = format!("network-{}", id.control());
                        let task = self.network_edit(Edit::Open(Some(Subpage::Wifi(id))));
                        self.network_forms.opener = Some(opener);
                        return task;
                    }
                    Click::Connect => {
                        forms.join = None;
                        return send(connect(row));
                    }
                    click => {
                        if forms.join == Some(Join::Row(id.clone())) {
                            forms.join = None;
                            forms.clear_secrets();
                            return Task::none();
                        }
                        forms.clear_secrets();
                        forms.remember = true;
                        forms.method = METHODS[0].0.into();
                        forms.phase2 = PHASE2[0].0.into();
                        forms.security = if click == Click::Enterprise {
                            SECURITY[3]
                        } else {
                            SECURITY[1]
                        }
                        .into();
                        forms.join = Some(Join::Row(id));
                        let field = match click {
                            Click::Enterprise => "network-identity",
                            _ => "network-password",
                        };
                        return iced::widget::operation::focus(field);
                    }
                }
            }
            Edit::Join(id) => {
                let Some(state) = &state else {
                    return Task::none();
                };
                let rows = model::wifi_rows(state);
                let Some(row) = rows.iter().find(|row| row.id == id) else {
                    return Task::none();
                };
                if row.click() == Click::Connect {
                    return send(connect(row));
                }
                let _ = self.network_edit(Edit::Open(None));
                return self.network_edit(Edit::Row(id));
            }
            Edit::JoinHidden => {
                if self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                forms.route = None;
                forms.clear_secrets();
                forms.remember = true;
                forms.security = SECURITY[1].into();
                forms.method = METHODS[0].0.into();
                forms.phase2 = PHASE2[0].0.into();
                forms.set(Field::Ssid, "");
                forms.join = Some(Join::Hidden);
                return iced::widget::operation::focus("network-ssid");
            }
            Edit::CloseJoin => {
                // Cancel and Escape wait for an attempt to end.
                if self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                // The focus goes back to the row the form opened from.
                let origin = match &forms.join {
                    Some(Join::Row(id)) => Some(format!("network-{}", id.control())),
                    Some(Join::Hidden) => Some("network-hidden".to_owned()),
                    None => None,
                };
                let question = match (&forms.join, &state) {
                    (Some(join), Some(state)) => inline_question(state, join),
                    _ => None,
                };
                forms.join = None;
                forms.clear_secrets();
                let refocus = origin.map_or_else(Task::none, iced::widget::operation::focus);
                // A question the form was answering is declined.
                if let Some((question, _)) = question {
                    return Task::batch([send(NetworkAction::Cancel(question.id)), refocus]);
                }
                return refocus;
            }
            Edit::SubmitJoin => {
                // One attempt at a time: a second could save a second profile.
                if self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                let (Some(join), Some(state)) = (forms.join.clone(), &state) else {
                    return Task::none();
                };
                // A WPA password of the wrong length never leaves the page.
                if needs_passphrase(forms, &join, state)
                    && !passphrase_is_valid(forms.get(Field::Password))
                {
                    forms.join_error = Some(fl!("settings-network-password-length"));
                    return Task::none();
                }
                // Enter in an enterprise form does nothing without a username.
                if forms.security == "enterprise" && !enterprise_ready(forms) {
                    return Task::none();
                }
                forms.join_error = None;
                // NetworkManager asked again for this network's password:
                // the form answers it.
                let question = inline_question(state, &join);
                let action = match question {
                    Some((question, key)) => NetworkAction::Answer(
                        question.id,
                        HashMap::from([(key.to_owned(), forms.get(Field::Password).to_owned())]),
                    ),
                    None => match join_action(forms, state, &join) {
                        Some(action) => action,
                        None => return Task::none(),
                    },
                };
                forms.password_submission = Some(PasswordSubmission {
                    answered_question: question.map(|(question, _)| question.id),
                });
                // The form, and what was typed, stay until the network
                // connects, so a refused password can be corrected.
                return send(action);
            }
            Edit::ShowAll => forms.show_all = true,
            Edit::Open(subpage) => {
                // A join being tried keeps the page where it is.
                if subpage.is_some() && self.join_busy() {
                    return Task::none();
                }
                let forms = &mut self.network_forms;
                // Going somewhere else ends a deep link's wait, so a later
                // scan cannot pull the page back.
                forms.forget_route();
                if subpage == forms.subpage {
                    return Task::none();
                }
                let forward = subpage.is_some();
                if forward {
                    // By default its chevron opened it; a row says otherwise.
                    forms.opener = subpage.as_ref().map(subpage_key);
                }
                forms.left = forms.subpage.take().or(forms.left.take());
                forms.subpage = subpage;
                forms.join = None;
                forms.add_vpn = false;
                forms.wireguard = false;
                forms.clear_secrets();
                let now = Instant::now();
                forms.slide = (!self.personal.value.values.reduced_motion).then_some(Slide {
                    start: now,
                    now,
                    forward,
                });
                if let (Some(state), Some(subpage)) = (&state, &forms.subpage)
                    && let Some(connection) = subpage_connection(state, subpage)
                {
                    load_connection(forms, connection);
                }
                if forms.subpage == Some(Subpage::Hotspot)
                    && forms.get(Field::HotspotSsid).is_empty()
                {
                    let hardware = state
                        .as_ref()
                        .and_then(|state| state.manager())
                        .and_then(|manager| {
                            manager
                                .overview
                                .devices
                                .iter()
                                .find(|device| device.kind == DeviceKind::Wifi)
                        })
                        .map_or("", |device| device.hw_address.as_str());
                    forms.set(Field::HotspotSsid, &model::hotspot_name(hardware));
                    forms.set(Field::HotspotPassword, &model::hotspot_password());
                }
            }
            Edit::AddVpn(open) => {
                forms.add_vpn = open;
                if !open {
                    forms.wireguard = false;
                }
            }
            Edit::WireGuard(open) => {
                forms.wireguard = open;
                if !open {
                    forms.clear_secrets();
                }
            }
            Edit::SubmitWireGuard => {
                let tunnel = WireGuard {
                    name: forms.get(Field::WgName).trim().into(),
                    private_key: forms.get(Field::WgPrivate).trim().into(),
                    addresses: list(forms.get(Field::WgAddress)),
                    dns: list(forms.get(Field::WgDns)),
                    peers: vec![Peer {
                        public_key: forms.get(Field::WgPeer).trim().into(),
                        endpoint: forms.get(Field::WgEndpoint).trim().into(),
                        allowed_ips: list(forms.get(Field::WgAllowed)),
                        ..Default::default()
                    }],
                    ..Default::default()
                };
                forms.wireguard = false;
                forms.add_vpn = false;
                forms.clear_secrets();
                return send(NetworkAction::AddWireGuard(tunnel));
            }
            Edit::Import => {
                let title = fl!("settings-network-choose-vpn");
                return Task::perform(
                    async move { choose_file(&title).await.ok().flatten() },
                    |file| edit(Edit::Imported(file)),
                );
            }
            Edit::Imported(file) => {
                let Some(file) = file else {
                    return Task::none();
                };
                forms.add_vpn = false;
                return send(NetworkAction::Import(file));
            }
            Edit::StartHotspot => {
                let Some(manager) = state.as_ref().and_then(NetworkState::manager) else {
                    return Task::none();
                };
                let action = match hotspot(manager) {
                    Some(saved) => NetworkAction::Activate(Target::from(saved)),
                    None => {
                        let Some(device) = wifi_device(manager) else {
                            return Task::none();
                        };
                        NetworkAction::Hotspot {
                            ssid: forms.get(Field::HotspotSsid).trim().into(),
                            password: forms.get(Field::HotspotPassword).into(),
                            device: device.to_owned(),
                        }
                    }
                };
                return send(action);
            }
            Edit::SubmitAnswer => {
                // The answer goes to the question shown, never to one that
                // replaced it meanwhile.
                let Some(question) = state
                    .as_ref()
                    .and_then(NetworkState::manager)
                    .and_then(|manager| manager.question.as_ref())
                else {
                    return Task::none();
                };
                let answers = std::mem::take(&mut forms.answers);
                return send(NetworkAction::Answer(question.id, answers));
            }
            Edit::ChooseFile(field) => {
                let title = match field {
                    Field::Ca => fl!("settings-network-choose-ca"),
                    Field::ClientCertificate => fl!("settings-network-choose-certificate"),
                    _ => fl!("settings-network-choose-key"),
                };
                return Task::perform(
                    async move { choose_file(&title).await.ok().flatten() },
                    move |file| edit(Edit::FileChosen(field, file)),
                );
            }
            Edit::FileChosen(field, file) => {
                if let Some(file) = file.and_then(|file| file.to_str().map(str::to_owned)) {
                    forms.set(field, &file);
                }
            }
            Edit::ApplyIp(family) => {
                let Some(target) = self.selected_target() else {
                    return Task::none();
                };
                let forms = &self.network_forms;
                let (choice, fields) = if family == "ipv4" {
                    (
                        &forms.ip4,
                        [Field::Ip4Address, Field::Ip4Gateway, Field::Ip4Dns],
                    )
                } else {
                    (
                        &forms.ip6,
                        [Field::Ip6Address, Field::Ip6Gateway, Field::Ip6Dns],
                    )
                };
                let method = IP_METHODS
                    .iter()
                    .find(|id| *id == choice)
                    .map_or("auto", |id| id);
                let config = IpConfig {
                    method: method.into(),
                    addresses: list(forms.get(fields[0])),
                    gateway: Some(forms.get(fields[1]).trim().to_owned()).filter(|g| !g.is_empty()),
                    dns: list(forms.get(fields[2])),
                };
                return send(NetworkAction::Change(target, Change::Ip(family, config)));
            }
            Edit::ApplyProxy => {
                let Some(target) = self.selected_target() else {
                    return Task::none();
                };
                let forms = &self.network_forms;
                let value = forms.get(Field::Proxy).trim().to_owned();
                let proxy = match forms.proxy.as_str() {
                    "manual" => Proxy::Manual { server: value },
                    "auto" => Proxy::Automatic { url: value },
                    _ => Proxy::None,
                };
                return send(NetworkAction::Change(target, Change::Proxy(proxy)));
            }
            Edit::Share(path) => {
                forms.share_request += 1;
                let request = forms.share_request;
                let service = self.network.service.clone();
                return Task::perform(
                    async move {
                        let result = service
                            .wifi_password(path.clone())
                            .await
                            .map_err(|error| error.to_string());
                        (path, result)
                    },
                    move |(path, result)| edit(Edit::Shared(request, path, result)),
                );
            }
            Edit::Shared(request, path, result) => {
                // A reply to a request left behind (the page moved on and
                // cleared its secrets) is dropped, never shown.
                if request != forms.share_request {
                    return Task::none();
                }
                let shown = matches!(result, Ok(Some(_)));
                forms.reveal = false;
                forms.shared = Some((path, result));
                // The code shows whole; the focus stays on its toggle.
                if shown {
                    return iced::advanced::widget::operate(Reveal::whole(QR_CODE)).discard();
                }
            }
            Edit::RevealPassword => forms.reveal = !forms.reveal,
            Edit::HideShare => {
                forms.shared = None;
                forms.reveal = false;
                forms.share_request += 1;
            }
            Edit::RevealField => forms.reveal_field = !forms.reveal_field,
            Edit::Copy(id, value) => {
                forms.copied = Some(id);
                return iced::clipboard::write(value);
            }
            Edit::RouteExpired => {
                if forms
                    .route
                    .as_ref()
                    // A link waiting for a join has not started its wait.
                    .is_some_and(|route| {
                        !route.deferred && route.since.elapsed() >= model::ROUTE_WAIT
                    })
                {
                    forms.route = None;
                }
            }
            Edit::Escape => {
                return if forms.join.is_some() {
                    self.network_edit(Edit::CloseJoin)
                } else if forms.add_vpn || forms.wireguard {
                    self.network_edit(Edit::AddVpn(false))
                } else {
                    self.network_edit(Edit::Open(None))
                };
            }
            Edit::Frame(now) => {
                forms.frame = Some(now);
                if let Some(slide) = &mut forms.slide {
                    slide.now = now;
                    if now.duration_since(slide.start) >= SLIDE {
                        forms.slide = None;
                    }
                }
            }
        }
        Task::none()
    }

    /// The saved connection the open subpage edits.
    fn selected_target(&self) -> Option<Target> {
        let state = self.network.live.state()?;
        subpage_connection(state, self.network_forms.subpage.as_ref()?).map(Target::from)
    }

    fn question_section<'a>(&'a self, state: &'a ManagerState) -> Option<Element<'a, Message>> {
        let question = state.question.as_ref()?;
        let forms = &self.network_forms;
        let mut body = column![text(if question.retry {
            fl!(
                "settings-network-question-retry",
                connection = question.connection.as_str()
            )
        } else {
            fl!(
                "settings-network-question",
                connection = question.connection.as_str()
            )
        })]
        .spacing(10);
        for field in &question.fields {
            let key = field.key.clone();
            body = body.push(secret(
                &format!("answer-{}", field.key),
                // NetworkManager's own label for the secret.
                Some(field.label.clone()),
                String::new(),
                forms.answers.get(&field.key).map_or("", String::as_str),
                move |value| edit(Edit::Answer(key.clone(), value)),
                Some(edit(Edit::SubmitAnswer)),
                FieldLook::default(),
            ));
        }
        body = body
            .push(
                direction::row([
                    row_button(
                        "network-answer".into(),
                        fl!("settings-network-connect"),
                        Some(edit(Edit::SubmitAnswer)),
                        kit::Treatment::Primary,
                    ),
                    row_button(
                        "network-answer-cancel".into(),
                        fl!("settings-cancel"),
                        Some(apply(NetworkAction::Cancel(question.id))),
                        kit::Treatment::Secondary,
                    ),
                ])
                .spacing(10),
            )
            .push(kit::caption(fl!("settings-network-question-hint")))
            .push(self.network.control_status("secret", message));
        Some(section(
            fl!("settings-network-question-title"),
            None,
            vec![body.into()],
            Vec::new(),
        ))
    }

    /// The top of the page: what carries the connection and whether it
    /// reaches the internet, with the address to copy, and the airplane
    /// mode switch at the trailing edge.
    fn status_line<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let (lead, words): (Element<'a, Message>, Element<'a, Message>) =
            match model::primary(state) {
                None => (
                    glyph(Glyph::Signal(0), 22.0, kit::Tint::Muted),
                    text(fl!("settings-network-not-connected"))
                        .size(kit::size::SECTION)
                        .font(kit::strong_font(iced::font::Weight::Semibold))
                        .into(),
                ),
                Some(primary) => {
                    let lead = match primary.carrier {
                        model::Carrier::Ethernet => Glyph::Ethernet,
                        model::Carrier::Wifi(bars) => Glyph::Signal(bars),
                    };
                    let reach = match primary.reach {
                        model::Reach::Internet => fl!("settings-network-reach-internet"),
                        model::Reach::NoInternet => fl!("settings-network-reach-none"),
                        model::Reach::SignIn => fl!("settings-network-sign-in"),
                        model::Reach::Connected => fl!("settings-network-connected"),
                    };
                    // The address lives in the cards and details.
                    // Announced with its reachability, so a change on the
                    // same carrier is heard.
                    let announced = |name: &str| format!("{name}, {reach}");
                    let name = primary
                        .name
                        .unwrap_or_else(|| fl!("settings-network-ethernet"));
                    let status = announced(&name);
                    let detail = muted(reach);
                    (
                        glyph(lead, 22.0, kit::Tint::Accent),
                        semantic(
                            Node::status(status).key("network-status"),
                            column![
                                text(name)
                                    .size(kit::size::SECTION)
                                    .font(kit::strong_font(iced::font::Weight::Semibold)),
                                detail,
                            ]
                            .spacing(2),
                        ),
                    )
                }
            };
        let mut line = vec![lead, container(words).width(Length::Fill).into()];
        let airplane = state.airplane;
        if airplane.radios {
            let enabled = match self.network.live.pending("airplane") {
                Some(NetworkAction::Airplane(value)) => *value,
                _ => airplane.enabled,
            };
            let label = fl!("settings-network-airplane");
            line.push(
                direction::row([
                    glyph(Glyph::Airplane, 16.0, kit::Tint::Muted),
                    muted(label.clone()),
                    // Radios stay as they are while a join is tried.
                    inert_switch(
                        "network-airplane".into(),
                        label,
                        enabled,
                        (!self.join_busy()).then(|| apply(NetworkAction::Airplane(!enabled))),
                    ),
                ])
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        let mut top =
            column![direction::row(line).spacing(14).align_y(Alignment::Center)].spacing(4);
        if self.network.live.control("airplane") != crate::live::ControlStatus::Idle {
            top = top.push(self.network.control_status("airplane", message));
        }
        if airplane.hard_blocked {
            top = top.push(kit::caption(fl!("settings-network-hardware-blocked")));
        }
        top.into()
    }

    /// One Wi-Fi network. A click connects a saved or open network, opens
    /// a new one's join form inside the row, and opens the details of the
    /// network in use. Saved and current rows also have a chevron to their
    /// details; a new network has none, so its row has one target.
    fn wifi_row<'a>(&'a self, row: &WifiRow<'a>, state: &'a NetworkState) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let control = row.id.control();
        let busy = self.join_busy();
        let pending = page.live.pending(&control).is_some();
        let link = if pending && !row.link.in_use() {
            Link::Connecting
        } else {
            row.link
        };
        let suffix = match link {
            Link::Connected => Some((fl!("settings-network-connected"), false)),
            Link::SignIn => Some((fl!("settings-network-sign-in"), true)),
            Link::NoInternet => Some((fl!("settings-network-reach-none"), true)),
            Link::Connecting => Some((fl!("settings-network-connecting"), false)),
            Link::Saved => Some((fl!("settings-network-saved-short"), false)),
            Link::New => None,
        };
        let current = link.in_use();
        // The row being joined announces the attempt while the focus stays
        // in its form.
        let joining = busy && forms.join == Some(Join::Row(row.id.clone()));
        let words = semantic(
            Node::status(if joining {
                fl!(
                    "settings-network-connecting-to",
                    network = row.name.as_str()
                )
            } else {
                String::new()
            })
            .key(format!("network-{control}-status")),
            named(&row.name, suffix.clone(), current),
        );
        // The lock and the chevron keep their columns across rows, with or
        // without them. The chevron sits inside the row, so the row's hover
        // covers it, and takes its own click; the row in use opens its
        // details itself, so its chevron is only drawn (one tab stop).
        let lock = lock_slot(row.security);
        let details: Element<'a, Message> = if row.link == Link::New {
            iced::widget::space().width(CHEVRON).into()
        } else if current || busy {
            // Drawn only: the row in use opens its details itself, and
            // nothing else opens while a join is tried.
            trailing_chevron()
        } else {
            chevron(
                subpage_key(&Subpage::Wifi(row.id.clone())),
                fl!("settings-network-details-of", name = row.name.as_str()),
                edit(Edit::Open(Some(Subpage::Wifi(row.id.clone())))),
            )
        };
        let bars = row.bars();
        let label = wifi_row_label(
            &row.name,
            row.security,
            Some(bars),
            suffix.as_ref().map(|(suffix, _)| suffix.as_str()),
        );
        let main = inert_row(
            format!("network-{control}"),
            label,
            // A network being joined turns a spinner in its glyph slot.
            if link == Link::Connecting {
                spinner(forms.frame)
            } else {
                glyph(
                    Glyph::Signal(bars),
                    18.0,
                    if current {
                        kit::Tint::Accent
                    } else if busy && !joining {
                        kit::Tint::Muted
                    } else {
                        kit::Tint::Plain
                    },
                )
            },
            words,
            vec![lock, details],
            (!busy).then(|| edit(Edit::Row(row.id.clone()))),
            // Only the rows that wait dim: not the one joined, nor the one in use.
            busy && !joining && !current,
        );
        let mut item = column![main].spacing(6);
        if forms.join == Some(Join::Row(row.id.clone())) {
            // The form stays while its network connects, so focus and the
            // typed text survive a refusal.
            item = item.push(container(self.join_form(row, state)).padding(FORM_INSET));
        } else if page.live.control(&control) != crate::live::ControlStatus::Idle && !pending {
            item = item.push(page.control_status(&control, message));
        }
        item.into()
    }

    /// The form inside a new network's row: its password, or the
    /// enterprise settings, or why iwd cannot join it. Its error sits
    /// under it: a password of the wrong length, or one the network refused.
    fn join_form<'a>(&'a self, row: &WifiRow<'a>, state: &'a NetworkState) -> Element<'a, Message> {
        let forms = &self.network_forms;
        let join = Join::Row(row.id.clone());
        let failed = match self.network.live.control(&row.id.control()) {
            crate::live::ControlStatus::Failed(error) => Some(error),
            _ => None,
        };
        let refused = inline_password_refused(forms, state, &join)
            .then(|| fl!("settings-network-wrong-password"));
        let error = forms
            .join_error
            .as_deref()
            .or(failed)
            .or(refused.as_deref());
        let password = forms.get(Field::Password);
        let body: Element<'a, Message> = match row.click() {
            Click::Provisioning => kit::caption(fl!(
                "settings-network-needs-provisioning",
                network = row.name.as_str()
            )),
            Click::Enterprise => self.enterprise_fields(),
            _ => {
                // Join and Enter wait for a password long enough to try, and
                // for the attempt running to end.
                let busy = self.join_busy();
                let ready = long_enough(password) && !busy;
                direction::row([
                    secret(
                        "password",
                        None,
                        fl!("settings-network-password-for", network = row.name.as_str()),
                        password,
                        |value| edit(Edit::Text(Field::Password, value)),
                        ready.then(|| edit(Edit::SubmitJoin)),
                        FieldLook {
                            reveal: Some(forms.reveal_field),
                            read_only: busy,
                        },
                    ),
                    row_button(
                        "network-join".into(),
                        fl!("settings-network-join"),
                        ready.then(|| edit(Edit::SubmitJoin)),
                        kit::Treatment::Primary,
                    ),
                    row_button(
                        "network-join-cancel".into(),
                        fl!("settings-cancel"),
                        (!busy).then(|| edit(Edit::CloseJoin)),
                        kit::Treatment::Flat,
                    ),
                ])
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            }
        };
        let mut form = column![body].spacing(6);
        if needs_passphrase(forms, &join, state) {
            form = form.extend(password_feedback(password, error));
        } else if let Some(error) = error {
            form = form.push(password_error(error.to_owned()));
        }
        form.into()
    }

    /// NetworkManager's enterprise settings: username and password (or
    /// certificate and key for TLS) first, the method, inner method,
    /// anonymous identity, CA certificate and server domain behind
    /// Advanced, then Join and Cancel.
    fn enterprise_fields(&self) -> Element<'_, Message> {
        let forms = &self.network_forms;
        let file = |field: Field, label: String, placeholder: String| -> Element<'_, Message> {
            direction::row([
                super::hinted_field(
                    format!("network-{field:?}").to_lowercase(),
                    label,
                    &placeholder,
                    forms.get(field),
                    move |value| edit(Edit::Text(field, value)),
                ),
                row_button(
                    format!("network-choose-{field:?}").to_lowercase(),
                    fl!("settings-network-choose"),
                    Some(edit(Edit::ChooseFile(field))),
                    kit::Treatment::Secondary,
                ),
            ])
            .spacing(10)
            .align_y(Alignment::End)
            .into()
        };
        let tls = forms.method == METHODS[2].0;
        // As the profile builder requires: a username first.
        let busy = self.join_busy();
        let ready = enterprise_ready(forms) && !busy;
        let mut body = column![text_field(
            forms,
            Field::Identity,
            fl!("settings-network-identity"),
        )]
        .spacing(10);
        if tls {
            body = body
                .push(file(
                    Field::ClientCertificate,
                    fl!("settings-network-certificate"),
                    String::new(),
                ))
                .push(file(
                    Field::PrivateKey,
                    fl!("settings-network-private-key"),
                    String::new(),
                ))
                .push(secret(
                    "key-password",
                    Some(fl!("settings-network-key-password")),
                    String::new(),
                    forms.get(Field::KeyPassword),
                    |value| edit(Edit::Text(Field::KeyPassword, value)),
                    None,
                    FieldLook {
                        reveal: Some(forms.reveal_field),
                        read_only: busy,
                    },
                ));
        } else {
            body = body.push(secret(
                "password",
                Some(fl!("settings-network-password")),
                String::new(),
                forms.get(Field::Password),
                |value| edit(Edit::Text(Field::Password, value)),
                ready.then(|| edit(Edit::SubmitJoin)),
                FieldLook {
                    reveal: Some(forms.reveal_field),
                    read_only: busy,
                },
            ));
        }
        let advanced = move || -> Element<'_, Message> {
            let methods: Vec<&str> = METHODS.iter().map(|(id, _)| *id).collect();
            let mut advanced = column![
                column![
                    text(fl!("settings-network-eap")),
                    pick(
                        "network-eap",
                        options(&methods, method_label),
                        Some(forms.method.clone()),
                        |value| edit(Edit::Choose(Pick::Method, value)),
                    )
                ]
                .spacing(6)
            ]
            .spacing(10);
            if !tls {
                advanced = advanced.push(
                    column![
                        text(fl!("settings-network-phase2")),
                        pick(
                            "network-phase2",
                            // Protocol names, the same in every language.
                            PHASE2
                                .iter()
                                .map(|(name, _)| ((*name).to_owned(), (*name).to_owned()))
                                .collect(),
                            Some(forms.phase2.clone()),
                            |value| edit(Edit::Choose(Pick::Phase2, value)),
                        )
                    ]
                    .spacing(6),
                );
            }
            advanced
                .push(text_field(
                    forms,
                    Field::Anonymous,
                    fl!("settings-network-anonymous"),
                ))
                .push(file(
                    Field::Ca,
                    fl!("settings-network-ca"),
                    fl!("settings-network-system-certificates"),
                ))
                .push(text_field(
                    forms,
                    Field::Domain,
                    fl!("settings-network-domain"),
                ))
                .into()
        };
        body.push(self.disclosure(
            "network-eap-advanced",
            fl!("settings-network-advanced"),
            advanced,
        ))
        .push(toggle(
            "network-remember",
            fl!("settings-network-remember"),
            forms.remember,
            edit(Edit::Remember(!forms.remember)),
        ))
        .push(join_buttons(ready, busy))
        .into()
    }

    /// The hidden-network form, inside the Wi-Fi card.
    fn hidden_form<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let forms = &self.network_forms;
        let mut body =
            column![text_field(forms, Field::Ssid, fl!("settings-network-name"))].spacing(10);
        if state.manager().is_some() {
            body = body.push(
                column![
                    text(fl!("settings-network-security")),
                    pick(
                        "network-security",
                        options(&SECURITY, security_choice),
                        Some(forms.security.clone()),
                        |value| edit(Edit::Choose(Pick::Security, value)),
                    )
                ]
                .spacing(6),
            );
        }
        let password = forms.get(Field::Password);
        let busy = self.join_busy();
        // A name is sent exactly as typed: spaces may be part of it.
        let named = !forms.get(Field::Ssid).is_empty();
        let ready = named
            && (state.manager().is_none() && password.is_empty() || long_enough(password))
            && !busy;
        match forms.security.as_str() {
            "open" => body = body.push(join_buttons(named, busy)),
            "enterprise" if state.manager().is_some() => {
                body = body.push(self.enterprise_fields());
            }
            _ => {
                body = body
                    .push(secret(
                        "password",
                        Some(fl!("settings-network-wifi-password")),
                        String::new(),
                        password,
                        |value| edit(Edit::Text(Field::Password, value)),
                        ready.then(|| edit(Edit::SubmitJoin)),
                        FieldLook {
                            reveal: Some(forms.reveal_field),
                            read_only: busy,
                        },
                    ))
                    .extend(
                        password_feedback(password, forms.join_error.as_deref()).or_else(|| {
                            // iwd has no security choice: say what a blank
                            // password does.
                            (state.manager().is_none() && password.is_empty())
                                .then(|| kit::caption(fl!("settings-network-open-if-empty")))
                        }),
                    )
                    .push(join_buttons(ready, busy));
            }
        }
        body.push(self.network.control_status("wifi-join", message))
            .into()
    }

    fn wifi_section<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let title = "Wi-Fi".to_owned();
        let (has_device, enabled, hardware_off) = match &state.backend {
            Backend::Manager(manager) => (
                wifi_device(manager).is_some(),
                manager.overview.wireless_enabled,
                !manager.overview.wireless_hardware_enabled,
            ),
            Backend::Iwd(iwd) => match &iwd.wifi {
                None => {
                    return section(
                        title,
                        None,
                        vec![muted(fl!("settings-network-iwd-not-running"))],
                        Vec::new(),
                    );
                }
                Some(wifi) => (
                    !wifi.devices.is_empty(),
                    wifi.devices.iter().any(|device| device.powered),
                    false,
                ),
            },
        };
        if !has_device {
            return section(
                title,
                None,
                vec![muted(fl!("settings-network-no-wifi"))],
                Vec::new(),
            );
        }
        let enabled = match page.live.pending("wifi-enabled") {
            Some(NetworkAction::WifiEnabled(value)) => *value,
            _ => enabled,
        };
        let switch = inert_switch(
            "network-wifi".into(),
            title.clone(),
            enabled,
            (!self.join_busy()).then(|| apply(NetworkAction::WifiEnabled(!enabled))),
        );
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        if page.live.control("wifi-enabled") != crate::live::ControlStatus::Idle {
            rows.push(page.control_status("wifi-enabled", message));
        }
        if !enabled {
            rows.push(muted(if state.airplane.enabled && state.airplane.radios {
                fl!("settings-network-airplane-on")
            } else if hardware_off || state.airplane.wifi_hard_blocked {
                fl!("settings-network-wifi-hardware-off")
            } else {
                fl!("settings-network-wifi-off")
            }));
            return section(title, Some(switch), rows, Vec::new());
        }
        let networks = model::wifi_rows(state);
        let keep = match &forms.join {
            Some(Join::Row(id)) => Some(id),
            _ => None,
        };
        let shown = model::shown(&networks, forms.show_all, keep);
        // The networks in use lead; the rest start a group of their own.
        let in_use = networks[..shown]
            .iter()
            .take_while(|row| row.link.in_use())
            .count();
        let group = rows.len() + in_use;
        for row in &networks[..shown] {
            rows.push(self.wifi_row(row, state));
        }
        if networks.is_empty() {
            rows.push(muted(fl!("settings-network-none-found")));
        }
        if shown < networks.len() {
            let more = networks.len() - shown;
            rows.push(button_row(
                "network-show-more".into(),
                fl!("settings-network-show-more", count = more),
                glyph(Glyph::More, 18.0, kit::Tint::Muted),
                muted(fl!("settings-network-show-more", count = more)),
                Vec::new(),
                edit(Edit::ShowAll),
            ));
        }
        let hidden = forms.join == Some(Join::Hidden);
        // While a join is tried, the other ways in wait.
        let busy = self.join_busy();
        rows.push(inert_row(
            "network-hidden".into(),
            fl!("settings-network-join-other"),
            kit::glyph("plus", 18.0, kit::Tint::Muted),
            // An action, in the rows' own text.
            text(fl!("settings-network-join-other"))
                .size(kit::size::BODY)
                .into(),
            Vec::new(),
            (!busy).then(|| {
                edit(if hidden {
                    Edit::CloseJoin
                } else {
                    Edit::JoinHidden
                })
            }),
            // Its own join keeps it at full contrast.
            busy && !hidden,
        ));
        if hidden {
            rows.push(
                container(self.hidden_form(state))
                    .padding(FORM_INSET)
                    .into(),
            );
        }
        let known = model::saved_networks(state).len();
        if known > 0 {
            rows.push(inert_row(
                subpage_key(&Subpage::Known),
                fl!("settings-network-known", count = known),
                iced::widget::space().width(18).into(),
                text(fl!("settings-network-known", count = known))
                    .size(kit::size::BODY)
                    .into(),
                vec![trailing_chevron()],
                (!busy).then(|| edit(Edit::Open(Some(Subpage::Known)))),
                busy,
            ));
        }
        let body = if in_use > 0 && group < rows.len() {
            let rest = rows.split_off(group);
            column![kit::rows(rows), group_break(), kit::rows(rest)].into()
        } else {
            kit::rows(rows)
        };
        section_with(title, Some(switch), body, Vec::new())
    }

    fn ethernet_section<'a>(&'a self, state: &'a NetworkState) -> Option<Element<'a, Message>> {
        let links = model::wired(state);
        if links.is_empty() {
            return None;
        }
        let several = links.len() > 1;
        let rows = links
            .iter()
            .enumerate()
            .map(|(index, link)| {
                let title = ethernet_title(several, index);
                let subtitle = ethernet_status(link);
                button_row(
                    subpage_key(&Subpage::Ethernet(link.interface.clone())),
                    format!("{title}, {subtitle}"),
                    glyph(
                        Glyph::Ethernet,
                        18.0,
                        if link.connected {
                            kit::Tint::Accent
                        } else {
                            kit::Tint::Muted
                        },
                    ),
                    titled(title, Some(subtitle)),
                    vec![trailing_chevron()],
                    edit(Edit::Open(Some(Subpage::Ethernet(link.interface.clone())))),
                )
            })
            .collect();
        Some(section(
            fl!("settings-network-ethernet"),
            None,
            rows,
            Vec::new(),
        ))
    }

    fn vpn_section<'a>(&'a self, state: &'a ManagerState) -> Element<'a, Message> {
        let page = &self.network;
        let forms = &self.network_forms;
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        if forms.add_vpn {
            if forms.wireguard {
                rows.push(self.wireguard_form());
            } else {
                rows.push(
                    direction::row([
                        row_button(
                            "network-wg-open".into(),
                            fl!("settings-network-add-wireguard"),
                            Some(edit(Edit::WireGuard(true))),
                            kit::Treatment::Secondary,
                        ),
                        row_button(
                            "network-import".into(),
                            fl!("settings-network-import-file"),
                            Some(edit(Edit::Import)),
                            kit::Treatment::Secondary,
                        ),
                        row_button(
                            "network-add-vpn-cancel".into(),
                            fl!("settings-cancel"),
                            Some(edit(Edit::AddVpn(false))),
                            kit::Treatment::Flat,
                        ),
                    ])
                    .spacing(8)
                    .into(),
                );
            }
        }
        if page.live.control("vpn-add") != crate::live::ControlStatus::Idle {
            rows.push(page.control_status("vpn-add", message));
        }
        for connection in state
            .overview
            .connections
            .iter()
            .filter(|connection| connection.kind.is_vpn())
        {
            rows.push(vpn_row(page, connection));
        }
        if rows.is_empty() {
            rows.push(muted(fl!("settings-network-no-vpn")));
        }
        let add = link_button(
            "network-add-vpn".into(),
            fl!("settings-network-add-vpn"),
            edit(Edit::AddVpn(!forms.add_vpn)),
        );
        section("VPN".into(), Some(add), rows, Vec::new())
    }

    fn wireguard_form(&self) -> Element<'_, Message> {
        let forms = &self.network_forms;
        column![
            text_field(forms, Field::WgName, fl!("settings-network-wg-name")),
            secret(
                "wg-private",
                Some(fl!("settings-network-private-key")),
                String::new(),
                forms.get(Field::WgPrivate),
                |value| edit(Edit::Text(Field::WgPrivate, value)),
                None,
                FieldLook::default(),
            ),
            text_field(
                forms,
                Field::WgAddress,
                fl!("settings-network-wg-addresses")
            ),
            text_field(forms, Field::WgDns, fl!("settings-network-wg-dns")),
            text_field(forms, Field::WgPeer, fl!("settings-network-wg-peer")),
            text_field(
                forms,
                Field::WgEndpoint,
                fl!("settings-network-wg-endpoint")
            ),
            text_field(forms, Field::WgAllowed, fl!("settings-network-wg-allowed")),
            direction::row([
                row_button(
                    "network-wg-add".into(),
                    fl!("settings-network-add"),
                    Some(edit(Edit::SubmitWireGuard)),
                    kit::Treatment::Primary,
                ),
                row_button(
                    "network-wg-cancel".into(),
                    fl!("settings-cancel"),
                    Some(edit(Edit::AddVpn(false))),
                    kit::Treatment::Secondary,
                ),
            ])
            .spacing(10),
        ]
        .spacing(10)
        .into()
    }

    fn hotspot_section<'a>(&'a self, state: &'a ManagerState) -> Option<Element<'a, Message>> {
        wifi_device(state)?;
        let page = &self.network;
        let forms = &self.network_forms;
        let saved = hotspot(state);
        let active = saved.and_then(|saved| saved.active.as_ref());
        let name = saved
            .and_then(|saved| match &saved.kind {
                ConnectionKind::Wifi { ssid, .. } => {
                    Some(String::from_utf8_lossy(ssid).into_owned())
                }
                _ => None,
            })
            .or_else(|| {
                Some(forms.get(Field::HotspotSsid).to_owned()).filter(|name| !name.is_empty())
            })
            .or_else(|| {
                let device = state
                    .overview
                    .devices
                    .iter()
                    .find(|device| device.kind == DeviceKind::Wifi)?;
                Some(model::hotspot_name(&device.hw_address))
            });
        let (on, toggle_message, control) = match active {
            Some((path, _)) => (
                true,
                apply(NetworkAction::Deactivate(path.clone())),
                format!("active-{path}"),
            ),
            None => (
                false,
                match saved {
                    Some(_) => edit(Edit::StartHotspot),
                    // A new hotspot is named first.
                    None => edit(Edit::Open(Some(Subpage::Hotspot))),
                },
                saved.map_or_else(
                    || "hotspot".into(),
                    |saved| format!("connection-{}", saved.uuid),
                ),
            ),
        };
        let on = page.live.pending(&control).map_or(on, |_| !on);
        let row = direction::row([
            glyph(
                Glyph::Hotspot,
                18.0,
                if on {
                    kit::Tint::Accent
                } else {
                    kit::Tint::Muted
                },
            ),
            container(titled(fl!("settings-network-hotspot-share"), name))
                .width(Length::Fill)
                .into(),
            bare_switch(
                "network-hotspot".into(),
                fl!("settings-network-hotspot"),
                on,
                toggle_message,
            ),
            chevron(
                subpage_key(&Subpage::Hotspot),
                fl!(
                    "settings-network-details-of",
                    name = fl!("settings-network-hotspot")
                ),
                edit(Edit::Open(Some(Subpage::Hotspot))),
            ),
        ])
        .spacing(12)
        .align_y(Alignment::Center);
        let mut rows: Vec<Element<'_, Message>> = vec![container(row).padding([0, 8]).into()];
        if page.live.control(&control) != crate::live::ControlStatus::Idle {
            rows.push(page.control_status(&control, message));
        }
        Some(section(
            fl!("settings-network-hotspot"),
            None,
            rows,
            vec![fl!("settings-network-hotspot-hint")],
        ))
    }

    /// The list page.
    fn network_list<'a>(&'a self, state: &'a NetworkState) -> Element<'a, Message> {
        let mut body = column![].spacing(24);
        // A question the open join form answers stays in its row.
        let inline = self
            .network_forms
            .join
            .as_ref()
            .and_then(|join| inline_question(state, join))
            .is_some();
        if let Some(manager) = state.manager()
            && !inline
            && let Some(question) = self.question_section(manager)
        {
            body = body.push(question);
        }
        body = body.push(self.status_line(state));
        if let Some(manager) = state.manager()
            && !manager.agent
        {
            body = body.push(kit::caption(fl!("settings-network-no-agent")));
        }
        body = body.push(self.wifi_section(state));
        if let Some(ethernet) = self.ethernet_section(state) {
            body = body.push(ethernet);
        }
        match &state.backend {
            Backend::Manager(manager) => {
                body = body.push(self.vpn_section(manager));
                if let Some(hotspot) = self.hotspot_section(manager) {
                    body = body.push(hotspot);
                }
            }
            Backend::Iwd(iwd) => {
                if iwd.links.is_none() {
                    body = body.push(kit::caption(fl!("settings-network-networkd-not-running")));
                }
                body = body.push(kit::caption(fl!("settings-network-needs-manager")));
            }
        }
        body.into()
    }

    /// The page heading while a subpage is open: the way back, then where
    /// the page is.
    pub(super) fn network_heading(&self) -> Option<Element<'_, Message>> {
        let subpage = self.network_forms.subpage.as_ref()?;
        self.network.live.state()?;
        let here = match subpage {
            Subpage::Wifi(id) => id.name(),
            Subpage::Ethernet(interface) => {
                let state = self.network.live.state()?;
                let links = model::wired(state);
                let index = links.iter().position(|link| link.interface == *interface)?;
                ethernet_title(links.len() > 1, index)
            }
            Subpage::Vpn(uuid) => self
                .network
                .live
                .state()?
                .manager()?
                .overview
                .connections
                .iter()
                .find(|connection| connection.uuid == *uuid)?
                .id
                .clone(),
            Subpage::Hotspot => fl!("settings-network-hotspot"),
            Subpage::Known => fl!("settings-network-known-title"),
        };
        let back = fl!("settings-page-network-title");
        Some(
            direction::row([
                semantic(
                    Node::button(back.clone())
                        .key("network-back")
                        .on_click(Some(edit(Edit::Open(None)))),
                    focus::control(
                        "network-back",
                        Some(edit(Edit::Open(None))),
                        None,
                        None,
                        false,
                        iced::widget::button(
                            text(back).size(kit::size::BODY).style(canopa_ui::muted),
                        )
                        .on_press(edit(Edit::Open(None)))
                        .style(|theme, status| {
                            kit::button_style(theme, status, kit::Treatment::Flat)
                        })
                        .padding([4, 6]),
                    ),
                ),
                kit::glyph("chevron-right", 14.0, kit::Tint::Muted),
                text(here).size(kit::size::BODY).into(),
            ])
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    pub(super) fn network_view(&self) -> Element<'_, Message> {
        let content =
            self.network
                .view(message, |state| match self.network_forms.subpage.as_ref() {
                    Some(subpage) => self.network_subpage(state, subpage),
                    None => self.network_list(state),
                });
        // A subpage slides a short way in from the side it comes from.
        let Some(slide) = self.network_forms.slide else {
            return content;
        };
        let progress = (slide.now.duration_since(slide.start).as_secs_f32() / SLIDE.as_secs_f32())
            .clamp(0.0, 1.0);
        let offset = SLIDE_DISTANCE * (1.0 - progress).powi(3);
        let leading = if slide.forward ^ direction::is_rtl() {
            iced::Padding::ZERO.left(offset)
        } else {
            iced::Padding::ZERO.right(offset)
        };
        container(content).padding(leading).into()
    }
}

/// Whether the open join form asks for a WPA-Personal passphrase.
/// On iwd, which has no security picker, a hidden network joined with a
/// blank password is an open one.
fn needs_passphrase(forms: &NetworkForms, join: &Join, state: &NetworkState) -> bool {
    match join {
        Join::Row(id) => id.security == Security::Personal,
        Join::Hidden if state.manager().is_none() => !forms.get(Field::Password).is_empty(),
        Join::Hidden => matches!(forms.security.as_str(), "personal" | "sae"),
    }
}

/// Ends a deep link's wait after [`model::ROUTE_WAIT`].
fn route_timer() -> Task<Message> {
    Task::perform(
        async { tokio::time::sleep(model::ROUTE_WAIT).await },
        |()| edit(Edit::RouteExpired),
    )
}

/// Where a deep link leaves the person on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Landing {
    /// The list, as it was.
    Stay,
    /// The top of the subpage it opened.
    Top,
    /// This field, focused and scrolled into view.
    Field(&'static str),
    /// This row, scrolled into view (a form with nothing to type).
    Row(String),
}

/// Where `route` lands: a hidden-network form on its name, a join form on
/// its first field, a subpage at its top.
fn landing(state: &NetworkState, route: &model::Route) -> Landing {
    if route.hidden {
        // With Wi-Fi off the form waits for the switch: land there first.
        return if model::wifi_on(state) {
            Landing::Field("network-ssid")
        } else {
            Landing::Field("network-wifi")
        };
    }
    if let Some(id) = &route.join {
        let click = model::wifi_rows(state)
            .iter()
            .find(|row| row.id == *id)
            .map(model::WifiRow::click);
        return match click {
            Some(Click::Enterprise) => Landing::Field("network-identity"),
            Some(Click::Password) => Landing::Field("network-password"),
            _ => Landing::Row(format!("network-{}", id.control())),
        };
    }
    if route.subpage.is_some() {
        Landing::Top
    } else {
        Landing::Stay
    }
}

/// The shown QR code's container (see `details::share_code`).
pub(super) const QR_CODE: &str = "network-qr-code";
/// The page's scrollable (see `ui::view`).
const PAGE_SCROLL: &str = "settings-page-scroll";
/// How far below the top of the page a revealed field sits, so what leads
/// to it stays readable and the form under it fits.
const REVEAL_MARGIN: f32 = 120.0;

/// Scroll and focus for a landing.
fn land(landing: Landing) -> Task<Message> {
    match landing {
        Landing::Stay => Task::none(),
        Landing::Top => iced::widget::operation::snap_to(
            PAGE_SCROLL,
            iced::widget::scrollable::RelativeOffset::START,
        ),
        Landing::Field(id) => Task::batch([
            iced::widget::operation::focus(id),
            iced::advanced::widget::operate(Reveal::new(id)).discard(),
        ]),
        Landing::Row(id) => iced::advanced::widget::operate(Reveal::new(id)).discard(),
    }
}

/// Scrolls the page so the widget `target` sits [`REVEAL_MARGIN`] below
/// its top: it finds the page's scrollable and the widget, then scrolls.
struct Reveal {
    target: iced::advanced::widget::Id,
    /// Scroll only as far as it takes to show the whole widget (none when it
    /// already shows), rather than to [`REVEAL_MARGIN`] below the top.
    minimal: bool,
    content: Option<iced::Rectangle>,
    /// The page's visible height and how far it is scrolled.
    viewport: Option<(f32, f32)>,
    found: Option<iced::Rectangle>,
}

impl Reveal {
    fn new(target: impl Into<iced::advanced::widget::Id>) -> Self {
        Self {
            target: target.into(),
            minimal: false,
            content: None,
            viewport: None,
            found: None,
        }
    }

    /// Scroll just enough to show `target` whole.
    fn whole(target: impl Into<iced::advanced::widget::Id>) -> Self {
        Self {
            minimal: true,
            ..Self::new(target)
        }
    }

    /// Where to scroll, from the widget's place in the page's content.
    fn offset(&self, top: f32, height: f32) -> Option<f32> {
        if !self.minimal {
            return Some((top - REVEAL_MARGIN).max(0.0));
        }
        const AIR: f32 = 16.0;
        let (visible, scrolled) = self.viewport?;
        let bottom = top + height;
        if top - AIR < scrolled || height + 2.0 * AIR > visible {
            Some((top - AIR).max(0.0))
        } else if bottom + AIR > scrolled + visible {
            Some(bottom + AIR - visible)
        } else {
            None
        }
    }

    fn record(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
        if self.found.is_none() && id == Some(&self.target) {
            self.found = Some(bounds);
        }
    }
}

impl iced::advanced::widget::Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        content_bounds: iced::Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&iced::advanced::widget::Id::from(PAGE_SCROLL)) {
            self.content = Some(content_bounds);
            self.viewport = Some((bounds.height, translation.y));
        }
    }

    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: iced::Rectangle) {
        self.record(id, bounds);
    }

    fn focusable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        self.record(id, bounds);
    }

    fn text_input(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.record(id, bounds);
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<()> {
        use iced::advanced::widget::operation;
        let (Some(content), Some(found)) = (self.content, self.found) else {
            return operation::Outcome::None;
        };
        // Children are laid out in the content's own coordinates.
        let Some(y) = self.offset(found.y - content.y, found.height) else {
            return operation::Outcome::None;
        };
        operation::Outcome::Chain(Box::new(operation::scrollable::scroll_to(
            PAGE_SCROLL.into(),
            iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )))
    }
}

/// The fields a join form sends, read-only while it is tried.
const JOIN_FIELDS: [Field; 9] = [
    Field::Ssid,
    Field::Password,
    Field::Identity,
    Field::Anonymous,
    Field::Ca,
    Field::Domain,
    Field::ClientCertificate,
    Field::PrivateKey,
    Field::KeyPassword,
];

/// An enterprise join form names its user, as NetworkManager's profile needs.
fn enterprise_ready(forms: &NetworkForms) -> bool {
    !forms.get(Field::Identity).trim().is_empty()
}

/// Enough has been typed to try a WPA-Personal passphrase: Join stays
/// disabled below the shortest one, and the full rule
/// ([`passphrase_is_valid`]) is checked on submit.
fn long_enough(passphrase: &str) -> bool {
    passphrase.len() >= 8
}

/// NetworkManager's open question and its password field, answered in the
/// join form: a Wi-Fi password for the profile (by UUID, whatever its name)
/// of the network being joined.
fn inline_question<'a>(state: &'a NetworkState, join: &Join) -> Option<(&'a Question, &'a str)> {
    let Join::Row(id) = join else {
        return None;
    };
    let manager = state.manager()?;
    let question = manager.question.as_ref()?;
    if id.security != Security::Personal || question.setting != "802-11-wireless-security" {
        return None;
    }
    let profile = manager
        .overview
        .connections
        .iter()
        .find(|connection| connection.uuid == question.uuid)?;
    let ConnectionKind::Wifi {
        ssid,
        security,
        hotspot: false,
        ..
    } = &profile.kind
    else {
        return None;
    };
    (*ssid == id.ssid && *security == id.security)
        .then_some((question, question.fields.first()?.key.as_str()))
}

/// A retry rejects the submitted draft only while the draft is unchanged.
fn inline_password_refused(forms: &NetworkForms, state: &NetworkState, join: &Join) -> bool {
    let Some(submission) = &forms.password_submission else {
        return false;
    };
    inline_question(state, join).is_some_and(|(question, _)| {
        question.retry
            && submission
                .answered_question
                .is_none_or(|id| question.id > id)
    })
}

fn password_error<'a>(error: String) -> Element<'a, Message> {
    semantic(
        Node::alert(error.clone()).key("network-join-error"),
        text(error)
            .size(kit::size::CAPTION)
            .style(|theme: &Theme| text::Style {
                color: Some(canopa_ui::colors(theme).danger),
            }),
    )
}

/// The line under a password field: an error, or the hint while too
/// little is typed; `None` (no line at all) otherwise.
fn password_feedback<'a>(password: &str, error: Option<&str>) -> Option<Element<'a, Message>> {
    if let Some(error) = error {
        return Some(password_error(error.to_owned()));
    }
    if password.is_empty() {
        None
    } else if !long_enough(password) {
        let hint = fl!("settings-network-password-too-short");
        Some(semantic(
            Node::status(hint.clone()).key("network-password-too-short"),
            kit::caption(hint),
        ))
    } else if !passphrase_is_valid(password) {
        Some(password_error(fl!("settings-network-password-length")))
    } else {
        None
    }
}

/// Join (filled, enabled when `ready`) and a quiet Cancel at the trailing
/// edge of a join form, as beside the password field. While the join is
/// `busy`, neither acts.
fn join_buttons<'a>(ready: bool, busy: bool) -> Element<'a, Message> {
    container(
        direction::row([
            row_button(
                "network-join".into(),
                fl!("settings-network-join"),
                (ready && !busy).then(|| edit(Edit::SubmitJoin)),
                kit::Treatment::Primary,
            ),
            row_button(
                "network-join-cancel".into(),
                fl!("settings-cancel"),
                (!busy).then(|| edit(Edit::CloseJoin)),
                kit::Treatment::Flat,
            ),
        ])
        .spacing(8),
    )
    .width(Length::Fill)
    .align_x(direction::end())
    .into()
}

/// The button that copies `value`, confirming once it did.
fn copy_button<'a>(forms: &NetworkForms, id: &str, value: String) -> Element<'a, Message> {
    let label = if forms.copied.as_deref() == Some(id) {
        fl!("settings-network-copied")
    } else {
        fl!("settings-network-copy")
    };
    link_button(id.into(), label, edit(Edit::Copy(id.into(), value)))
}

/// "Ethernet", numbered when there are several.
fn ethernet_title(several: bool, index: usize) -> String {
    if several {
        let number = index + 1;
        fl!("settings-network-ethernet-numbered", number = number)
    } else {
        fl!("settings-network-ethernet")
    }
}

/// "Connected · 1 Gb/s · 192.168.1.20", or why it is not.
fn ethernet_status(link: &model::Wired<'_>) -> String {
    if !link.plugged {
        return fl!("settings-network-wired-unplugged");
    }
    if !link.connected {
        return fl!("settings-network-disconnected");
    }
    let mut parts = vec![fl!("settings-network-connected")];
    parts.extend(link.facts.rate.map(model::rate));
    parts.extend(link.facts.address());
    parts.join(" · ")
}

/// A VPN: its name and kind, a switch, and its details.
fn vpn_row<'a>(page: &'a NetworkPage, connection: &'a Connection) -> Element<'a, Message> {
    let target = Target::from(connection);
    let (on, action) = match &connection.active {
        Some((path, _)) => (true, NetworkAction::Deactivate(path.clone())),
        None => (false, NetworkAction::Activate(target)),
    };
    let control = action.control();
    let on = page.live.pending(&control).map_or(on, |_| !on);
    let kind = match &connection.kind {
        ConnectionKind::WireGuard => "WireGuard".to_owned(),
        ConnectionKind::Vpn(service) => service.rsplit('.').next().unwrap_or("VPN").to_owned(),
        _ => "VPN".to_owned(),
    };
    let row = direction::row([
        glyph(
            Glyph::Vpn,
            18.0,
            if on {
                kit::Tint::Accent
            } else {
                kit::Tint::Muted
            },
        ),
        container(titled(connection.id.clone(), Some(kind)))
            .width(Length::Fill)
            .into(),
        bare_switch(
            format!("network-vpn-{}", connection.uuid),
            connection.id.clone(),
            on,
            apply(action),
        ),
        chevron(
            subpage_key(&Subpage::Vpn(connection.uuid.clone())),
            fl!("settings-network-details-of", name = connection.id.as_str()),
            edit(Edit::Open(Some(Subpage::Vpn(connection.uuid.clone())))),
        ),
    ])
    .spacing(12)
    .align_y(Alignment::Center);
    let mut item = column![container(row).padding([0, 8])].spacing(4);
    if page.live.control(&control) != crate::live::ControlStatus::Idle {
        item = item.push(page.control_status(&control, message));
    }
    item.into()
}

/// The change that connects a saved or open network from its row.
fn connect(row: &WifiRow<'_>) -> NetworkAction {
    match row.source {
        Source::Manager { ap, .. } => NetworkAction::Connect(ap.clone()),
        Source::Iwd(network) => NetworkAction::Iwd(IwdAction::Connect(network.clone(), None)),
    }
}

/// The change an open join form asks for.
fn join_action(forms: &NetworkForms, state: &NetworkState, join: &Join) -> Option<NetworkAction> {
    let password = forms.get(Field::Password).to_owned();
    match (&state.backend, join) {
        (Backend::Iwd(_), Join::Row(id)) => {
            let rows = model::wifi_rows(state);
            let row = rows.iter().find(|row| row.id == *id)?;
            let Source::Iwd(network) = row.source else {
                return None;
            };
            Some(NetworkAction::Iwd(IwdAction::Connect(
                network.clone(),
                Some(password).filter(|password| !password.is_empty()),
            )))
        }
        (Backend::Iwd(iwd), Join::Hidden) => {
            let device = iwd
                .wifi
                .as_ref()?
                .devices
                .iter()
                .find(|device| device.state.is_some())?
                .clone();
            Some(NetworkAction::Iwd(IwdAction::JoinHidden {
                device,
                name: forms.get(Field::Ssid).to_owned(),
                passphrase: Some(password).filter(|password| !password.is_empty()),
            }))
        }
        (Backend::Manager(manager), join) => {
            let storage = if forms.remember {
                SecretStorage::System
            } else {
                SecretStorage::Ask
            };
            let security = match forms.security.as_str() {
                "open" => WifiSecurity::Open,
                "enterprise" => WifiSecurity::Enterprise(Enterprise {
                    method: METHODS
                        .iter()
                        .find(|(id, _)| *id == forms.method)
                        .map(|(_, method)| *method),
                    phase2: PHASE2
                        .iter()
                        .find(|(label, _)| *label == forms.phase2)
                        .map(|(_, phase2)| *phase2),
                    identity: forms.get(Field::Identity).into(),
                    anonymous_identity: forms.get(Field::Anonymous).into(),
                    ca_certificate: path(forms.get(Field::Ca)),
                    domain: forms.get(Field::Domain).into(),
                    password,
                    client_certificate: path(forms.get(Field::ClientCertificate)),
                    private_key: path(forms.get(Field::PrivateKey)),
                    private_key_password: forms.get(Field::KeyPassword).into(),
                    storage,
                }),
                other => WifiSecurity::Personal {
                    password,
                    sae: other == "sae",
                    storage,
                },
            };
            let (ssid, device, hidden) = match join {
                Join::Row(id) => {
                    let rows = model::wifi_rows(state);
                    let row = rows.iter().find(|row| row.id == *id)?;
                    let Source::Manager { ap, .. } = row.source else {
                        return None;
                    };
                    (ap.ssid.clone(), ap.device.clone(), false)
                }
                Join::Hidden => (
                    forms.get(Field::Ssid).as_bytes().to_vec(),
                    wifi_device(manager)?.to_owned(),
                    true,
                ),
            };
            Some(NetworkAction::Join {
                ssid,
                security,
                hidden,
                device,
            })
        }
    }
}

/// Fill the IP and proxy editors from a saved connection.
fn load_connection(forms: &mut NetworkForms, connection: &Connection) {
    let method = |method: &str| {
        IP_METHODS
            .iter()
            .find(|id| **id == method || (**id == "disabled" && method == "ignore"))
            .map_or(IP_METHODS[0], |id| id)
            .to_owned()
    };
    forms.ip4 = method(&connection.ipv4.method);
    forms.ip6 = method(&connection.ipv6.method);
    for (address, gateway, dns, ip) in [
        (
            Field::Ip4Address,
            Field::Ip4Gateway,
            Field::Ip4Dns,
            &connection.ipv4,
        ),
        (
            Field::Ip6Address,
            Field::Ip6Gateway,
            Field::Ip6Dns,
            &connection.ipv6,
        ),
    ] {
        forms.set(address, &ip.addresses.join(", "));
        forms.set(gateway, ip.gateway.as_deref().unwrap_or(""));
        forms.set(dns, &ip.dns.join(", "));
    }
    let (proxy, value) = match &connection.proxy {
        Proxy::None => (PROXY[0], String::new()),
        Proxy::Automatic { url } => (PROXY[1], url.clone()),
        Proxy::Manual { server } => (PROXY[2], server.clone()),
    };
    forms.proxy = proxy.into();
    forms.set(Field::Proxy, &value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_services::{
        network::{
            Connectivity,
            manager::{AccessPoint, Device, Overview},
            secret_agent::SecretField,
        },
        rfkill::Airplane,
    };

    fn ap(name: &str, security: Security) -> AccessPoint {
        AccessPoint {
            path: format!("/ap/{name}/{security:?}"),
            device: "/wifi".into(),
            ssid: name.as_bytes().to_vec(),
            strength: 70,
            security,
            active: false,
            frequency: 2437,
        }
    }

    fn manager(access_points: Vec<AccessPoint>) -> NetworkState {
        NetworkState {
            backend: Backend::Manager(ManagerState {
                overview: Overview {
                    connectivity: Connectivity::Full,
                    wireless_enabled: true,
                    wireless_hardware_enabled: true,
                    devices: vec![Device {
                        path: "/wifi".into(),
                        interface: "wlan0".into(),
                        kind: DeviceKind::Wifi,
                        state: 30,
                        connection: None,
                        addresses: Vec::new(),
                        gateway: None,
                        dns: Vec::new(),
                        hw_address: String::new(),
                        bitrate: None,
                        connectivity: Connectivity::Unknown,
                    }],
                    access_points,
                    ..Default::default()
                },
                question: None,
                agent: true,
            }),
            airplane: Airplane::default(),
        }
    }

    fn load(state: &mut State, network: NetworkState) -> Task<Message> {
        let event = Event::Changed(Ok(network));
        let _ = state.network.update(event.clone(), message);
        state.network_event(&event)
    }

    #[test]
    fn a_deep_link_waits_for_its_network_to_appear() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let _ = state.deep_link(NetworkLink {
            ssid: "eduroam".into(),
            security: Some(Security::Enterprise),
            view: model::View::Join,
        });
        // The first reading, before a scan finds it, keeps the link.
        let _ = load(&mut state, manager(vec![ap("Home", Security::Personal)]));
        assert!(state.network_forms.route.is_some());
        assert_eq!(state.network_forms.join, None);
        let _ = load(
            &mut state,
            manager(vec![
                ap("Home", Security::Personal),
                ap("eduroam", Security::Enterprise),
            ]),
        );
        assert!(state.network_forms.route.is_none());
        assert_eq!(
            state.network_forms.join,
            Some(Join::Row(WifiId::new(*b"eduroam", Security::Enterprise)))
        );
    }

    #[test]
    fn a_join_reaches_the_network_it_was_opened_for_and_checks_the_password_first() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let twins = manager(vec![
            ap("Twin", Security::Open),
            ap("Twin", Security::Personal),
        ]);
        let _ = load(&mut state, twins.clone());
        let personal = WifiId::new(*b"Twin", Security::Personal);
        let _ = state.network_edit(Edit::Row(personal.clone()));
        assert_eq!(state.network_forms.join, Some(Join::Row(personal.clone())));
        // Too short: refused here, nothing is sent, the form stays.
        let _ = state.network_edit(Edit::Text(Field::Password, "short".into()));
        let _ = state.network_edit(Edit::SubmitJoin);
        assert_eq!(
            state.network_forms.join_error.as_deref(),
            Some(fl!("settings-network-password-length").as_str())
        );
        assert!(state.network.live.pending(&personal.control()).is_none());
        let _ = state.network_edit(Edit::Text(Field::Password, "twin password".into()));
        assert_eq!(state.network_forms.join_error, None);
        let action = join_action(
            &state.network_forms,
            &twins,
            state.network_forms.join.as_ref().unwrap(),
        )
        .unwrap();
        let NetworkAction::Join { ssid, security, .. } = &action else {
            panic!("a new profile");
        };
        assert_eq!(ssid, b"Twin");
        assert!(matches!(security, WifiSecurity::Personal { .. }));
        assert_eq!(action.control(), personal.control());
        // The open twin connects at once, through its own access point.
        let open = WifiId::new(*b"Twin", Security::Open);
        let rows = model::wifi_rows(&twins);
        let row = rows.iter().find(|row| row.id == open).unwrap();
        let NetworkAction::Connect(ap) = connect(row) else {
            panic!("a direct connection");
        };
        assert_eq!(ap.security, Security::Open);
    }

    #[test]
    fn join_waits_for_eight_bytes_and_typing_clears_a_refusal() {
        assert!(!long_enough("seven77"));
        assert!(long_enough("eight888"));
        // Eight bytes, fewer characters.
        assert!(long_enough("ééééé"));
        let (_root, mut state) = crate::ui::tests::fresh();
        let network = manager(vec![ap("Neighbour", Security::Personal)]);
        let _ = load(&mut state, network.clone());
        let id = WifiId::new(*b"Neighbour", Security::Personal);
        let _ = state.network_edit(Edit::Row(id.clone()));
        let _ = state.network_edit(Edit::Text(Field::Password, "wrong password".into()));
        let join = join_action(&state.network_forms, &network, &Join::Row(id.clone())).unwrap();
        let _ = state.network.update(Event::Apply(join.clone()), message);
        let _ = state.network.update(
            Event::Applied(
                join,
                Err(crate::live::ServiceError::Failed("refused".into())),
            ),
            message,
        );
        assert_ne!(
            state.network.live.control(&id.control()),
            crate::live::ControlStatus::Idle
        );
        // The typed text stays; typing again dismisses the refusal.
        assert_eq!(state.network_forms.get(Field::Password), "wrong password");
        let task = state.network_edit(Edit::Text(Field::Password, "wrong passwor".into()));
        assert!(task.units() > 0);
    }

    #[test]
    fn network_manager_retry_only_marks_the_draft_it_refused() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let mut network = manager(vec![ap("Neighbour", Security::Personal)]);
        let id = WifiId::new(*b"Neighbour", Security::Personal);
        let join = Join::Row(id.clone());
        let _ = load(&mut state, network.clone());
        let _ = state.network_edit(Edit::Row(id.clone()));
        // Joining saves a profile; it was renamed since, and its UUID still
        // ties it to the network.
        let Backend::Manager(manager_state) = &mut network.backend else {
            unreachable!();
        };
        manager_state
            .overview
            .connections
            .push(profile(&id, "Upstairs", None));
        let _ = state.network_edit(Edit::Text(Field::Password, "first password".into()));
        let _ = state.network_edit(Edit::SubmitJoin);

        let with_retry = |id| {
            let mut network = network.clone();
            let Backend::Manager(manager) = &mut network.backend else {
                unreachable!();
            };
            manager.question = Some(Question {
                id,
                connection: "Upstairs".into(),
                uuid: "neighbour".into(),
                setting: "802-11-wireless-security".into(),
                fields: vec![SecretField {
                    key: "psk".into(),
                    label: "Password".into(),
                }],
                retry: true,
            });
            network
        };
        let refused = |state: &State| {
            inline_password_refused(
                &state.network_forms,
                state.network.live.state().unwrap(),
                &join,
            )
        };
        let _ = load(&mut state, with_retry(1));
        assert!(refused(&state));

        let _ = state.network_edit(Edit::Text(Field::Password, "second password".into()));
        let _ = load(&mut state, with_retry(1));
        assert!(!refused(&state));
        assert!(inline_question(state.network.live.state().unwrap(), &join).is_some());
        let _ = state.network_edit(Edit::SubmitJoin);
        assert!(!refused(&state));
        let _ = load(&mut state, with_retry(2));
        assert!(refused(&state));
        // Another profile's question, even one named after this network,
        // is not this form's.
        let mut other = with_retry(3);
        if let Backend::Manager(manager) = &mut other.backend
            && let Some(question) = &mut manager.question
        {
            question.uuid = "elsewhere".into();
            question.connection = "Neighbour".into();
        }
        let _ = load(&mut state, other);
        assert!(inline_question(state.network.live.state().unwrap(), &join).is_none());
    }

    /// A saved profile for `id`, active in state `active`.
    fn profile(id: &WifiId, name: &str, active: Option<u32>) -> Connection {
        Connection {
            path: "/settings/1".into(),
            uuid: "neighbour".into(),
            id: name.into(),
            kind: ConnectionKind::Wifi {
                ssid: id.ssid.clone(),
                security: id.security,
                hotspot: false,
                hidden: false,
            },
            autoconnect: true,
            metered: Metered::default(),
            ipv4: IpConfig::default(),
            ipv6: IpConfig::default(),
            proxy: Proxy::default(),
            active: active.map(|state| ("/active/1".into(), state)),
        }
    }

    #[test]
    fn on_iwd_a_hidden_network_with_a_blank_password_joins_as_open() {
        use canopa_services::network::iwd;
        let (_root, mut state) = crate::ui::tests::fresh();
        let iwd_state = NetworkState {
            backend: Backend::Iwd(crate::network::IwdState {
                wifi: Some(iwd::Overview {
                    devices: vec![iwd::Device {
                        path: "/wlan0".into(),
                        name: "wlan0".into(),
                        powered: true,
                        state: Some("disconnected".into()),
                        scanning: false,
                        diagnostics: None,
                    }],
                    ..Default::default()
                }),
                links: None,
            }),
            airplane: Airplane::default(),
        };
        let _ = load(&mut state, iwd_state.clone());
        let _ = state.network_edit(Edit::JoinHidden);
        // Spaces may be part of a network's name: it is sent as typed.
        let _ = state.network_edit(Edit::Text(Field::Ssid, " Attic ".into()));
        // Submitting is not refused for length...
        let _ = state.network_edit(Edit::SubmitJoin);
        assert_eq!(state.network_forms.join_error, None);
        // ...and joins without a passphrase.
        assert!(matches!(
            join_action(&state.network_forms, &iwd_state, &Join::Hidden),
            Some(NetworkAction::Iwd(IwdAction::JoinHidden {
                passphrase: None,
                ref name,
                ..
            })) if name == " Attic "
        ));
        // A typed password is held to the WPA rule.
        let _ = state.network_edit(Edit::Text(Field::Password, "short".into()));
        let _ = state.network_edit(Edit::SubmitJoin);
        assert!(state.network_forms.join_error.is_some());
    }

    #[test]
    fn a_deep_link_lands_on_the_first_field_of_what_it_opens() {
        let network = manager(vec![
            ap("Neighbour", Security::Personal),
            ap("eduroam", Security::Enterprise),
            ap("Cafe", Security::Open),
        ]);
        let route = |ssid: &str, view| {
            model::route(
                &network,
                &NetworkLink {
                    ssid: ssid.into(),
                    security: None,
                    view,
                },
            )
            .unwrap()
        };
        let lands = |ssid, view| landing(&network, &route(ssid, view));
        assert_eq!(
            lands("", model::View::Hidden),
            Landing::Field("network-ssid")
        );
        assert_eq!(
            lands("Neighbour", model::View::Join),
            Landing::Field("network-password")
        );
        assert_eq!(
            lands("eduroam", model::View::Join),
            Landing::Field("network-identity")
        );
        assert_eq!(lands("Neighbour", model::View::Details), Landing::Top);
        // An open network needs no form: the list stays as it is.
        assert_eq!(lands("Cafe", model::View::Join), Landing::Stay);
    }

    #[test]
    fn a_hidden_network_link_with_wifi_off_lands_on_the_switch_then_the_form() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let mut off = manager(vec![ap("Home", Security::Personal)]);
        if let Backend::Manager(manager) = &mut off.backend {
            manager.overview.wireless_enabled = false;
        }
        let _ = load(&mut state, off);
        let _ = state.deep_link(NetworkLink {
            ssid: "Attic".into(),
            security: None,
            view: model::View::Hidden,
        });
        assert_eq!(state.network_forms.join, Some(Join::Hidden));
        assert_eq!(state.network_forms.get(Field::Ssid), "Attic");
        assert_eq!(
            state.network_forms.landing,
            Some(Landing::Field("network-ssid"))
        );
        // Wi-Fi comes on: the form shows and the name field takes the focus.
        let task = load(&mut state, manager(vec![ap("Home", Security::Personal)]));
        assert_eq!(state.network_forms.landing, None);
        assert!(task.units() > 0);
    }

    #[test]
    fn an_enterprise_join_waits_for_a_username() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let _ = load(
            &mut state,
            manager(vec![ap("eduroam", Security::Enterprise)]),
        );
        let _ = state.network_edit(Edit::Row(WifiId::new(*b"eduroam", Security::Enterprise)));
        let _ = state.network_edit(Edit::Text(Field::Password, "secret".into()));
        assert!(!enterprise_ready(&state.network_forms));
        assert_eq!(state.network_edit(Edit::SubmitJoin).units(), 0);
        let _ = state.network_edit(Edit::Text(Field::Identity, "me@example.edu".into()));
        assert!(enterprise_ready(&state.network_forms));
        assert!(state.network_edit(Edit::SubmitJoin).units() > 0);
    }

    #[test]
    fn a_join_being_tried_holds_its_form_until_it_ends() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let network = manager(vec![ap("Neighbour", Security::Personal)]);
        let _ = load(&mut state, network.clone());
        let id = WifiId::new(*b"Neighbour", Security::Personal);
        let _ = state.network_edit(Edit::Row(id.clone()));
        let _ = state.network_edit(Edit::Text(Field::Password, "first password".into()));
        let join = join_action(&state.network_forms, &network, &Join::Row(id.clone())).unwrap();
        let _ = state.network.update(Event::Apply(join.clone()), message);
        // While it runs: no second attempt, no edits, no cancel.
        assert!(state.join_busy());
        assert_eq!(state.network_edit(Edit::SubmitJoin).units(), 0);
        let _ = state.network_edit(Edit::Text(Field::Password, "second".into()));
        assert_eq!(state.network_forms.get(Field::Password), "first password");
        let _ = state.network_edit(Edit::CloseJoin);
        assert_eq!(state.network_forms.join, Some(Join::Row(id.clone())));
        // Clicking its row, another, or a chevron leaves the form alone.
        let _ = state.network_edit(Edit::Row(id.clone()));
        let _ = state.network_edit(Edit::JoinHidden);
        let _ = state.network_edit(Edit::Open(Some(Subpage::Known)));
        assert_eq!(state.network_forms.join, Some(Join::Row(id.clone())));
        assert_eq!(state.network_forms.subpage, None);
        // Refused: the form is the person's again, and leaving it focuses
        // the row it opened from.
        let _ = state.network.update(
            Event::Applied(
                join,
                Err(crate::live::ServiceError::Failed("refused".into())),
            ),
            message,
        );
        assert!(!state.join_busy());
        let task = state.network_edit(Edit::CloseJoin);
        assert_eq!(state.network_forms.join, None);
        assert!(task.units() > 0);
    }

    #[test]
    fn back_from_details_focuses_what_opened_them() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let id = WifiId::new(*b"Home", Security::Personal);
        let mut network = manager(vec![ap("Home", Security::Personal)]);
        if let Backend::Manager(manager) = &mut network.backend {
            manager
                .overview
                .connections
                .push(profile(&id, "Home", Some(2)));
        }
        let _ = load(&mut state, network);
        // The connected row opens its details itself.
        let _ = state.network_edit(Edit::Row(id.clone()));
        assert_eq!(state.network_forms.subpage, Some(Subpage::Wifi(id.clone())));
        let _ = state.network_edit(Edit::Open(None));
        assert_eq!(
            state.network_forms.focus().1,
            format!("network-{}", id.control())
        );
        // A chevron is the opener otherwise.
        let _ = state.network_edit(Edit::Open(Some(Subpage::Known)));
        let _ = state.network_edit(Edit::Open(None));
        assert_eq!(state.network_forms.focus().1, subpage_key(&Subpage::Known));
    }

    #[test]
    fn a_password_read_for_a_share_left_behind_is_dropped() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let _ = load(&mut state, manager(vec![ap("Home", Security::Personal)]));
        let _ = state.network_edit(Edit::Share("/saved/home".into()));
        let request = state.network_forms.share_request;
        // The person moves on before the reply arrives.
        let _ = state.network_edit(Edit::Open(Some(Subpage::Known)));
        let _ = state.network_edit(Edit::Shared(
            request,
            "/saved/home".into(),
            Ok(Some("home password".into())),
        ));
        assert!(state.network_forms.shared.is_none());
        // The reply to the current request is shown.
        let _ = state.network_edit(Edit::Share("/saved/home".into()));
        let request = state.network_forms.share_request;
        let _ = state.network_edit(Edit::Shared(
            request,
            "/saved/home".into(),
            Ok(Some("home password".into())),
        ));
        assert!(state.network_forms.shared.is_some());
        // Hiding the code drops the password, and a late reply too.
        let _ = state.network_edit(Edit::HideShare);
        assert!(state.network_forms.shared.is_none());
        let _ = state.network_edit(Edit::Shared(
            request,
            "/saved/home".into(),
            Ok(Some("home password".into())),
        ));
        assert!(state.network_forms.shared.is_none());
    }

    #[test]
    fn a_deep_link_arriving_during_a_join_waits_for_it() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let network = manager(vec![
            ap("Neighbour", Security::Personal),
            ap("Cafe", Security::Open),
        ]);
        let _ = load(&mut state, network.clone());
        let id = WifiId::new(*b"Neighbour", Security::Personal);
        let _ = state.network_edit(Edit::Row(id.clone()));
        let _ = state.network_edit(Edit::Text(Field::Password, "a password".into()));
        let join = join_action(&state.network_forms, &network, &Join::Row(id.clone())).unwrap();
        let _ = state.network.update(Event::Apply(join.clone()), message);
        let _ = state.deep_link(NetworkLink {
            ssid: "Cafe".into(),
            security: None,
            view: model::View::Details,
        });
        // The form, its text and its attempt stay.
        assert_eq!(state.network_forms.join, Some(Join::Row(id.clone())));
        assert_eq!(state.network_forms.get(Field::Password), "a password");
        assert!(state.network_forms.route.is_some());
        // The attempt ends: the link goes where it asked.
        let event = Event::Applied(
            join,
            Err(crate::live::ServiceError::Failed("refused".into())),
        );
        let _ = state.network.update(event.clone(), message);
        let _ = state.network_event(&event);
        assert_eq!(
            state.network_forms.subpage,
            Some(Subpage::Wifi(WifiId::new(*b"Cafe", Security::Open)))
        );
    }

    #[test]
    fn a_revealed_code_scrolls_only_as_far_as_it_takes_to_show_whole() {
        let mut whole = Reveal::whole(QR_CODE);
        whole.viewport = Some((600.0, 0.0));
        // Already on screen: no scroll.
        assert_eq!(whole.offset(100.0, 156.0), None);
        // Below the fold: just enough to show its bottom, with some air.
        assert_eq!(whole.offset(700.0, 156.0), Some(272.0));
        // Above the view: back to its top.
        whole.viewport = Some((600.0, 900.0));
        assert_eq!(whole.offset(700.0, 156.0), Some(684.0));
        // A field revealed for a deep link sits a margin below the top.
        assert_eq!(Reveal::new("network-ssid").offset(500.0, 30.0), Some(380.0));
    }

    #[test]
    fn going_elsewhere_ends_a_deep_links_wait() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let _ = state.deep_link(NetworkLink {
            ssid: "eduroam".into(),
            security: None,
            view: model::View::Join,
        });
        let _ = load(&mut state, manager(vec![ap("Home", Security::Personal)]));
        assert!(state.network_forms.route.is_some());
        let _ = state.network_edit(Edit::Open(Some(Subpage::Known)));
        assert!(state.network_forms.route.is_none());
        // The network appearing later leaves the person where they went.
        let _ = load(
            &mut state,
            manager(vec![
                ap("Home", Security::Personal),
                ap("eduroam", Security::Enterprise),
            ]),
        );
        assert_eq!(state.network_forms.join, None);
        assert_eq!(state.network_forms.subpage, Some(Subpage::Known));
    }

    #[test]
    fn joining_closes_the_form_when_the_link_has_no_internet() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let mut network = manager(vec![ap("Neighbour", Security::Personal)]);
        let id = WifiId::new(*b"Neighbour", Security::Personal);
        let _ = load(&mut state, network.clone());
        let _ = state.network_edit(Edit::Row(id.clone()));
        let _ = state.network_edit(Edit::Text(Field::Password, "a password".into()));
        let _ = state.network_edit(Edit::SubmitJoin);
        let Backend::Manager(manager) = &mut network.backend else {
            unreachable!();
        };
        manager.overview.devices[0].connectivity = Connectivity::None;
        manager
            .overview
            .connections
            .push(profile(&id, &id.name(), Some(2)));
        assert_eq!(model::wifi_rows(&network)[0].link, Link::NoInternet);
        let _ = load(&mut state, network);
        assert_eq!(state.network_forms.join, None);
        assert!(state.network_forms.get(Field::Password).is_empty());
    }
}
