use crate::theme;

/// Connectivity level reported by the active backend.
pub use canopa_services::network::Connectivity as NetworkConnectivity;
pub use canopa_services::network::NetworkKind;

/// Runtime state for the network module: the status reading and the radios.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetworkState {
    pub connectivity: NetworkConnectivity,
    /// Connection label: NM profile name or networkd's sorted usable link names.
    pub label: Option<String>,
    /// What carries the primary connection (NetworkManager only).
    pub kind: Option<NetworkKind>,
    /// Active VPN connections (NetworkManager only).
    pub vpn: Vec<String>,
    /// The Wi-Fi radio and link, when the machine has a Wi-Fi device.
    pub wifi: Option<WifiStatus>,
    /// A wired link is connected.
    pub wired: bool,
    /// Airplane mode, from every radio's rfkill blocks.
    pub airplane: Airplane,
    /// Why the last Wi-Fi switch was refused, until the next click, a short
    /// while, or the next reading.
    pub wifi_refusal: Option<String>,
    /// Why the last airplane mode switch was refused, the same way.
    pub airplane_refusal: Option<String>,
}

pub use canopa_services::network::WifiStatus;
pub use canopa_services::rfkill::Airplane;

/// Events emitted by the network subscription.
#[derive(Debug, Clone, PartialEq)]
pub enum NetworkEvent {
    StateChanged(NetworkState),
    Unavailable,
}

/// The bar's network icon: what carries traffic, with its signal, and badges
/// for a connection without internet (or behind a sign-in page) and for an
/// active VPN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BarIcon {
    pub glyph: Glyph,
    /// No internet, or a sign-in page, on a connection that is up.
    pub alert: bool,
    pub vpn: bool,
    /// A Wi-Fi connection attempt is running: the icon pulses.
    pub connecting: bool,
}

impl BarIcon {
    pub(crate) fn of(state: &NetworkState) -> Self {
        let wifi = state.wifi.as_ref();
        let link = wifi.and_then(|wifi| wifi.network.as_ref().filter(|_| wifi.enabled));
        let connecting = wifi.is_some_and(|wifi| wifi.enabled && wifi.connecting);
        let bars = |link: &WifiLink| canopa_services::network::signal_bars(link.strength);
        // The primary connection: NetworkManager names it; networkd does not,
        // and a wired link usually carries traffic over Wi-Fi.
        let ethernet_primary = match state.kind {
            Some(kind) => kind == NetworkKind::Wired,
            None => state.wired,
        };
        let glyph = if state.airplane.enabled {
            Glyph::Airplane
        } else if connecting {
            Glyph::Signal(link.map_or(4, bars))
        } else if ethernet_primary {
            Glyph::Ethernet
        } else if let Some(link) = link {
            Glyph::Signal(bars(link))
        } else if state.wired {
            Glyph::Ethernet
        } else if wifi.is_some_and(|wifi| !wifi.enabled) {
            Glyph::WifiOff
        } else if wifi.is_some() {
            Glyph::Signal(0)
        } else {
            // networkd without iwd: a link's kind is unknown.
            match state.connectivity {
                NetworkConnectivity::Full | NetworkConnectivity::Connected => Glyph::Ethernet,
                _ => Glyph::WifiOff,
            }
        };
        let up = link.is_some() || state.wired || state.label.is_some();
        Self {
            glyph,
            alert: up
                && !connecting
                && !state.airplane.enabled
                && matches!(
                    state.connectivity,
                    NetworkConnectivity::Portal
                        | NetworkConnectivity::Limited
                        | NetworkConnectivity::None
                ),
            vpn: !state.vpn.is_empty(),
            connecting,
        }
    }

    /// The icon token `embedded_icon` resolves:
    /// `canopa:network/<glyph symbol>[+alert][+vpn]`.
    pub(crate) fn token(self) -> String {
        let mut token = format!("{NETWORK_TOKEN}{}", self.glyph.symbol());
        if self.alert {
            token.push_str("+alert");
        }
        if self.vpn {
            token.push_str("+vpn");
        }
        token
    }
}

use canopa_services::network::WifiLink;

const NETWORK_TOKEN: &str = "canopa:network/";

/// The SVG of a `canopa:network/…` token: a network glyph with its badges
/// cut out of it, an alert dot at the bottom and a shield at the top.
pub(crate) fn icon_source(token: &str) -> Option<&'static [u8]> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static SOURCES: LazyLock<Mutex<HashMap<String, &'static [u8]>>> =
        LazyLock::new(Default::default);
    let rest = token.strip_prefix(NETWORK_TOKEN)?;
    let mut parts = rest.split('+');
    let glyph = Glyph::from_symbol(parts.next()?)?;
    let (mut alert, mut vpn) = (false, false);
    for badge in parts {
        match badge {
            "alert" => alert = true,
            "vpn" => vpn = true,
            _ => return None,
        }
    }
    let mut sources = SOURCES.lock().expect("network icon cache lock");
    if let Some(source) = sources.get(token) {
        return Some(source);
    }
    let svg = glyph.source();
    let open = svg.find('>')? + 1;
    let body = &svg[open..svg.rfind("</svg>")?];
    let mut cuts = String::new();
    let mut badges = String::new();
    if alert {
        cuts.push_str(r#"<circle cx="19.5" cy="19.5" r="4.6" fill="black"/>"#);
        badges.push_str(r#"<circle cx="19.5" cy="19.5" r="3" fill="white" stroke="none"/>"#);
    }
    if vpn {
        cuts.push_str(r#"<rect x="14" y="0" width="10" height="11" fill="black"/>"#);
        badges.push_str(
            r#"<path d="M19.5 1.5l3.5 1.4v2.6c0 2.2-1.5 3.9-3.5 4.5-2-.6-3.5-2.3-3.5-4.5V2.9z" fill="white" stroke="none"/>"#,
        );
    }
    let composed = format!(
        r#"{}<defs><mask id="badges"><rect width="24" height="24" fill="white"/>{cuts}</mask></defs><g mask="url(#badges)">{body}</g>{badges}</svg>"#,
        &svg[..open]
    );
    let source: &'static [u8] = composed.into_bytes().leak();
    sources.insert(token.to_owned(), source);
    Some(source)
}

/// What the bar's tooltip and screen readers say: "Wi-Fi, Home, strong
/// signal", "Ethernet, no internet", "Airplane mode".
pub(crate) fn description(state: &NetworkState) -> String {
    let mut parts = Vec::new();
    let wifi = state.wifi.as_ref();
    // It leads with what the icon shows: Ethernet when it carries traffic.
    let ethernet = BarIcon::of(state).glyph == Glyph::Ethernet;
    if state.airplane.enabled {
        parts.push(fl!("shell-network-airplane"));
    } else if ethernet {
        parts.push(fl!("shell-network-ethernet"));
        if matches!(
            state.connectivity,
            NetworkConnectivity::Full
                | NetworkConnectivity::Connected
                | NetworkConnectivity::Unknown
        ) {
            parts.push(fl!("shell-network-link-connected"));
        }
    } else if let Some(wifi) = wifi.filter(|wifi| wifi.enabled) {
        parts.push(fl!("shell-network-wifi"));
        match (&wifi.network, wifi.connecting) {
            (Some(link), true) => parts.push(fl!(
                "shell-network-connecting-to",
                network = link.ssid.clone()
            )),
            (None, true) => parts.push(fl!("shell-network-connecting")),
            (Some(link), false) => {
                parts.push(link.ssid.clone());
                parts.push(match canopa_services::network::signal_bars(link.strength) {
                    4 => fl!("shell-network-signal-strong"),
                    3 => fl!("shell-network-signal-good"),
                    2 => fl!("shell-network-signal-fair"),
                    _ => fl!("shell-network-signal-weak"),
                });
            }
            (None, false) => parts.push(fl!("shell-network-not-connected")),
        }
    } else if wifi.is_some() {
        parts.push(fl!("shell-network-wifi-off"));
    }
    if parts.is_empty() {
        parts.push(NetworkModule::default_label(state));
    }
    let up = wifi.is_some_and(|wifi| wifi.network.is_some()) || state.wired;
    if up && !state.airplane.enabled {
        match state.connectivity {
            NetworkConnectivity::Portal => parts.push(fl!("shell-network-sign-in")),
            NetworkConnectivity::Limited | NetworkConnectivity::None => {
                parts.push(fl!("shell-network-no-internet"))
            }
            _ => {}
        }
    }
    for vpn in &state.vpn {
        parts.push(fl!("shell-network-vpn-named", name = vpn.clone()));
    }
    parts.join(", ")
}

fn icon_str(network: &NetworkState) -> String {
    BarIcon::of(network).token()
}

fn connectivity_state(connectivity: &NetworkConnectivity) -> &'static str {
    match connectivity {
        NetworkConnectivity::Full => "full",
        NetworkConnectivity::Limited => "limited",
        NetworkConnectivity::None => "none",
        NetworkConnectivity::Unknown => "unknown",
        NetworkConnectivity::Connected => "connected",
        NetworkConnectivity::Portal => "portal",
    }
}

/// The icon's tint: a warning while the connection has no internet, and a
/// gentle pulse while Wi-Fi connects (none under reduced motion).
fn icon_color(state: &NetworkState) -> iced::Color {
    let icon = BarIcon::of(state);
    let color = if icon.alert {
        theme::palette().warning
    } else {
        theme::palette().text
    };
    if icon.connecting && !theme::appearance().reduced_motion() {
        static START: std::sync::LazyLock<std::time::Instant> =
            std::sync::LazyLock::new(std::time::Instant::now);
        let phase = (START.elapsed().as_secs_f32() / 1.6 * std::f32::consts::TAU).sin();
        return color.scale_alpha(0.7 + 0.3 * phase);
    }
    color
}

use canopa_ui::network_glyphs::Glyph;

/// The Quick settings row: Wi-Fi whenever the machine has a Wi-Fi device,
/// else Ethernet, else the connection in general.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuickRow {
    pub title: String,
    pub glyph: Glyph,
    /// "Home · Ethernet", "Off", "Not connected", "Connecting to Home".
    pub summary: String,
    pub end: QuickEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuickEnd {
    /// The Wi-Fi radio's switch, on or off.
    Switch(bool),
    /// Opens the panel for a connection that is up.
    Connected,
    Navigate,
}

impl QuickRow {
    pub(crate) fn of(state: &NetworkState) -> Self {
        // " · VPN Office" on the Ethernet row while a VPN carries its traffic.
        let extras = || {
            let mut extras = String::new();
            for vpn in &state.vpn {
                extras.push_str(" · ");
                extras.push_str(&fl!("shell-network-vpn-named", name = vpn.clone()));
            }
            extras
        };
        if let Some(wifi) = &state.wifi {
            let ssid = wifi.network.as_ref().map(|link| link.ssid.clone());
            // The row describes Wi-Fi alone: off during airplane mode too,
            // which the Airplane tile and the bar icon already say.
            let summary = if state.airplane.enabled || !wifi.enabled {
                fl!("shell-switch-off")
            } else if wifi.connecting {
                match ssid {
                    Some(ssid) => fl!("shell-network-connecting-to", network = ssid),
                    None => fl!("shell-network-connecting"),
                }
            } else {
                ssid.unwrap_or_else(|| fl!("shell-network-not-connected"))
            };
            let glyph = match &wifi.network {
                _ if !wifi.enabled => Glyph::WifiOff,
                Some(link) if !wifi.connecting => {
                    Glyph::Signal(canopa_services::network::signal_bars(link.strength))
                }
                _ => Glyph::Signal(0),
            };
            return Self {
                title: fl!("shell-network-wifi"),
                glyph,
                summary: state.wifi_refusal.clone().unwrap_or(summary),
                end: QuickEnd::Switch(wifi.enabled),
            };
        }
        if state.wired {
            return Self {
                title: fl!("shell-network-ethernet"),
                glyph: Glyph::Ethernet,
                summary: fl!("shell-network-connected") + &extras(),
                end: QuickEnd::Connected,
            };
        }
        let mut summary = NetworkModule::default_label(state);
        if !state.vpn.is_empty() {
            summary = fl!(
                "shell-network-with-vpn",
                description = summary,
                vpn = state.vpn.join(", ")
            );
        }
        let connected = matches!(
            state.connectivity,
            NetworkConnectivity::Full
                | NetworkConnectivity::Connected
                | NetworkConnectivity::Limited
                | NetworkConnectivity::Portal
        );
        Self {
            title: NetworkModule::card_title(state),
            glyph: if state.kind == Some(NetworkKind::Wired) {
                Glyph::Ethernet
            } else {
                Glyph::Signal(0)
            },
            summary,
            end: if connected {
                QuickEnd::Connected
            } else {
                QuickEnd::Navigate
            },
        }
    }
}

pub(super) struct NetworkModule {
    id: crate::modules::ModuleId,
    icons: crate::config::IconRulesConfig,
    format: crate::config::FormatConfig,
    content_rotation: crate::config::ContentRotation,
}

impl NetworkModule {
    #[cfg(test)]
    pub(super) fn new(
        id: crate::modules::ModuleId,
        icons: crate::config::IconRulesConfig,
        format: crate::config::FormatConfig,
    ) -> Self {
        Self::new_with_content_rotation(id, icons, format, crate::config::ContentRotation::None)
    }

    pub(super) fn new_with_content_rotation(
        id: crate::modules::ModuleId,
        icons: crate::config::IconRulesConfig,
        format: crate::config::FormatConfig,
        content_rotation: crate::config::ContentRotation,
    ) -> Self {
        NetworkModule {
            id,
            icons,
            format,
            content_rotation,
        }
    }

    /// The Quick settings card's title: what carries the connection.
    fn card_title(state: &NetworkState) -> String {
        match state.kind {
            Some(NetworkKind::Wireless) => fl!("shell-network-wifi"),
            Some(NetworkKind::Wired) => fl!("shell-network-wired"),
            Some(NetworkKind::Vpn) => fl!("shell-network-vpn"),
            Some(NetworkKind::Other) | None => fl!("shell-network-network"),
        }
    }

    fn default_label(state: &NetworkState) -> String {
        state
            .label
            .clone()
            .unwrap_or_else(|| match &state.connectivity {
                NetworkConnectivity::Full => fl!("shell-network-online"),
                NetworkConnectivity::Limited => fl!("shell-network-limited"),
                NetworkConnectivity::None => fl!("shell-network-offline"),
                NetworkConnectivity::Unknown => fl!("shell-network-unknown"),
                NetworkConnectivity::Connected => fl!("shell-network-connected"),
                NetworkConnectivity::Portal => fl!("shell-network-portal"),
            })
    }

    fn styled_segments_with_default(
        &self,
        network: &NetworkState,
        mode: crate::config::FormatMode,
        default_style: &crate::config::Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        use std::borrow::Cow;

        let icon = self
            .icons
            .icon_for_state(connectivity_state(&network.connectivity))
            .map_or_else(|| icon_str(network), str::to_owned)
            .to_string();
        let label = Self::default_label(network);
        let state = connectivity_state(&network.connectivity);
        crate::modules::view::render_format_segments(
            &self.format,
            mode,
            &[
                ("icon", Cow::Owned(icon)),
                ("value", Cow::Borrowed(label.as_str())),
                ("label", Cow::Borrowed(label.as_str())),
                ("state", Cow::Borrowed(state)),
            ],
            Some(state),
            default_style,
        )
    }
}

impl crate::modules::view::IconLabel for NetworkModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        self.content_rotation
    }
    fn accepts_state(&self, state: &crate::modules::ModuleState) -> bool {
        matches!(state, crate::modules::ModuleState::Network(_))
    }

    fn icon(&self, state: &crate::modules::ModuleState) -> String {
        match state {
            crate::modules::ModuleState::Network(s) => self
                .icons
                .icon_for_state(connectivity_state(&s.connectivity))
                .map_or_else(|| icon_str(s), str::to_owned),
            _ => String::new(),
        }
    }

    fn label(&self, state: &crate::modules::ModuleState) -> String {
        match state {
            crate::modules::ModuleState::Network(s) => Self::default_label(s),
            _ => String::new(),
        }
    }

    fn styled_segments_for_layout(
        &self,
        state: &crate::modules::ModuleState,
        layout: crate::modules::view::IconLabelLayout,
        default_style: &crate::config::Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        let crate::modules::ModuleState::Network(s) = state else {
            return None;
        };
        self.styled_segments_with_default(s, layout.into(), default_style)
    }

    fn color(&self, state: &crate::modules::ModuleState) -> iced::Color {
        match state {
            crate::modules::ModuleState::Network(s) => icon_color(s),
            _ => crate::theme::palette().text,
        }
    }
}

impl crate::modules::Module for NetworkModule {
    fn id(&self) -> crate::modules::ModuleId {
        self.id.clone()
    }

    fn kind(&self) -> crate::modules::ModuleKind {
        crate::modules::ModuleKind::Network
    }

    fn subscription(&self) -> iced::Subscription<crate::app::Message> {
        iced::Subscription::none() // fed via Message::Network from app.rs
    }

    fn data_source(&self) -> Option<&dyn crate::modules::data_source::ModuleDataSourceMapper> {
        Some(self)
    }
}

impl crate::modules::data_source::ModuleDataSourceMapper for NetworkModule {
    fn data_source_identity(&self) -> crate::modules::data_source::ModuleDataSourceIdentity {
        crate::modules::data_source::ModuleDataSourceIdentity::Network
    }

    fn map_data_source_state(
        &self,
        state: &crate::modules::data_source::ModuleDataSourceState,
    ) -> crate::modules::data_source::ModuleInstanceOutcome {
        let crate::modules::data_source::ModuleDataSourceState::Network(reading) = state else {
            return crate::modules::data_source::ModuleInstanceOutcome::Unavailable;
        };

        crate::modules::data_source::ModuleInstanceOutcome::Visible(
            crate::modules::ModuleState::Network(reading.clone()),
        )
    }
}

impl crate::modules::render::ModuleRender for NetworkModule {
    fn has_bar_panel_content(&self, _: &crate::modules::ModuleState) -> bool {
        true
    }

    fn render_bar_panel_with_style(
        &self,
        state: &crate::modules::ModuleState,
        _: &crate::config::Style,
        context: crate::modules::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, crate::app::Message>> {
        let row = match state {
            crate::modules::ModuleState::Network(network) => QuickRow::of(network),
            _ => QuickRow {
                title: fl!("shell-network-network"),
                glyph: Glyph::Signal(0),
                summary: fl!("shell-network-status-unavailable"),
                end: QuickEnd::Navigate,
            },
        };
        Some(crate::modules::view::panel_control(
            crate::theme::network_glyph_source(row.glyph),
            row.title,
            row.summary,
            match row.end {
                // The Wi-Fi radio's switch, on NetworkManager and iwd alike.
                QuickEnd::Switch(on) => super::view::PanelControlEnd::NavigateSwitch {
                    on,
                    toggle: Some(Box::new(crate::app::Message::QuickToggles(
                        crate::app::quick_toggles::Event::Toggle(
                            crate::app::quick_toggles::QuickToggle::Wireless(!on),
                        ),
                    ))),
                },
                QuickEnd::Connected => super::view::PanelControlEnd::NavigateActive,
                QuickEnd::Navigate => super::view::PanelControlEnd::Navigate,
            },
            context,
        ))
    }

    fn presentation(&self) -> Option<&dyn crate::modules::view::IconLabel> {
        Some(self)
    }

    fn tooltip_values(&self, state: &crate::modules::ModuleState) -> Vec<(&'static str, String)> {
        if let crate::modules::ModuleState::Network(n) = state {
            let icon = self
                .icons
                .icon_for_state(connectivity_state(&n.connectivity))
                .map_or_else(|| icon_str(n), str::to_owned);
            // The tooltip and screen readers describe the connection:
            // "Wi-Fi, Home, strong signal".
            let label = description(n);
            let s = connectivity_state(&n.connectivity).to_string();
            vec![
                ("icon", icon),
                ("value", Self::default_label(n)),
                ("label", label),
                ("state", s),
            ]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorValue, IconRulesConfig, SegmentStyles, Style, ThemeToken};
    use crate::modules::Module;
    use crate::modules::data_source::ModuleDataSourceMapper;
    use crate::modules::view::IconLabel;
    use std::collections::HashMap;

    fn format_config(field: &str, raw: &str) -> crate::config::FormatConfig {
        let template = crate::config::FormatTemplate::parse(
            &[raw],
            &["icon", "value", "label", "state"],
            "test.format",
        )
        .unwrap();
        match field {
            "collapsed" => crate::config::FormatConfig {
                collapsed: Some(template),
                ..Default::default()
            },
            "expanded" => crate::config::FormatConfig {
                expanded: Some(template),
                ..Default::default()
            },
            "horizontal" => crate::config::FormatConfig {
                horizontal: Some(template),
                ..Default::default()
            },
            _ => unreachable!(),
        }
    }

    fn styled_format_config() -> crate::config::FormatConfig {
        let mut template = crate::config::FormatTemplate::parse(
            &["{icon}"],
            &["icon", "value", "label", "state"],
            "test.format",
        )
        .unwrap();
        template.set_segment_styles(
            0,
            SegmentStyles::Stateful {
                default: None,
                by_state: vec![
                    (
                        "limited".to_string(),
                        Style {
                            color: Some(ColorValue::Token(ThemeToken::Warning)),
                            ..Default::default()
                        },
                    ),
                    (
                        "none".to_string(),
                        Style {
                            color: Some(ColorValue::Token(ThemeToken::Critical)),
                            ..Default::default()
                        },
                    ),
                ],
            },
        );
        crate::config::FormatConfig {
            collapsed: Some(template),
            ..Default::default()
        }
    }

    #[test]
    fn network_module_id_is_network() {
        let m = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            IconRulesConfig::default(),
            crate::config::FormatConfig::default(),
        );
        assert_eq!(m.id().display_name(), "network");
        assert_eq!(m.module_type(), "network");
    }

    #[test]
    fn network_maps_source_reading_to_visible_module_state() {
        let module = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            crate::config::IconRulesConfig::default(),
            crate::config::FormatConfig::default(),
        );

        let outcome = module.map_data_source_state(
            &crate::modules::data_source::ModuleDataSourceState::Network(
                crate::modules::data_source::NetworkReading {
                    connectivity: NetworkConnectivity::Limited,
                    label: Some("captive".into()),
                    ..Default::default()
                },
            ),
        );

        assert_eq!(
            outcome,
            crate::modules::data_source::ModuleInstanceOutcome::Visible(
                crate::modules::ModuleState::Network(NetworkState {
                    connectivity: NetworkConnectivity::Limited,
                    label: Some("captive".into()),
                    ..Default::default()
                })
            )
        );
    }

    #[test]
    fn network_state_default_connectivity_is_unknown() {
        assert_eq!(
            NetworkState::default().connectivity,
            NetworkConnectivity::Unknown
        );
    }

    #[test]
    fn network_state_default_label_is_none() {
        assert!(NetworkState::default().label.is_none());
    }

    #[test]
    fn network_state_stores_label() {
        let s = NetworkState {
            connectivity: NetworkConnectivity::Full,
            label: Some("Home WiFi".to_string()),
            ..Default::default()
        };
        assert_eq!(s.label.as_deref(), Some("Home WiFi"));
    }

    #[test]
    fn network_custom_state_icon_overrides_builtin_icon() {
        let mut states = HashMap::new();
        states.insert("full".to_string(), "ok".to_string());
        let m = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            IconRulesConfig {
                states,
                thresholds: vec![],
            },
            crate::config::FormatConfig::default(),
        );
        let state = crate::modules::ModuleState::Network(NetworkState {
            connectivity: NetworkConnectivity::Full,
            label: None,
            ..Default::default()
        });

        assert_eq!(m.icon(&state), "ok");
    }

    #[test]
    fn network_falls_back_to_builtin_icon_without_matching_rule() {
        let mut states = HashMap::new();
        states.insert("none".to_string(), "off".to_string());
        let m = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            IconRulesConfig {
                states,
                thresholds: vec![],
            },
            crate::config::FormatConfig::default(),
        );
        let state = crate::modules::ModuleState::Network(NetworkState {
            connectivity: NetworkConnectivity::Full,
            label: None,
            ..Default::default()
        });

        // networkd without iwd: an online link of unknown kind.
        assert_eq!(m.icon(&state), "canopa:network/network-wired-symbolic");
    }

    #[test]
    fn network_expanded_format_includes_label_and_state() {
        let m = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            IconRulesConfig::default(),
            format_config("expanded", "{icon} {label} ({state})"),
        );
        let state = NetworkState {
            connectivity: NetworkConnectivity::Full,
            label: Some("wifi".to_string()),
            ..Default::default()
        };

        let rendered = m
            .styled_segments_with_default(
                &state,
                crate::config::FormatMode::Expanded,
                &crate::config::Style::default(),
            )
            .unwrap();
        assert_eq!(
            rendered[0].0,
            "canopa:network/network-wired-symbolic wifi (full)"
        );
    }

    #[test]
    fn network_styled_segments_resolve_connectivity_state() {
        let m = NetworkModule::new(
            crate::modules::ModuleId::new("network"),
            IconRulesConfig::default(),
            styled_format_config(),
        );
        let limited = NetworkState {
            connectivity: NetworkConnectivity::Limited,
            label: None,
            ..Default::default()
        };
        let none = NetworkState {
            connectivity: NetworkConnectivity::None,
            label: None,
            ..Default::default()
        };

        assert_eq!(
            m.styled_segments_with_default(
                &limited,
                crate::config::FormatMode::Collapsed,
                &crate::config::Style::default()
            )
            .unwrap()[0]
                .1
                .color,
            Some(crate::theme::palette().warning)
        );
        assert_eq!(
            m.styled_segments_with_default(
                &none,
                crate::config::FormatMode::Collapsed,
                &crate::config::Style::default()
            )
            .unwrap()[0]
                .1
                .color,
            Some(crate::theme::palette().danger)
        );
    }
}

#[cfg(test)]
mod card_tests {
    use super::*;
    use canopa_services::network::WifiLink;

    fn wifi(enabled: bool, network: Option<&str>, connecting: bool) -> NetworkState {
        NetworkState {
            connectivity: NetworkConnectivity::Full,
            wifi: Some(WifiStatus {
                enabled,
                network: network.map(|ssid| WifiLink {
                    ssid: ssid.into(),
                    strength: 80,
                }),
                connecting,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn the_quick_settings_row_means_wifi_whenever_a_wifi_device_exists() {
        // NetworkManager and iwd report the same reading; Ethernet carrying
        // traffic does not turn the row into "Wired".
        let mut home = wifi(true, Some("Home"), false);
        home.wired = true;
        home.kind = Some(NetworkKind::Wired);
        home.vpn = vec!["Office".into()];
        let row = QuickRow::of(&home);
        assert_eq!(row.title, "Wi-Fi");
        assert_eq!(row.summary, "Home", "the row describes Wi-Fi alone");
        assert_eq!(
            (row.glyph, row.end),
            (Glyph::Signal(4), QuickEnd::Switch(true))
        );

        let summary = |state: &NetworkState| QuickRow::of(state).summary;
        let mut radio_off = wifi(false, None, false);
        assert_eq!(summary(&radio_off), "Off");
        radio_off.airplane = Airplane {
            enabled: true,
            radios: true,
            ..Default::default()
        };
        assert_eq!(summary(&radio_off), "Off", "the tile says airplane mode");
        assert_eq!(summary(&wifi(true, None, false)), "Not connected");
        assert_eq!(
            summary(&wifi(true, Some("Home"), true)),
            "Connecting to Home"
        );
        let mut refused = wifi(true, Some("Home"), false);
        refused.wifi_refusal = Some("Wi-Fi did not switch".into());
        assert_eq!(summary(&refused), "Wi-Fi did not switch");
        assert_eq!(
            QuickRow::of(&wifi(false, None, false)).glyph,
            Glyph::WifiOff
        );
    }

    #[test]
    fn a_machine_with_only_ethernet_shows_ethernet_without_a_switch() {
        let row = QuickRow::of(&NetworkState {
            connectivity: NetworkConnectivity::Full,
            wired: true,
            ..Default::default()
        });
        assert_eq!(row.title, "Ethernet");
        assert_eq!((row.glyph, row.end), (Glyph::Ethernet, QuickEnd::Connected));
    }

    #[test]
    fn the_bar_icon_shows_level_state_and_badges() {
        let icon = BarIcon::of(&wifi(true, Some("Home"), false));
        assert_eq!(
            icon.token(),
            "canopa:network/network-wireless-signal-excellent-symbolic"
        );
        assert_eq!(
            description(&wifi(true, Some("Home"), false)),
            "Wi-Fi, Home, strong signal"
        );

        let mut portal = wifi(true, Some("Cafe"), false);
        portal.connectivity = NetworkConnectivity::Portal;
        portal.vpn = vec!["Office".into()];
        let icon = BarIcon::of(&portal);
        assert!(icon.alert && icon.vpn);
        assert!(icon_source(&icon.token()).is_some());
        assert_eq!(
            description(&portal),
            "Wi-Fi, Cafe, strong signal, sign-in required, VPN Office"
        );

        assert!(BarIcon::of(&wifi(true, Some("Home"), true)).connecting);
        assert_eq!(BarIcon::of(&wifi(false, None, false)).glyph, Glyph::WifiOff);
        let mut airplane = wifi(false, None, false);
        airplane.airplane = Airplane {
            enabled: true,
            radios: true,
            ..Default::default()
        };
        assert_eq!(BarIcon::of(&airplane).glyph, Glyph::Airplane);
        let mut wired = wifi(true, None, false);
        wired.wired = true;
        assert_eq!(BarIcon::of(&wired).glyph, Glyph::Ethernet);
        // The icon follows the primary connection, Ethernet or Wi-Fi.
        let mut both = wifi(true, Some("Home"), false);
        both.wired = true;
        assert_eq!(BarIcon::of(&both).glyph, Glyph::Ethernet, "networkd: wired");
        both.kind = Some(NetworkKind::Wireless);
        assert_eq!(BarIcon::of(&both).glyph, Glyph::Signal(4));
        both.kind = Some(NetworkKind::Wired);
        assert_eq!(BarIcon::of(&both).glyph, Glyph::Ethernet);
        assert_eq!(
            QuickRow::of(&both).summary,
            "Home",
            "Quick settings keeps Wi-Fi"
        );
        // The label leads with the carrier its icon shows.
        assert_eq!(description(&both), "Ethernet, connected");
        both.kind = Some(NetworkKind::Wireless);
        assert_eq!(description(&both), "Wi-Fi, Home, strong signal");
        assert!(icon_source("canopa:network/unknown").is_none());
    }

    #[test]
    fn the_card_names_what_carries_the_connection() {
        let state = |kind| NetworkState {
            kind,
            ..Default::default()
        };
        assert_eq!(
            NetworkModule::card_title(&state(Some(NetworkKind::Wired))),
            "Wired"
        );
        assert_eq!(
            NetworkModule::card_title(&state(Some(NetworkKind::Wireless))),
            "Wi-Fi"
        );
        assert_eq!(
            NetworkModule::card_title(&state(Some(NetworkKind::Vpn))),
            "VPN"
        );
        assert_eq!(NetworkModule::card_title(&state(None)), "Network");
    }
}
