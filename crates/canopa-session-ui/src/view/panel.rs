//! Shared presentation for the four session authentication surfaces.
//!
//! Three arrangements share one visual language:
//! - the full-screen form (sign-in and unlock): a centred identity, a pill
//!   field with its submit button, status text and system controls at the
//!   bottom corners of the screen;
//! - the full-screen sheet (choosers, power and password-change steps): a card
//!   with the dialog heading;
//! - the dialog (authorization and passphrase windows): heading, request card,
//!   field and a footer whose actions are anchored to the bottom edge.
use super::iced::{Content as ButtonContent, Leading, Scene};
use super::raster::Emblem;
use super::style::{self, Kind, Look};
use super::{Control, ControlKind, SessionView, wrap};
use crate::layout::Rect;
use iced::font::Weight;

pub const DIALOG_WIDTH: u32 = 560;
pub const DIALOG_MARGIN: f32 = 16.;
/// Dialog windows fit their content between these logical heights.
pub const DIALOG_MIN_HEIGHT: u32 = 232;
pub const DIALOG_MAX_HEIGHT: u32 = 640;
/// Lines of a request shown in a dialog; its details have the rest.
const BODY_LINES: usize = 6;
/// Above the first fact and below the last, beside their own space.
const FACTS_PADDING: f32 = 4.;

#[derive(Debug)]
pub struct AuthenticationPanel {
    /// Reserve room in centered clock-and-form stacks without drawing extra card space.
    pub height_reserve: f32,
    pub heading: String,
    /// One short line below the heading.
    pub subtitle: String,
    /// What a full-screen form asks for when it is not the account's password
    /// (a PIN, a one-time code); it stays above the field while typing.
    pub question: Option<String>,
    pub emblem: Emblem,
    pub dialog: bool,
    pub choices: &'static [(usize, Emblem)],
    pub utilities: &'static [usize],
    pub disclosure: Option<usize>,
    pub list_actions: bool,
    pub checked_control: Option<usize>,
    pub choice_details: std::collections::BTreeMap<usize, String>,
    /// The program that asked, in a card of its own above the request.
    pub requester: Option<Requester>,
    /// The account that authenticates, shown in a dialog's request card.
    pub account: Option<String>,
    /// Show the chosen identity with its primary action in place of an echoed
    /// field; the consumer reveals the field again when typing starts.
    pub confirm_identity: bool,
    /// Labelled facts shown in place of the request card (request details).
    pub facts: Vec<(String, String)>,
}

/// Who asked for authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requester {
    pub title: String,
    /// The file it runs, when that is known.
    pub path: Option<String>,
    /// What is known about the file, or the name the program gives itself.
    pub note: String,
    /// Nothing vouches for this program.
    pub warning: bool,
}

/// A requester card's caption, title and padding; each further line adds
/// [`REQUESTER_LINE`]. A warning has no caption.
const REQUESTER: f32 = 65.;
const REQUESTER_LINE: f32 = 20.;

impl Requester {
    fn height(&self, path: Option<&str>, note: &[String]) -> f32 {
        let lines = usize::from(path.is_some()) + note.len();
        REQUESTER - if self.warning { 18. } else { 0. } + REQUESTER_LINE * lines as f32
    }
}

/// A path that fits one line: the middle gives way, never the program's name.
fn short_path(path: &str) -> String {
    const START: usize = 18;
    const LINE: usize = 58;
    let length = path.chars().count();
    if length <= LINE {
        return path.to_owned();
    }
    let start: String = path.chars().take(START).collect();
    let end: String = path.chars().skip(length - (LINE - START - 1)).collect();
    format!("{start}…{end}")
}

/// "Account: {name}", as the request card and identity choices show it.
pub fn account_label(name: &str) -> String {
    fl!("session-account", name = name)
}

/// How a line of copy is coloured.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Muted,
    /// Request text in a dialog body.
    Body,
    /// A status message: the danger colour after a failure.
    Notice,
    /// The Caps Lock warning.
    Caps,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Form,
    Sheet,
    Dialog,
}

/// Full-screen form width and the avatar's diameter.
const FORM_WIDTH: f32 = 420.;
const AVATAR: f32 = 96.;
const SMALL_AVATAR: f32 = 48.;
/// How much shorter a form is with its spacing closed up.
const FORM_SAVING: f32 = 145.;
const FIELD: f32 = 52.;
const SHEET_WIDTH: f32 = 420.;
const SHEET_PADDING: f32 = 24.;
const DIALOG_PADDING: f32 = 16.;
const BUTTON: f32 = 42.;
/// Space between a dialog's content and its footer actions, which sit on a band.
const FOOTER_GAP: f32 = 42.;
/// Below the footer actions, inside the window margin; with it, the band's
/// bottom padding matches its top.
const FOOTER_BOTTOM: f32 = 4.;
const CHIP: f32 = 40.;
/// One line of a dialog heading over several lines.
const HEADING_LINE: f32 = 24.;
/// A power action drawn as an icon above its label.
const TILE: f32 = 104.;
/// Room under a full-screen form's field for two status lines.
/// One status line fits without moving anything below; a second (an error
/// with the Caps Lock warning) moves only the account action.
const STATUS_RESERVE: f32 = 33.;
/// Space between the clock and a full-screen card.
const SHEET_OFFSET: f32 = 14.;
/// The most a list shows at once: four whole rows. Its scrollbar says that
/// there are more.
const LIST_HEIGHT: f32 = 4. * LIST_ROW;
/// A row and the space after it.
const LIST_ROW: f32 = 72.;

enum Content<'a> {
    /// Form: avatar, name and subtitle, centred.
    Identity,
    /// Form: at work before there is anything to ask.
    Waiting,
    /// Sheet and dialog: emblem tile, title and subtitle.
    Heading,
    Copy(Vec<String>, Tone),
    /// Who asks, the program's file, and its note broken into lines.
    Requester(&'a Requester, Option<&'a str>, Vec<String>),
    Request(Request<'a>),
    /// Captioned values in one card.
    Facts(Vec<(&'a str, Vec<FactLine>)>),
    /// A strength meter from -1 (rejected) to 1.
    Meter(f32),
    Divider,
    Field {
        label: Vec<String>,
        placeholder: String,
        submit: Option<&'a Control>,
    },
    /// Form: a full-width button in the field's place while no response is asked.
    Pill(&'a Control),
    /// Form: centred text actions below the field.
    Links(Vec<&'a Control>),
    Buttons(Vec<&'a Control>, Treatment),
    /// System controls in the column when the screen corners hold other widgets.
    System,
}

struct Request<'a> {
    subject: Option<&'a str>,
    lines: Vec<String>,
    account: Option<&'a str>,
    policy: bool,
}

struct FactLine {
    text: String,
    /// Part of the value itself; further paragraphs (a process ID) are secondary.
    primary: bool,
    /// Identifiers and paths are inspected letter by letter.
    code: bool,
}

/// The lines of a fact's value.
fn fact_lines(value: &str) -> Vec<FactLine> {
    let identifier = !value.contains(char::is_whitespace) && value.matches('.').count() >= 2;
    value
        .lines()
        .enumerate()
        .flat_map(|(index, paragraph)| {
            let code = identifier || paragraph.starts_with('/');
            // Long values scroll with the card rather than being cut.
            wrap(paragraph, 60, 64)
                .into_iter()
                .map(move |text| FactLine {
                    text,
                    primary: index == 0,
                    code,
                })
        })
        .collect()
}

/// A request card's account: its picture between equal margins.
const ACCOUNT_SECTION: f32 = 64.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Treatment {
    Choice,
    Action,
    Utility,
}

enum SystemItem<'a> {
    Desktop(&'a Control),
    /// A static label without a control when the layout cannot be switched.
    Keyboard(Option<&'a Control>),
    Power(&'a Control),
    /// A passive status, such as the battery level, beside the controls.
    /// The level (0 to 1) fills a battery glyph.
    Status(Emblem, String, Option<f32>),
}

pub(super) struct Plan<'a> {
    panel: &'a AuthenticationPanel,
    mode: Mode,
    width: f32,
    height: f32,
    height_reserve: f32,
    username: bool,
    avatar: bool,
    rows: Vec<(f32, Content<'a>)>,
    footer: Vec<&'a Control>,
    footer_disclosure: Option<&'a Control>,
    system: Vec<SystemItem<'a>>,
    /// Other accounts, offered under the field in place of the account link.
    shortcuts: Vec<&'a Control>,
    /// System controls are in the column instead of at the screen corners.
    system_inline: bool,
    /// A form drawn as a card (the start-up account list).
    card: bool,
    /// The instruction while the system checks a response.
    checking: String,
    checking_instruction: String,
    /// A dialog's heading over several lines, when it is what is asked.
    heading: Vec<String>,
    /// A dialog's keyboard layout control, at the end of its field's label.
    keyboard: Option<&'a Control>,
    /// Where the part between the heading and the rows that always stay in
    /// view (a dialog's field, a list's way out) ends: the first such row, and
    /// the height above it. Only that part scrolls.
    pinned: Option<(usize, f32)>,
    /// What a dialog gives up when its window cannot be taller.
    density: Density,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Density {
    Comfortable,
    /// Closer together.
    Compact,
    /// Also without the file of a program its package vouches for, which the
    /// details have.
    Brief,
    /// Also with the account in the field's label rather than on a card, when
    /// the consumer words it ("account-prompt").
    Terse,
}

impl Density {
    /// Space between the clock, when there is one, and a card.
    fn sheet_offset(self) -> f32 {
        if self > Self::Comfortable {
            0.
        } else {
            SHEET_OFFSET
        }
    }
}

impl AuthenticationPanel {
    /// The panel's own text in reading order, for screen readers.
    pub(crate) fn written(&self) -> Vec<String> {
        let requester = self.requester.iter().flat_map(|requester| {
            [
                Some(&requester.title),
                requester.path.as_ref(),
                Some(&requester.note),
            ]
        });
        [
            Some(&self.heading),
            Some(self.question.as_ref().unwrap_or(&self.subtitle)),
        ]
        .into_iter()
        .chain(requester)
        .flatten()
        .filter(|text| !text.trim().is_empty())
        .cloned()
        .chain(
            self.facts
                .iter()
                .map(|(caption, value)| format!("{caption}: {value}")),
        )
        .collect()
    }

    fn control_height(&self, treatment: Treatment) -> f32 {
        match treatment {
            Treatment::Utility => 36.,
            Treatment::Choice if self.list_actions => 64.,
            Treatment::Choice => 44.,
            Treatment::Action if self.dialog => BUTTON,
            Treatment::Action => 44.,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn plan<'a>(
        &'a self,
        view: &'a SessionView,
        keyboard: Option<&'a Control>,
        keyboard_inline: bool,
        username: bool,
        avatar: bool,
        pin_origin: bool,
        corners_free: bool,
        dialog_height: f32,
        tight: bool,
    ) -> Plan<'a> {
        let build = |density| {
            self.arrange(
                view,
                keyboard,
                keyboard_inline,
                username,
                avatar,
                pin_origin,
                corners_free,
                dialog_height,
                density,
            )
        };
        if !self.dialog && tight {
            return build(Density::Compact);
        }
        // Content that would scroll closes up first.
        let fits = |plan: &Plan| !self.dialog || plan.natural_dialog_height() <= dialog_height;
        [Density::Comfortable, Density::Compact, Density::Brief]
            .into_iter()
            .map(build)
            .find(fits)
            .unwrap_or_else(|| build(Density::Terse))
    }

    #[allow(clippy::too_many_arguments)]
    fn arrange<'a>(
        &'a self,
        view: &'a SessionView,
        keyboard: Option<&'a Control>,
        keyboard_inline: bool,
        username: bool,
        avatar: bool,
        pin_origin: bool,
        corners_free: bool,
        dialog_height: f32,
        density: Density,
    ) -> Plan<'a> {
        let mode = if self.dialog {
            Mode::Dialog
        } else if self.list_actions || view.hide_input {
            Mode::Sheet
        } else {
            Mode::Form
        };
        let mut plan = Plan {
            panel: self,
            mode,
            width: match mode {
                Mode::Form => FORM_WIDTH,
                Mode::Sheet => SHEET_WIDTH,
                Mode::Dialog => DIALOG_WIDTH as f32 - 2. * DIALOG_MARGIN,
            },
            height: match mode {
                Mode::Form => 0.,
                Mode::Sheet => density.sheet_offset() + SHEET_PADDING,
                Mode::Dialog => DIALOG_PADDING,
            },
            height_reserve: if self.dialog {
                dialog_height - 2. * DIALOG_MARGIN
            } else if pin_origin && self.height_reserve > 0. {
                if density > Density::Comfortable {
                    self.height_reserve - FORM_SAVING
                } else {
                    self.height_reserve
                }
            } else {
                0.
            },
            username,
            avatar,
            rows: Vec::new(),
            footer: Vec::new(),
            footer_disclosure: None,
            system: Vec::new(),
            shortcuts: Vec::new(),
            system_inline: false,
            card: false,
            checking: fl!("session-checking"),
            checking_instruction: fl!("session-checking-password"),
            heading: Vec::new(),
            keyboard: None,
            pinned: None,
            density,
        };
        let mut choices = Vec::new();
        let mut actions = Vec::new();
        let mut utilities = Vec::new();
        let mut links = Vec::new();
        let mut accounts = Vec::new();
        let mut disclosure = None;
        let mut cancel = None;
        for control in &view.controls {
            match &control.kind {
                ControlKind::DesktopChooser { .. } if !self.dialog => {
                    plan.system.push(SystemItem::Desktop(control));
                    continue;
                }
                ControlKind::Power if !self.dialog => {
                    plan.system.push(SystemItem::Power(control));
                    continue;
                }
                ControlKind::AccountShortcut { .. } => {
                    if mode == Mode::Form {
                        plan.shortcuts.push(control);
                    }
                    continue;
                }
                ControlKind::Cancel => {
                    cancel = Some(control);
                    continue;
                }
                ControlKind::AccountChooser { .. } if mode == Mode::Form => {
                    links.push(control);
                    continue;
                }
                ControlKind::Account { .. } if mode == Mode::Form => {
                    accounts.push(control);
                    continue;
                }
                ControlKind::Account { .. } if self.dialog => {
                    choices.push(control);
                    continue;
                }
                _ => {}
            }
            if self.disclosure == Some(control.id) {
                disclosure = Some(control);
            } else if self.choices.iter().any(|(id, _)| *id == control.id) {
                choices.push(control);
            } else if self.utilities.contains(&control.id) {
                utilities.push(control);
            } else {
                actions.push(control);
            }
        }
        if !self.dialog && !view.layout.is_empty() && (keyboard_inline || keyboard.is_some()) {
            // Keep the keyboard beside power, after the desktop chooser.
            let at = plan
                .system
                .iter()
                .position(|item| matches!(item, SystemItem::Power(_)))
                .unwrap_or(plan.system.len());
            plan.system.insert(at, SystemItem::Keyboard(keyboard));
        }
        plan.keyboard = keyboard.filter(|_| self.dialog);
        if let Some(cancel) = cancel {
            links = vec![cancel];
            plan.shortcuts.clear();
        }
        match mode {
            Mode::Form => plan.form(view, actions, choices, utilities, links, accounts),
            Mode::Sheet => plan.sheet(view, actions, choices, utilities),
            Mode::Dialog => plan.dialog(view, actions, choices, utilities, disclosure),
        }
        if !self.dialog && !plan.system.is_empty() && !corners_free {
            plan.system_inline = true;
            plan.push(Content::System, 20., CHIP);
        }
        plan.height += match mode {
            Mode::Form if plan.card => SHEET_PADDING,
            Mode::Form => 0.,
            Mode::Sheet => SHEET_PADDING,
            Mode::Dialog => DIALOG_PADDING,
        };
        plan
    }
}

/// Whether a question fits one line of a form.
fn short(question: &str) -> bool {
    !question.is_empty() && !question.contains('\n') && question.chars().count() <= 30
}

/// A short prompt becomes the field's placeholder; a longer one is shown above it.
fn field_text(view: &SessionView, width: f32) -> (Vec<String>, String) {
    let Some(prompt) = &view.prompt else {
        return (Vec::new(), String::new());
    };
    let text = prompt.shown();
    let asked = view
        .authentication_panel
        .as_ref()
        .is_some_and(|panel| panel.question.is_some());
    if short(&text) && !asked {
        (Vec::new(), text)
    } else {
        (
            if short(&text) {
                Vec::new()
            } else {
                let lines = text.lines().flat_map(|line| flow(view, line, 13., width));
                lines.take(6).collect()
            },
            if prompt.echo {
                fl!("session-placeholder-type-response")
            } else {
                fl!("session-placeholder-enter-response")
            },
        )
    }
}

impl<'a> Plan<'a> {
    fn push(&mut self, row: Content<'a>, gap: f32, height: f32) {
        self.height += gap;
        self.rows.push((self.height, row));
        self.height += height;
    }

    /// The space before a dialog's section.
    fn section(&self, gap: f32) -> f32 {
        if self.density > Density::Comfortable {
            gap - 6.
        } else {
            gap
        }
    }

    /// A fact's caption and padding, before its value lines.
    fn fact(&self) -> f32 {
        if self.density > Density::Comfortable {
            30.
        } else {
            38.
        }
    }

    /// A form's avatar, the space above it and the space below it.
    fn identity(&self) -> (f32, f32, f32) {
        if self.density > Density::Comfortable {
            (SMALL_AVATAR, 8., 8.)
        } else {
            (AVATAR, 30., 16.)
        }
    }

    /// The space before a form's field and before its links.
    fn form_gap(&self) -> f32 {
        if self.density > Density::Comfortable {
            16.
        } else {
            26.
        }
    }

    fn footer_gap(&self) -> f32 {
        if self.density > Density::Comfortable {
            FOOTER_GAP - 10.
        } else {
            FOOTER_GAP
        }
    }

    /// The rows that follow stay in view.
    fn pin_rest(&mut self) {
        self.pinned = Some((self.rows.len(), self.height));
    }

    fn buttons(&mut self, buttons: &[&'a Control], treatment: Treatment, gap: f32, height: f32) {
        for row in buttons.chunks(2) {
            self.push(Content::Buttons(row.to_vec(), treatment), gap, height);
        }
    }

    fn copy(&mut self, lines: Vec<String>, gap: f32, tone: Tone) {
        if !lines.is_empty() {
            let line = if self.mode == Mode::Form { 21. } else { 22. };
            let height = line * lines.len() as f32;
            self.push(Content::Copy(lines, tone), gap, height);
        }
    }

    /// The width of a line of text, inside the padding.
    fn text_width(&self) -> f32 {
        let padding = match self.mode {
            Mode::Form if !self.card => 0.,
            Mode::Dialog => DIALOG_PADDING,
            _ => SHEET_PADDING,
        };
        self.width - 2. * padding - 4.
    }

    fn status(&mut self, view: &SessionView, gap: f32) {
        if !view.message.is_empty() {
            // A failure is drawn heavier than it is measured, beside its icon.
            let width = self.text_width() * 0.96 - if view.failed { 24. } else { 0. };
            let size = if self.mode == Mode::Form { 15. } else { 14. };
            let lines = view.message.lines();
            let lines = lines.flat_map(|line| flow(view, line, size, width));
            self.copy(lines.take(6).collect(), gap, Tone::Notice);
        }
        if view.caps {
            let gap = if view.message.is_empty() { gap } else { 4. };
            self.copy(vec![fl!("session-caps-lock-on")], gap, Tone::Caps);
        }
    }

    fn form(
        &mut self,
        view: &'a SessionView,
        mut actions: Vec<&'a Control>,
        choices: Vec<&'a Control>,
        utilities: Vec<&'a Control>,
        mut links: Vec<&'a Control>,
        accounts: Vec<&'a Control>,
    ) {
        if !accounts.is_empty() {
            // The start-up list is the same card as the account switcher;
            // another account is one more row of it.
            self.card = true;
            self.width = SHEET_WIDTH;
            self.height = self.density.sheet_offset() + SHEET_PADDING;
            self.push(Content::Heading, 0., 46.);
            for (index, control) in accounts.into_iter().enumerate() {
                self.push(
                    Content::Buttons(vec![control], Treatment::Choice),
                    if index == 0 { 20. } else { 8. },
                    64.,
                );
            }
            self.pin_rest();
            for control in links {
                self.push(Content::Buttons(vec![control], Treatment::Choice), 8., 64.);
            }
            self.status(view, 14.);
            self.buttons(&utilities, Treatment::Utility, 8., 36.);
            return;
        }
        // Spaced apart from a clock and date stacked above it. The instruction
        // line is always reserved, so the field never moves when it changes.
        let (avatar, above, below) = self.identity();
        self.push(Content::Identity, above, avatar + below + 30. + 28.);
        let gap = self.form_gap();
        let primary = actions
            .iter()
            .position(|control| view.primary_control == Some(control.id))
            .map(|index| actions.remove(index));
        if view.prompt.is_none() && view.busy && !view.hide_input {
            // Waiting on the system: the field stays in place, quiet, with a
            // spinner; the unavailable submit action is not repeated below it.
            actions.retain(|control| control.enabled);
            let row = if view.searching() {
                // Nobody to ask yet, so no field either.
                Content::Waiting
            } else {
                Content::Field {
                    label: Vec::new(),
                    placeholder: view.field_placeholder(),
                    submit: None,
                }
            };
            self.push(row, gap, FIELD);
        } else if view.prompt.is_some() && !self.panel.confirm_identity {
            let (label, placeholder) = field_text(view, self.text_width() * 0.96);
            let label_height = if label.is_empty() {
                0.
            } else {
                21. * label.len() as f32 + 10.
            };
            self.push(
                Content::Field {
                    label,
                    placeholder,
                    submit: primary,
                },
                gap,
                label_height + FIELD,
            );
        } else if let Some(control) =
            primary.or_else(|| (!actions.is_empty()).then(|| actions.remove(0)))
        {
            self.push(Content::Pill(control), gap, FIELD);
        }
        // Messages appear in a reserved slot, so nothing above or below moves.
        let field_end = self.height;
        self.status(view, 12.);
        self.height = self.height.max(field_end + STATUS_RESERVE);
        if !self.shortcuts.is_empty() {
            links = std::mem::take(&mut self.shortcuts);
        }
        if !links.is_empty() {
            // Other accounts stand apart from the field's messages.
            self.push(Content::Links(links), gap, 36.);
        }

        for row in actions.chunks(2) {
            self.push(Content::Buttons(row.to_vec(), Treatment::Action), 12., 44.);
        }
        self.buttons(&choices, Treatment::Choice, 12., 44.);
        self.buttons(&utilities, Treatment::Utility, 8., 36.);
    }

    fn sheet(
        &mut self,
        view: &'a SessionView,
        actions: Vec<&'a Control>,
        choices: Vec<&'a Control>,
        utilities: Vec<&'a Control>,
    ) {
        let panel = self.panel;

        self.push(Content::Heading, 0., 46.);
        if !panel.list_actions
            && let Some(prompt) = &view.prompt
            && !prompt.text.is_empty()
        {
            let width = self.text_width();
            let lines = prompt.text.lines();
            let lines = lines.flat_map(|line| flow(view, line, 14., width));
            self.copy(lines.take(6).collect(), 18., Tone::Muted);
        }
        self.status(view, 16.);
        let tiles = actions
            .iter()
            .all(|control| matches!(control.kind, ControlKind::Tile(_)));
        // Typing a name stays in view under a long list.
        let (other, actions): (Vec<_>, Vec<_>) = actions
            .into_iter()
            .partition(|control| matches!(control.kind, ControlKind::AccountChooser { .. }));
        for (index, row) in actions
            .chunks(match (panel.list_actions, tiles) {
                (true, _) => 1,
                (false, true) => 3,
                (false, false) => 2,
            })
            .enumerate()
        {
            let mut row = row.to_vec();
            if row.len() == 2 && view.primary_control == Some(row[0].id) {
                row.swap(0, 1);
            }
            let treatment = if panel.list_actions {
                Treatment::Choice
            } else {
                Treatment::Action
            };
            let height = self.row_height(&row, treatment);
            self.push(
                Content::Buttons(row, treatment),
                if index == 0 { 20. } else { 8. },
                height,
            );
        }
        if panel.list_actions {
            self.pin_rest();
        }
        for control in other {
            self.push(Content::Buttons(vec![control], Treatment::Choice), 8., 64.);
        }
        if !choices.is_empty() {
            self.push(Content::Divider, 18., 1.);
            self.buttons(&choices, Treatment::Choice, 12., 44.);
        }
        if !utilities.is_empty() {
            self.push(Content::Divider, 16., 1.);
        }
        self.buttons(
            &utilities,
            Treatment::Utility,
            if panel.list_actions { 12. } else { 10. },
            36.,
        );
    }

    fn dialog(
        &mut self,
        view: &'a SessionView,
        actions: Vec<&'a Control>,
        choices: Vec<&'a Control>,
        utilities: Vec<&'a Control>,
        disclosure: Option<&'a Control>,
    ) {
        let panel = self.panel;
        // The heading is read whole, over as many lines as it needs. Measured
        // in the body weight, with room for the heavier one.
        let (heading, subtitle) = self.titles(view);
        let width = (self.width - 2. * DIALOG_PADDING - 58.) * 0.94;
        let heading = flow(view, heading, 18., width);
        let under = if subtitle.is_empty() { 0. } else { 22. };
        let height = (HEADING_LINE * heading.len() as f32 + under).max(46.);
        self.heading = heading;
        self.push(Content::Heading, 0., height);
        let lines: Vec<_> = ["message-0", "message-1"]
            .iter()
            .filter_map(|key| view.custom.get(*key).filter(|s| !s.is_empty()))
            .flat_map(|text| wrap(text, 54, 8))
            .flat_map(|line| {
                let groups: Vec<_> = line.split_ascii_whitespace().collect();
                if hex_groups(&groups) && groups.len() > 6 {
                    let half = groups.len().div_ceil(2);
                    vec![groups[..half].join(" "), groups[half..].join(" ")]
                } else {
                    vec![line]
                }
            })
            .collect();
        if !panel.facts.is_empty() {
            let facts: Vec<_> = panel
                .facts
                .iter()
                .map(|(caption, value)| (caption.as_str(), fact_lines(value)))
                .collect();
            let height = facts
                .iter()
                .map(|(_, lines)| self.fact() + 20. * lines.len() as f32)
                .sum::<f32>()
                + 2. * FACTS_PADDING;
            self.push(Content::Facts(facts), self.section(22.), height);
            self.footer_disclosure = disclosure;
            let (primary, mut secondary): (Vec<_>, Vec<_>) = actions
                .into_iter()
                .partition(|control| view.primary_control == Some(control.id));
            secondary.extend(primary);
            self.footer = secondary;
            return;
        }
        let subject = view.custom.get("subject").map(String::as_str);
        // Text about no subject comes first, across the content width; the
        // cards that follow say who asks and as whom.
        let lines = if subject.is_some() {
            lines
        } else {
            let width = self.text_width();
            let mut text: Vec<_> = ["message-0", "message-1"]
                .iter()
                .filter_map(|key| view.custom.get(*key))
                .flat_map(|text| text.lines())
                .flat_map(|line| flow(view, line, 14., width))
                .collect();
            if text.len() > BODY_LINES {
                text.truncate(BODY_LINES);
                text[BODY_LINES - 1].push('…');
            }
            self.copy(text, 18., Tone::Body);
            Vec::new()
        };
        if let Some(requester) = &panel.requester {
            let indent = if requester.warning { 40. } else { 0. };
            let width = self.width - 2. * DIALOG_PADDING - 36. - indent;
            let mut note = flow(view, &requester.note, 13., width);
            note.truncate(2);
            let brief = self.density >= Density::Brief && !requester.warning;
            let path = requester.path.as_deref().filter(|_| !brief);
            let height = requester.height(path, &note);
            self.push(
                Content::Requester(requester, path, note),
                self.section(22.),
                height,
            );
        }
        let account_prompt = (view.custom.get("account-prompt"))
            .filter(|_| self.density == Density::Terse && panel.account.is_some());
        let account = panel
            .account
            .as_deref()
            .filter(|_| account_prompt.is_none());
        let policy = matches!(panel.emblem, Emblem::Shield);
        if subject.is_some() || account.is_some() {
            let request = Request {
                subject,
                lines,
                account,
                policy,
            };
            let height = request.height();
            let gap = if panel.requester.is_some() {
                10.
            } else {
                self.section(22.)
            };
            self.push(Content::Request(request), gap, height);
        }
        self.buttons(&utilities, Treatment::Utility, 10., 36.);
        let height = self.row_height(&choices, Treatment::Choice);
        // Right under the heading, they stand off it as a card does.
        let gap = if self.rows.len() == 1 { 22. } else { 12. };
        self.buttons(&choices, Treatment::Choice, gap, height);
        if view.prompt.is_some() && !view.hide_input {
            self.pin_rest();
            // Dialog fields keep their label visible while typing.
            let beside = self.keyboard.map_or(0., |_| {
                12. + chip_width(view, &chip_label(view, &view.layout, true), true, 1.)
            });
            let width = self.text_width() * 0.96 - beside;
            let (mut label, mut placeholder) = field_text(view, width);
            if label.is_empty() {
                label.push(std::mem::take(&mut placeholder));
            }
            if let Some(prompt) = account_prompt {
                label = vec![view.ellipsize(prompt, 13., width)];
            }
            let label_height = if label.is_empty() {
                0.
            } else {
                21. * label.len() as f32 + 8.
            };
            self.push(
                Content::Field {
                    label,
                    placeholder,
                    submit: None,
                },
                self.section(22.),
                label_height + BUTTON,
            );
        }
        if let Some(level) = view
            .custom
            .get("strength")
            .and_then(|value| value.parse::<f32>().ok())
        {
            self.push(Content::Meter(level), 12., 6.);
        }
        let field_end = self.height;
        self.status(view, 6.);
        if view.prompt.is_some() && !view.hide_input {
            // A consumer's helper fills the reserved lines until something is
            // reported. One is always reserved, so a failure never moves the
            // actions.
            let hint = view.custom.get("field-hint").map_or_else(Vec::new, |hint| {
                flow(view, hint, 14., self.text_width() * 0.96)
            });
            // Rules stay under the strength of what is typed to follow them.
            let rated = view.custom.contains_key("strength");
            let lines = if rated {
                1 + hint.len()
            } else {
                hint.len().max(1)
            };
            let reserved = field_end + 6. + 22. * lines as f32;
            if rated && !view.failed {
                self.copy(hint, 0., Tone::Muted);
            } else if self.height == field_end && !view.busy {
                self.copy(hint, 6., Tone::Muted);
            }
            self.height = self.height.max(reserved);
        }
        let (primary, mut secondary): (Vec<_>, Vec<_>) = actions
            .into_iter()
            .partition(|control| view.primary_control == Some(control.id));
        secondary.extend(primary);
        self.footer = secondary;
        self.footer_disclosure = disclosure;
    }

    /// The identity title and subtitle shown by the form and the sheet heading.
    fn titles<'s>(&'s self, view: &'s SessionView) -> (&'s str, &'s str) {
        let panel = self.panel;
        // While a submitted response is checked, the instruction says so.
        if self.mode == Mode::Form && view.busy && view.prompt.is_none() && view.message.is_empty()
        {
            let instruction = if view.motion().leaving() {
                ""
            } else if panel.question.is_some() {
                &self.checking
            } else {
                &self.checking_instruction
            };
            let title = if self.username {
                view.username.as_str()
            } else {
                view.custom
                    .get("request-title")
                    .map_or(panel.heading.as_str(), String::as_str)
            };
            return (title, instruction);
        }
        let subtitle = match &panel.question {
            // A longer question is shown whole above the field.
            Some(question) if short(question) => question,
            Some(_) => "",
            None => &panel.subtitle,
        };
        // A card asks its own question, whoever is named beside it.
        if self.username && self.mode != Mode::Sheet {
            (view.username.as_str(), subtitle)
        } else {
            (
                view.custom
                    .get("request-title")
                    .map_or(panel.heading.as_str(), String::as_str),
                if subtitle.is_empty() {
                    view.custom.get("heading").map_or("", String::as_str)
                } else {
                    subtitle
                },
            )
        }
    }

    /// Whether the step is drawn on a card.
    pub(super) fn has_card(&self) -> bool {
        self.mode == Mode::Sheet || self.card
    }

    /// Whether this is a full-screen sign-in form, which a lock screen can rest.
    pub(super) fn rests(&self) -> bool {
        self.mode == Mode::Form && !self.card
    }

    /// Show a passive status among the system controls when they sit at the
    /// screen corners. Returns false when the status stays a widget.
    pub(super) fn add_status(&mut self, icon: Emblem, text: String, level: Option<f32>) -> bool {
        if self.system_inline || self.mode == Mode::Dialog || self.system.is_empty() {
            return false;
        }
        let at = self
            .system
            .iter()
            .position(|item| matches!(item, SystemItem::Keyboard(_) | SystemItem::Power(_)))
            .unwrap_or(self.system.len());
        self.system
            .insert(at, SystemItem::Status(icon, text, level));
        true
    }

    /// How much of the bottom a card would share with the corner controls, and
    /// leaves to them, in logical pixels. The same for every step.
    pub(super) fn corner_reserve(&self, view: &SessionView, width: f32, margin: f32) -> f32 {
        let beside = self.corner_width(view) + margin + 12.;
        if self.mode != Mode::Dialog && beside > (width - SHEET_WIDTH) / 2. && !self.system_inline {
            super::CORNERS
        } else {
            0.
        }
    }

    /// How much of the bottom row the controls in its trailing corner take, in
    /// logical pixels.
    pub(super) fn corner_width(&self, view: &SessionView) -> f32 {
        if self.system_inline {
            return 0.;
        }
        self.system
            .iter()
            .map(|item| match item {
                SystemItem::Desktop(_) => 0.,
                SystemItem::Power(_) => CHIP + 10.,
                SystemItem::Keyboard(c) => chip_width(view, &view.layout, c.is_some(), 1.) + 10.,
                SystemItem::Status(_, label, _) => chip_width(view, label, false, 1.) + 10.,
            })
            .sum()
    }

    pub(super) fn size(&self, viewport: f32) -> (f32, f32) {
        let mut height = self.content_height();
        if let (true, Some((_, end)), Some((start, _))) =
            (self.has_card(), self.pinned, self.rows.get(1))
        {
            // Whole rows, as many as there is room for.
            let list = end - start;
            let room = ((viewport - (height - list) + 8.) / LIST_ROW)
                .floor()
                .max(1.)
                * LIST_ROW;
            height -= (list - room.min(LIST_HEIGHT)).max(0.);
        }
        (
            self.width,
            if self.mode == Mode::Dialog {
                height.min(viewport)
            } else {
                height
            },
        )
    }

    /// The height every step of the form is placed for, whatever its own.
    pub(super) fn reserve(&self, height: f32) -> f32 {
        if self.height_reserve > 0. {
            height.min(self.height_reserve)
        } else {
            height
        }
    }

    fn content_height(&self) -> f32 {
        let height = self.height.max(self.height_reserve);
        if self.mode == Mode::Dialog
            && (!self.footer.is_empty() || self.footer_disclosure.is_some())
        {
            let footer_top = (height - FOOTER_BOTTOM - BUTTON)
                .max(self.height + self.footer_gap() - DIALOG_PADDING);
            height.max(footer_top + BUTTON + FOOTER_BOTTOM)
        } else {
            height
        }
    }

    /// The dialog window height that shows this content without spare space.
    pub(super) fn natural_dialog_height(&self) -> f32 {
        let footer = if self.footer.is_empty() && self.footer_disclosure.is_none() {
            0.
        } else {
            self.footer_gap() + BUTTON + FOOTER_BOTTOM - DIALOG_PADDING
        };
        self.height + footer + 2. * DIALOG_MARGIN
    }

    pub(super) fn populate(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        bounds: Rect,
        scale: f32,
        screen: iced::Size,
    ) {
        self.populate_content(view, settings, scene, bounds, scale, screen, true);
        // Scrolling content never owns viewport corner controls.
    }
    #[allow(clippy::too_many_arguments)]
    fn populate_content(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        bounds: Rect,
        scale: f32,
        screen: iced::Size,
        corners: bool,
    ) {
        // A full-screen card is drawn as tall as it is, whatever is reserved.
        let content_height = if self.mode == Mode::Dialog {
            self.content_height()
        } else {
            self.height
        } * scale;
        let overflows = !self.rests() && content_height > bounds.height + 1.;
        // How much the scrolled part gives up.
        let excess = if overflows {
            (content_height - bounds.height) / scale
        } else {
            0.
        };
        let look = Look::new(settings);
        let rtl = canopa_i18n::direction().is_rtl();
        let padding = match self.mode {
            Mode::Form if self.card => SHEET_PADDING,
            Mode::Form => 0.,
            Mode::Sheet => SHEET_PADDING,
            Mode::Dialog => DIALOG_PADDING,
        };
        // The bottom of a card on its way to a taller one: nothing is drawn
        // below it.
        let mut edge = f32::INFINITY;
        if self.has_card() {
            let card = Rect {
                y: bounds.y + self.density.sheet_offset() * scale,
                height: (self.height - self.density.sheet_offset() - excess) * scale,
                ..bounds
            };
            // One card that changes size, rather than one fading over another.
            let (card, carried) = if corners {
                view.carry_card(card, screen, scale)
            } else {
                (card, None)
            };
            let step = (scene.alpha, scene.offset);
            if carried.is_some() {
                (scene.alpha, scene.offset) = scene.base;
            }
            scene.raised_surface(
                card,
                (look.radius.panel * scale).min(self.height * scale / 2.),
                look.glass_card(),
                look.glass_edge(),
                look.shadow(40. * scale),
            );
            (scene.alpha, scene.offset) = step;
            if let Some(presence) = carried {
                scene.alpha = scene.base.0 * presence;
                edge = card.y + card.height;
            }
        }
        // Content too tall for its window keeps its heading, field and actions
        // in place; what is between them scrolls.
        let footer_top = if overflows {
            bounds.height / scale - FOOTER_BOTTOM - BUTTON
        } else {
            (self.height_reserve.max(self.height) - FOOTER_BOTTOM - BUTTON)
                .max(self.height + self.footer_gap() - DIALOG_PADDING)
        };
        let has_footer = self.mode == Mode::Dialog
            && (!self.footer.is_empty() || self.footer_disclosure.is_some());
        if has_footer && corners {
            // The actions sit on a full-width band along the window's bottom edge.
            let top = bounds.y + (footer_top - 20.) * scale;
            let band = Rect {
                x: 0.,
                y: top,
                width: screen.width,
                height: (screen.height - top).max(1.),
            };
            scene.surface(
                band,
                0.,
                look.footer(),
                iced::Color::TRANSPARENT,
                0.,
                iced::Shadow::default(),
            );
            scene.surface(
                Rect {
                    height: scale.max(1.),
                    ..band
                },
                0.,
                look.hairline(),
                iced::Color::TRANSPARENT,
                0.,
                iced::Shadow::default(),
            );
        }
        let left = bounds.x + padding * scale;
        let width = bounds.width - 2. * padding * scale;
        let (title, subtitle) = self.titles(view);
        let spare = if self.mode == Mode::Dialog {
            ((footer_top - (self.height - DIALOG_PADDING) - self.footer_gap()) / 3.).clamp(0., 14.)
        } else {
            0.
        };
        // A resting lock screen sinks its form away; its corners stay.
        let rest = if corners && self.rests() {
            scene.rest
        } else {
            0.
        };
        let awake = (scene.alpha, scene.offset);
        if rest > 0. {
            scene.alpha *= super::form_presence(rest);
            scene.offset.1 += rest * 26. * scale;
        }
        let scrolled = match self.rows.get(1) {
            Some((offset, _)) if overflows => {
                let rest = (self.rows.len(), self.height - padding);
                // With room above the first row for its focus ring.
                Some((*offset - 6., self.pinned.unwrap_or(rest)))
            }
            _ => None,
        };
        let mut scrolled_rows = 0..0;
        if let Some((start, (end, height))) = scrolled {
            scrolled_rows = 1..end;
            let bottom = if self.pinned.is_some() {
                height - excess
            } else if has_footer {
                // A card that goes on goes on under the band.
                footer_top - 20.
            } else {
                bounds.height / scale
            };
            let mut body = scene.empty();
            let size = iced::Size::new(bounds.width, (height - start) * scale);
            for (offset, content) in &self.rows[scrolled_rows.clone()] {
                let top = (offset - start) * scale;
                let row = Rect {
                    x: padding * scale,
                    y: top,
                    width,
                    height: 44. * scale,
                };
                self.populate_row_content(
                    view, settings, &mut body, content, row, top, row.x, width, scale, &look, rtl,
                    title, subtitle,
                );
            }
            scene.scroll(
                body,
                size,
                Rect {
                    y: bounds.y + start * scale,
                    height: ((bottom - start) * scale)
                        .min(edge - bounds.y - start * scale)
                        .max(1.),
                    // The scrollbar stays off a card's edge.
                    width: bounds.width - if self.has_card() { 5. * scale } else { 0. },
                    ..bounds
                },
            );
            if self.pinned.is_some() {
                // The edge that content goes under.
                scene.surface(
                    Rect {
                        x: left,
                        y: bounds.y + bottom * scale,
                        width,
                        height: scale.max(1.),
                    },
                    0.,
                    if self.has_card() {
                        look.glass_edge()
                    } else {
                        look.hairline()
                    },
                    iced::Color::TRANSPARENT,
                    0.,
                    iced::Shadow::default(),
                );
            }
        }
        for (index, (offset, content)) in self.rows.iter().enumerate() {
            if scrolled_rows.contains(&index) {
                continue;
            }
            let shift = if index > 0 { spare - excess } else { 0. };
            let top = bounds.y + (offset + shift) * scale;
            let shaken = matches!(
                content,
                Content::Field { .. } | Content::Copy(_, Tone::Notice | Tone::Caps)
            ) && view.failed;
            let resting = scene.offset;
            let awake = scene.alpha;
            if edge.is_finite() {
                let end = self.rows.get(index + 1).map(|(end, _)| *end);
                let height = (end.unwrap_or(self.height - padding) - offset) * scale;
                scene.alpha *= ((edge - top) / height * 3. - 2.).clamp(0., 1.);
            }
            if shaken {
                scene.offset.0 += scene.shake;
            }
            let row = Rect {
                x: left,
                y: top,
                width,
                height: 44. * scale,
            };
            self.populate_row_content(
                view, settings, scene, content, row, top, left, width, scale, &look, rtl, title,
                subtitle,
            );
            scene.offset = resting;
            scene.alpha = awake;
        }
        (scene.alpha, scene.offset) = awake;
        if has_footer {
            self.populate_footer(
                view,
                settings,
                scene,
                Rect {
                    x: left,
                    y: bounds.y + footer_top * scale,
                    width,
                    height: BUTTON * scale,
                },
                scale,
            );
        }
        if corners {
            self.populate_corners(view, settings, scene, scale, screen);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_row_content(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        content: &Content<'_>,
        row: Rect,
        top: f32,
        left: f32,
        width: f32,
        scale: f32,
        look: &Look,
        rtl: bool,
        title: &str,
        subtitle: &str,
    ) {
        let palette = look.palette;
        {
            match content {
                Content::Identity => {
                    let (side, _, below) = self.identity();
                    let asks = self.panel.question.is_some() && view.prompt.is_some();
                    let avatar = Rect {
                        x: left + (width - side * scale) / 2.,
                        y: top,
                        width: side * scale,
                        height: side * scale,
                    };
                    if (self.avatar || self.mode == Mode::Form)
                        && (view.user_avatar.is_some()
                            || view.avatar.is_some()
                            || view.avatar_initials.is_some())
                    {
                        scene.avatar(view, avatar, settings);
                    } else {
                        scene.anonymous(avatar, settings);
                    }
                    scene.label(
                        title,
                        Rect {
                            y: top + (side + below) * scale,
                            height: 32. * scale,
                            ..row
                        },
                        25. * scale,
                        palette.text,
                        true,
                        Weight::Semibold,
                    );
                    scene.label(
                        subtitle,
                        Rect {
                            y: top + (side + below + 34.) * scale,
                            height: 24. * scale,
                            ..row
                        },
                        16. * scale,
                        // A question to answer stands out from an instruction.
                        if asks { palette.text } else { palette.muted },
                        true,
                        if asks { Weight::Medium } else { Weight::Normal },
                    );
                }
                Content::Waiting => {
                    let side = 24. * scale;
                    let rect = Rect {
                        x: left + (width - side) / 2.,
                        y: top + (FIELD * scale - side) / 2.,
                        width: side,
                        height: side,
                    };
                    scene.progress(rect, scene.spinner.unwrap_or(0.), palette.accent);
                }
                Content::Heading => {
                    let sheet = self.mode == Mode::Sheet || self.card;
                    // The start-up account list is titled as a choice, not as an account.
                    let choose = fl!("session-choose-account");
                    let (title, subtitle, emblem) = if self.card {
                        (choose.as_str(), "", Emblem::Accounts)
                    } else {
                        (title, subtitle, self.panel.emblem)
                    };
                    let tile_side = 44. * scale;
                    let tile = Rect {
                        x: if rtl { left + width - tile_side } else { left },
                        y: top,
                        width: tile_side,
                        height: tile_side,
                    };
                    // A warning heading (a destructive confirmation) uses the danger tone.
                    let tone = if emblem == Emblem::Alert
                        || view
                            .controls
                            .iter()
                            .any(|c| c.kind == ControlKind::Destructive)
                    {
                        palette.danger
                    } else {
                        palette.accent
                    };
                    scene.surface(
                        tile,
                        look.button_radius(tile_side, scale),
                        style::rgba(tone, look.tint(1.).a),
                        iced::Color::TRANSPARENT,
                        0.,
                        iced::Shadow::default(),
                    );
                    let inner = 24. * scale;
                    scene.icon(
                        emblem,
                        Rect {
                            x: tile.x + (tile_side - inner) / 2.,
                            y: tile.y + (tile_side - inner) / 2.,
                            width: inner,
                            height: inner,
                        },
                        tone,
                    );
                    let text_x = left + if rtl { 0. } else { 58. * scale };
                    let text_width = width - 58. * scale;
                    let wrapped = self.heading.len() > 1;
                    let single = subtitle.is_empty();
                    if wrapped {
                        scene.lines(
                            &self.heading,
                            Rect {
                                x: text_x,
                                y: top - scale,
                                width: text_width,
                                height: HEADING_LINE * self.heading.len() as f32 * scale,
                            },
                            18. * scale,
                            HEADING_LINE * scale,
                            palette.text,
                            false,
                            Weight::Semibold,
                        );
                    } else {
                        scene.label(
                            title,
                            Rect {
                                x: text_x,
                                y: if single { top + 9. * scale } else { top },
                                width: text_width,
                                height: 26. * scale,
                            },
                            if sheet { 19. } else { 18. } * scale,
                            palette.text,
                            false,
                            Weight::Semibold,
                        );
                    }
                    let under = if wrapped {
                        HEADING_LINE * self.heading.len() as f32 + 1.
                    } else {
                        25.
                    };
                    scene.label(
                        subtitle,
                        Rect {
                            x: text_x,
                            y: top + under * scale,
                            width: text_width,
                            height: 20. * scale,
                        },
                        13.5 * scale,
                        // A warning heading's consequence carries its tone.
                        if emblem == Emblem::Alert {
                            palette.danger
                        } else {
                            palette.muted
                        },
                        false,
                        if emblem == Emblem::Alert {
                            Weight::Medium
                        } else {
                            Weight::Normal
                        },
                    );
                }
                Content::Copy(lines, tone) => {
                    let strength = view
                        .custom
                        .get("strength")
                        .and_then(|value| value.parse::<f32>().ok())
                        .filter(|_| *tone == Tone::Notice && !view.failed);
                    let color = match tone {
                        Tone::Notice if view.failed => look.danger(),
                        Tone::Notice if strength.is_some() => {
                            strength_color(strength.unwrap_or(0.), look)
                        }
                        Tone::Caps => look.warning(),
                        Tone::Body => palette.text,
                        _ => palette.muted,
                    };
                    let size = if self.mode == Mode::Form { 15. } else { 14. } * scale;
                    let line = if self.mode == Mode::Form { 21. } else { 22. } * scale;
                    let icon = match tone {
                        Tone::Notice if view.failed => Some(Emblem::Alert),
                        Tone::Caps => Some(Emblem::CapsLock),
                        _ => None,
                    };
                    if let (Some(icon), [only]) = (icon, lines.as_slice()) {
                        let side = 17. * scale;
                        let gap = 7. * scale;
                        let text_width =
                            (view.text_width(only, size) + 4. * scale).min(width - side - gap);
                        let total = side + gap + text_width;
                        let start = if self.mode == Mode::Form {
                            left + (width - total) / 2.
                        } else if rtl {
                            left + width - total
                        } else {
                            left
                        };
                        let (icon_x, text_x) = if rtl {
                            (start + text_width + gap, start)
                        } else {
                            (start, start + side + gap)
                        };
                        scene.icon(
                            icon,
                            Rect {
                                x: icon_x,
                                y: top + (line - side) / 2.,
                                width: side,
                                height: side,
                            },
                            color,
                        );
                        scene.label(
                            only.clone(),
                            Rect {
                                x: text_x,
                                y: top,
                                width: text_width,
                                height: line,
                            },
                            size,
                            color,
                            false,
                            Weight::Medium,
                        );
                        return;
                    }
                    // Body text starts at the content margin, like the cards and fields.
                    let indent = 0.;
                    scene.lines(
                        lines,
                        Rect {
                            x: row.x + if rtl { 0. } else { indent },
                            width: row.width - indent,
                            height: line * lines.len() as f32,
                            ..row
                        },
                        size,
                        line,
                        color,
                        self.mode == Mode::Form,
                        Weight::Normal,
                    );
                }
                Content::Requester(requester, path, note) => {
                    Self::populate_requester(settings, scene, requester, *path, note, row, scale);
                }
                Content::Request(request) => {
                    self.populate_request(view, settings, scene, request, row, scale);
                }
                Content::Facts(facts) => {
                    let height = facts
                        .iter()
                        .map(|(_, lines)| self.fact() + 20. * lines.len() as f32)
                        .sum::<f32>()
                        + 2. * FACTS_PADDING;
                    scene.surface(
                        Rect {
                            height: height * scale,
                            ..row
                        },
                        look.radius.card * scale,
                        style::rgba(palette.raised, if look.dark { 0.75 } else { 0.7 }),
                        look.hairline(),
                        scale,
                        iced::Shadow::default(),
                    );
                    let mut y = top + FACTS_PADDING * scale;
                    for (index, (caption, lines)) in facts.iter().enumerate() {
                        let area = Rect {
                            x: left + 16. * scale,
                            width: width - 32. * scale,
                            y,
                            height: 18. * scale,
                        };
                        if index > 0 {
                            scene.surface(
                                Rect {
                                    height: scale.max(1.),
                                    ..area
                                },
                                0.,
                                look.hairline(),
                                iced::Color::TRANSPARENT,
                                0.,
                                iced::Shadow::default(),
                            );
                        }
                        scene.label(
                            *caption,
                            Rect {
                                y: y + (self.fact() / 2. - 9.) * scale,
                                ..area
                            },
                            13. * scale,
                            palette.muted,
                            false,
                            Weight::Medium,
                        );
                        for (index, line) in lines.iter().enumerate() {
                            let area = Rect {
                                y: y + (self.fact() / 2. + 10. + 20. * index as f32) * scale,
                                height: 20. * scale,
                                ..area
                            };
                            if line.code {
                                scene.code(&line.text, area, 13. * scale, palette.text);
                                continue;
                            }
                            let (size, color, weight) = if line.primary {
                                (14.5, palette.text, Weight::Medium)
                            } else {
                                (13., palette.muted, Weight::Normal)
                            };
                            scene.label(
                                line.text.clone(),
                                area,
                                size * scale,
                                color,
                                false,
                                weight,
                            );
                        }
                        y += (self.fact() + 20. * lines.len() as f32) * scale;
                    }
                }
                Content::Meter(level) => {
                    let segments = 4;
                    let gap = 6. * scale;
                    let each = (width - gap * (segments - 1) as f32) / segments as f32;
                    // The same bands as the agent's rating labels.
                    let filled = match *level {
                        level if level < 0. => 1,
                        level if level <= 0. => 0,
                        level if level < 0.30 => 1,
                        level if level < 0.60 => 2,
                        level if level < 0.85 => 3,
                        _ => 4,
                    };
                    let color = strength_color(*level, look);
                    for index in 0..segments {
                        let column = if rtl { segments - 1 - index } else { index };
                        scene.surface(
                            Rect {
                                x: left + (each + gap) * column as f32,
                                y: top,
                                width: each,
                                height: 6. * scale,
                            },
                            3. * scale,
                            if index < filled {
                                style::rgba(color, 1.)
                            } else {
                                style::rgba(look.palette.text, 0.2)
                            },
                            iced::Color::TRANSPARENT,
                            0.,
                            iced::Shadow::default(),
                        );
                    }
                }
                Content::Divider => scene.surface(
                    Rect {
                        height: scale.max(1.),
                        ..row
                    },
                    0.,
                    look.hairline(),
                    iced::Color::TRANSPARENT,
                    0.,
                    iced::Shadow::default(),
                ),
                Content::Field {
                    label,
                    placeholder,
                    submit,
                } => {
                    let form = self.mode == Mode::Form;
                    let label_height = if label.is_empty() {
                        0.
                    } else {
                        21. * label.len() as f32 + 8.
                    };
                    if !label.is_empty() {
                        scene.lines(
                            label,
                            Rect {
                                height: label_height * scale - 6. * scale,
                                ..row
                            },
                            13. * scale,
                            21. * scale,
                            palette.muted,
                            false,
                            Weight::Medium,
                        );
                    }
                    if let Some(keyboard) = self.keyboard {
                        // On the label's last line, so it never adds a row.
                        let side = 28. * scale;
                        let label = chip_label(view, &view.layout, true);
                        let chip = chip_width(view, &label, true, scale);
                        scene.styled_button(
                            settings,
                            keyboard,
                            Rect {
                                // Its symbol, not its padding, ends on the field's edge.
                                x: if rtl {
                                    row.x - 10. * scale
                                } else {
                                    row.x + row.width - chip + 10. * scale
                                },
                                y: top + (label_height - 5.) * scale - side,
                                width: chip,
                                height: side,
                            },
                            scale,
                            Kind::Quiet,
                            look.button_radius(side, scale),
                            ButtonContent::Chip {
                                icon: Some(Emblem::Keyboard),
                                label: &label,
                                trailing: Some(Emblem::Cycle),
                            },
                        );
                    }
                    let field = Rect {
                        y: top + label_height * scale,
                        height: if form { FIELD } else { BUTTON } * scale,
                        ..row
                    };
                    let radius = (look.radius.input * scale)
                        .min(if form { FIELD } else { BUTTON } * scale / 2.);
                    let active = view.prompt.is_some() && !view.busy && scene.field_focus;
                    let ring = if view.failed {
                        palette.danger
                    } else {
                        look.focus
                    };
                    if form {
                        if active {
                            // One soft halo around the pill, in the field's state colour.
                            scene.surface(
                                Rect {
                                    x: field.x - 3. * scale,
                                    y: field.y - 3. * scale,
                                    width: field.width + 6. * scale,
                                    height: field.height + 6. * scale,
                                },
                                radius + 3. * scale,
                                iced::Color::TRANSPARENT,
                                style::rgba(ring, 0.24),
                                3. * scale,
                                iced::Shadow::default(),
                            );
                        }
                        scene.raised_surface(
                            field,
                            radius,
                            look.glass(),
                            if active {
                                style::rgba(ring, 1.)
                            } else {
                                look.glass_edge()
                            },
                            iced::Shadow {
                                color: iced::Color::from_rgba(
                                    0.,
                                    0.,
                                    0.,
                                    if look.dark { 0.22 } else { 0.07 },
                                ),
                                offset: iced::Vector::new(0., 4. * scale),
                                blur_radius: 14. * scale,
                            },
                        );
                    } else {
                        scene.surface(
                            field,
                            radius,
                            look.inset(),
                            if active {
                                style::rgba(ring, 1.)
                            } else {
                                style::rgba(palette.text, 0.2)
                            },
                            if active { 2. * scale } else { scale },
                            iced::Shadow::default(),
                        );
                    }
                    let inset = if form { 6. } else { 4. } * scale;
                    let button_side = field.height - 2. * inset;
                    if let (Some(control), true) = (submit, form) {
                        *view.last_submit.borrow_mut() = Some(control.label.clone());
                    }
                    // While checking, the full-screen field keeps its submit and
                    // reveal slots so nothing jumps.
                    let held = (form && submit.is_none() && view.busy)
                        .then(|| view.last_submit.borrow().clone())
                        .flatten();
                    let reveal_width = if view.can_reveal() || held.is_some() {
                        button_side.min(36. * scale) + 10. * scale
                    } else {
                        0.
                    };
                    let submit_width = match (submit, &held) {
                        (Some(control), _) if form => {
                            // Wide enough for "Checking…" too, so the button never resizes.
                            let checking =
                                view.text_width(&self.checking, 14. * scale) + 26. * scale;
                            (view.text_width(&control.label, 14. * scale).max(checking)
                                + 50. * scale)
                                .max(button_side)
                                + inset
                        }
                        (Some(_), _) => button_side + inset,
                        (None, Some(label)) => {
                            let checking =
                                view.text_width(&self.checking, 14. * scale) + 26. * scale;
                            (view.text_width(label, 14. * scale).max(checking) + 50. * scale)
                                .max(button_side)
                                + inset
                        }
                        (None, None) => 0.,
                    };
                    let trailing = reveal_width + submit_width;
                    // While the system checks, the response stays, dimmed and read-only.
                    let resting_alpha = scene.alpha;
                    if view.busy {
                        scene.alpha *= 0.5;
                    }
                    scene.field(
                        view,
                        settings,
                        Rect {
                            x: field.x
                                + 3. * scale
                                + if rtl { trailing } else { 0. }
                                + if form && !rtl { 6. * scale } else { 0. },
                            y: field.y + 3. * scale,
                            width: (field.width
                                - trailing
                                - 6. * scale
                                - if form { 6. * scale } else { 0. })
                            .max(1.),
                            height: field.height - 6. * scale,
                        },
                        scale,
                        placeholder,
                    );
                    scene.alpha = resting_alpha;
                    // Trailing items, from the outer edge inward.
                    let mut edge = if rtl {
                        field.x + inset
                    } else {
                        field.x + field.width - inset
                    };
                    let mut place = |width: f32| {
                        if rtl {
                            let x = edge;
                            edge += width;
                            x
                        } else {
                            edge -= width;
                            edge
                        }
                    };
                    if let (None, true, true) = (submit, form, view.busy) {
                        // The submit button stays, unavailable, with the spinner in it.
                        let slot = if held.is_some() {
                            submit_width - inset
                        } else {
                            button_side
                        };
                        let x = place(slot);
                        let circle = Rect {
                            x,
                            y: field.y + inset,
                            width: slot,
                            height: button_side,
                        };
                        scene.surface(
                            circle,
                            // Concentric with the field's corners; while the system
                            // checks, the action stays the accent, a step quieter.
                            (radius - inset).max(2. * scale).min(button_side / 2.),
                            style::rgba(palette.accent, if scene.accepted { 1. } else { 0.72 }),
                            iced::Color::TRANSPARENT,
                            0.,
                            iced::Shadow::default(),
                        );
                        // The instruction above says "Checking your password…".
                        let x = x + (slot - button_side) / 2.;
                        let angle = scene.spinner.unwrap_or(0.);
                        let side = (button_side * 0.56).min(22. * scale);
                        scene.progress(
                            Rect {
                                x: x + (button_side - side) / 2.,
                                y: field.y + (field.height - side) / 2.,
                                width: side,
                                height: side,
                            },
                            angle,
                            // The button's label colour.
                            look.on_accent,
                        );
                        place(8. * scale);
                    }
                    let submit = submit.map(|control| view.ready(control));
                    if let Some(control) = submit.as_deref() {
                        if form {
                            // The default action says what it does ("Unlock", "Sign in").
                            let width = submit_width - inset;
                            let x = place(width);
                            scene.styled_button(
                                settings,
                                control,
                                Rect {
                                    x,
                                    y: field.y + inset,
                                    width,
                                    height: button_side,
                                },
                                scale,
                                // Nothing typed yet: the action rests, faded, until there is.
                                if view.busy {
                                    Kind::Glass
                                } else {
                                    Kind::Primary
                                },
                                (radius - inset).max(2. * scale).min(button_side / 2.),
                                ButtonContent::Chip {
                                    icon: None,
                                    label: &control.label,
                                    trailing: Some(Emblem::Arrow),
                                },
                            );
                            place(4. * scale);
                        } else {
                            let x = place(button_side);
                            scene.icon_button(
                                view,
                                settings,
                                control,
                                Emblem::Arrow,
                                Rect {
                                    x,
                                    y: field.y + inset,
                                    width: button_side,
                                    height: button_side,
                                },
                                scale,
                            );
                        }
                        place(4. * scale);
                    }
                    if view.can_reveal() {
                        let control = Control::new(
                            crate::input::REVEAL_CONTROL,
                            if view.revealed() {
                                fl!("session-hide-response")
                            } else {
                                fl!("session-show-response")
                            },
                        );
                        let side = button_side.min(36. * scale);
                        let x = place(side);
                        scene.icon_button(
                            view,
                            settings,
                            &control,
                            if view.revealed() {
                                Emblem::EyeOff
                            } else {
                                Emblem::Eye
                            },
                            Rect {
                                x,
                                y: field.y + (field.height - side) / 2.,
                                width: side,
                                height: side,
                            },
                            scale,
                        );
                        place(reveal_width - side);
                    }
                }
                Content::Pill(control) => {
                    let pill = Rect {
                        height: FIELD * scale,
                        ..row
                    };
                    scene.button(view, settings, control, pill, scale, false);
                    if let Some(angle) = scene.spinner {
                        let side = 22. * scale;
                        scene.spinner(
                            Rect {
                                x: if rtl {
                                    pill.x + 16. * scale
                                } else {
                                    pill.x + pill.width - 16. * scale - side
                                },
                                y: pill.y + (pill.height - side) / 2.,
                                width: side,
                                height: side,
                            },
                            angle,
                            palette.accent,
                            look.track(),
                        );
                    }
                }
                Content::Links(controls) => {
                    self.populate_links(
                        view,
                        settings,
                        scene,
                        controls,
                        left,
                        width,
                        top + 2. * scale,
                        scale,
                    );
                }
                Content::Buttons(controls, treatment) => {
                    let height = self.row_height(controls, *treatment);
                    if *treatment == Treatment::Choice
                        && (self.panel.list_actions || self.card)
                        && controls
                            .iter()
                            .all(|control| control.kind != ControlKind::Back)
                    {
                        for control in controls {
                            self.populate_row(
                                view,
                                settings,
                                scene,
                                control,
                                Rect {
                                    height: height * scale,
                                    ..row
                                },
                                scale,
                            );
                        }
                    } else {
                        self.populate_buttons(
                            view,
                            settings,
                            scene,
                            controls,
                            Rect {
                                height: height * scale,
                                ..row
                            },
                            scale,
                            *treatment == Treatment::Utility,
                        );
                    }
                }
                Content::System => self.populate_system(view, settings, scene, row, scale, true),
            }
        }
    }

    /// Quiet account actions, centred on one line.
    #[allow(clippy::too_many_arguments)]
    fn populate_links(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        controls: &[&Control],
        left: f32,
        width: f32,
        y: f32,
        scale: f32,
    ) {
        let gap = 6. * scale;
        let full = |control: &Control| match &control.kind {
            ControlKind::AccountChooser { text, .. } => text.clone(),
            ControlKind::AccountShortcut { name, .. } => name.clone(),
            _ => control.label.clone(),
        };
        let measure = |label: &dyn Fn(&Control) -> String| -> f32 {
            controls
                .iter()
                .map(|control| {
                    let extra = if matches!(control.kind, ControlKind::AccountShortcut { .. }) {
                        48.
                    } else {
                        70.
                    };
                    view.text_width(&label(control), 14. * scale) + extra * scale
                })
                .sum::<f32>()
                + gap * controls.len().saturating_sub(1) as f32
        };
        // Accounts shorten to first names when their full names would
        // outgrow the field above them.
        let short = measure(&full) > width;
        let first = |control: &Control| match &control.kind {
            ControlKind::AccountShortcut { name, .. } => {
                name.split_whitespace().next().map(str::to_owned)
            }
            _ => None,
        };
        let label = |control: &Control| match &control.kind {
            ControlKind::AccountShortcut { name, initials } if short && !initials.is_empty() => {
                let given = first(control).unwrap_or_else(|| name.clone());
                let shared = controls
                    .iter()
                    .filter(|other| first(other).as_ref() == Some(&given))
                    .count()
                    > 1;
                // Two people with one first name keep their last name's initial.
                match name.split_whitespace().skip(1).last() {
                    Some(last) if shared => {
                        format!("{given} {}.", last.chars().next().unwrap_or_default())
                    }
                    _ => given,
                }
            }
            _ => full(control),
        };
        // Long names give way evenly rather than running off the form.
        let widest =
            (width - gap * controls.len().saturating_sub(1) as f32) / controls.len().max(1) as f32;
        let mut widths: Vec<_> = controls
            .iter()
            .map(|control| {
                let extra = if matches!(control.kind, ControlKind::AccountShortcut { .. }) {
                    48.
                } else {
                    70.
                };
                let size = 14.;
                (view.text_width(&label(control), size * scale) + extra * scale).min(width)
            })
            .collect();
        let gaps = gap * widths.len().saturating_sub(1) as f32;
        if widths.iter().sum::<f32>() + gaps > width {
            widths.iter_mut().for_each(|w| *w = w.min(widest));
        }
        let total = widths.iter().sum::<f32>() + gaps;
        let mut x = left + (width - total) / 2.;
        let mut placed: Vec<_> = controls.iter().zip(widths).collect();
        if canopa_i18n::direction().is_rtl() {
            placed.reverse();
        }
        for (control, w) in placed {
            let text = label(control);
            if let ControlKind::AccountShortcut { initials, .. } = &control.kind {
                // Another account: its picture and first name, one click away.
                let rect = Rect {
                    x,
                    y,
                    width: w,
                    height: 36. * scale,
                };
                let waiting;
                let control = if view.busy && !view.searching() {
                    waiting = Control {
                        enabled: false,
                        ..(*control).clone()
                    };
                    &waiting
                } else {
                    *control
                };
                scene.styled_button(
                    settings,
                    control,
                    rect,
                    scale,
                    Kind::Glass,
                    Look::new(settings).button_radius(rect.height, scale),
                    ButtonContent::Text {
                        label: "",
                        size: 14.,
                        weight: Weight::Normal,
                        centered: false,
                    },
                );
                let side = 28. * scale;
                let rtl = canopa_i18n::direction().is_rtl();
                // While a response is checked the accounts wait, visibly.
                let staged = scene.alpha;
                if !control.enabled {
                    scene.alpha *= 0.7;
                }
                let picture = Rect {
                    x: if rtl {
                        rect.x + rect.width - 4. * scale - side
                    } else {
                        rect.x + 4. * scale
                    },
                    y: rect.y + 4. * scale,
                    width: side,
                    height: side,
                };
                if let Some(source) = &control.picture {
                    scene.picture(source, picture);
                } else if initials.is_empty() {
                    scene.anonymous(picture, settings);
                } else {
                    scene.initials(initials, picture, settings);
                }
                let look = Look::new(settings);
                scene.label(
                    view.ellipsize(&text, 14., w / scale - 46.),
                    Rect {
                        x: if rtl {
                            rect.x + 8. * scale
                        } else {
                            picture.x + side + 8. * scale
                        },
                        y: rect.y,
                        width: rect.width - side - 20. * scale,
                        height: rect.height,
                    },
                    14. * scale,
                    if control.enabled {
                        look.palette.text
                    } else {
                        look.palette.muted
                    },
                    false,
                    Weight::Medium,
                );
                scene.alpha = staged;
                x += w + gap;
                continue;
            }
            let content = match control.kind {
                ControlKind::Cancel => ButtonContent::Text {
                    label: &text,
                    size: 14.,
                    weight: Weight::Medium,
                    centered: true,
                },
                _ => ButtonContent::Chip {
                    icon: Some(match control.kind {
                        ControlKind::AccountChooser { known: false, .. } => Emblem::Person,
                        _ => Emblem::Accounts,
                    }),
                    label: &text,
                    trailing: None,
                },
            };
            scene.styled_button(
                settings,
                control,
                Rect {
                    x,
                    y,
                    width: w,
                    height: 36. * scale,
                },
                scale,
                // A ghost button: plainly a button, quieter than the field above it.
                Kind::Glass,
                Look::new(settings).button_radius(36. * scale, scale),
                content,
            );
            x += w + gap;
        }
    }

    fn row_height(&self, controls: &[&Control], treatment: Treatment) -> f32 {
        if self.card && treatment == Treatment::Choice {
            return 64.;
        }
        if controls
            .iter()
            .any(|control| matches!(control.kind, ControlKind::Tile(_)))
        {
            TILE
        } else if controls
            .iter()
            .any(|control| matches!(control.kind, ControlKind::Account { .. }))
        {
            56.
        } else {
            self.panel.control_height(treatment)
        }
    }

    /// One choice in a chooser list: picture, title, detail and a check mark.
    #[allow(clippy::too_many_arguments)]
    fn populate_row(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        control: &Control,
        rect: Rect,
        scale: f32,
    ) {
        let checked = self.panel.checked_control == Some(control.id);
        // The current choice says so in words as well as with its check mark.
        let current = fl!("session-current");
        let described = self.panel.choice_details.get(&control.id).cloned();
        // Long names and descriptions end with an ellipsis beside the picture
        // and mark. The name is semibold, a little wider than it is measured.
        let room = (rect.width / scale - 132.).max(40.);
        let described = described.map(|detail| view.ellipsize(&detail, 13., room));
        let detail = described.as_deref().or(checked.then_some(current.as_str()));
        let (title, detail, leading) = match &control.kind {
            ControlKind::AccountChooser { text, known } => (
                text.as_str(),
                None,
                Some(Leading::Icon(if *known {
                    Emblem::Accounts
                } else {
                    Emblem::Person
                })),
            ),
            ControlKind::Account {
                name,
                detail: account,
                initials,
            } => (
                name.as_str(),
                account.as_deref().or(detail),
                Some(Leading::account(view, control, initials)),
            ),
            _ if self.panel.emblem == Emblem::Accounts => {
                let name = view.ellipsize(&control.label, 16., room);
                return self.populate_account_row(
                    settings, scene, control, &name, rect, scale, checked, detail,
                );
            }
            _ => (
                control.label.as_str(),
                detail,
                Some(Leading::Icon(
                    if self.panel.emblem == Emblem::Display && is_recovery(&control.label) {
                        Emblem::Lifebuoy
                    } else {
                        self.panel.emblem
                    },
                )),
            ),
        };
        let title = view.ellipsize(title, 16., room);
        scene.styled_button(
            settings,
            control,
            rect,
            scale,
            Kind::Row { checked },
            (Look::new(settings).radius.row * scale).min(rect.height / 2.),
            ButtonContent::Row {
                leading,
                title: &title,
                detail,
                checked,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_account_row(
        &self,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        control: &Control,
        name: &str,
        rect: Rect,
        scale: f32,
        checked: bool,
        detail: Option<&str>,
    ) {
        let monogram = initials(&control.label);
        scene.styled_button(
            settings,
            control,
            rect,
            scale,
            Kind::Row { checked },
            (Look::new(settings).radius.row * scale).min(rect.height / 2.),
            ButtonContent::Row {
                leading: Some(match &control.picture {
                    Some(picture) => Leading::Picture(picture),
                    None => Leading::Initials(&monogram),
                }),
                title: name,
                detail,
                checked,
            },
        );
    }

    /// A dialog's footer: the disclosure at the start, then Cancel and the
    /// default action at the end.
    fn populate_footer(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        row: Rect,
        scale: f32,
    ) {
        let rtl = canopa_i18n::direction().is_rtl();
        let gap = 10. * scale;
        let fit = |control: &Control| {
            // Wide enough that a changing label ("Checking…") never moves Cancel.
            (view.text_width(&control.label, 14. * scale) + 40. * scale).max(140. * scale)
        };
        let mut widths: Vec<f32> = self.footer.iter().map(|control| fit(control)).collect();
        let disclosure_width = self
            .footer_disclosure
            .map(|control| view.text_width(&control.label, 14. * scale) + 64. * scale);
        let available = row.width - disclosure_width.map_or(0., |w| w + gap);
        let total = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
        if total > available {
            let each = (available - gap * widths.len().saturating_sub(1) as f32)
                / widths.len().max(1) as f32;
            widths.iter_mut().for_each(|w| *w = each);
        }
        // The default action is last, at the trailing edge.
        let mut edge = if rtl { row.x } else { row.x + row.width };
        for (control, width) in self.footer.iter().zip(widths).rev() {
            let x = if rtl {
                let x = edge;
                edge += width + gap;
                x
            } else {
                edge -= width;
                let x = edge;
                edge -= gap;
                x
            };
            let rect = Rect { x, width, ..row };
            if let Some(angle) = scene
                .spinner
                .filter(|_| view.primary_control == Some(control.id) && !control.enabled)
                // Before a question there is nothing at work yet.
                .filter(|_| view.working.is_none() && view.prompt.is_some())
            {
                // The default action shows the work in its own place, as the
                // full-screen surfaces do: a tonal pill, spinner and label centred.
                let look = Look::new(settings);
                scene.surface(
                    rect,
                    look.button_radius(rect.height, scale),
                    style::rgba(look.palette.accent, 1.),
                    iced::Color::TRANSPARENT,
                    0.,
                    iced::Shadow::default(),
                );
                let side = 16. * scale;
                let label = view.text_width(&control.label, 14. * scale);
                let group = side + 8. * scale + label;
                let start = rect.x + (rect.width - group) / 2.;
                let (spinner_x, label_x) = if rtl {
                    (start + label + 8. * scale, start)
                } else {
                    (start, start + side + 8. * scale)
                };
                scene.progress(
                    Rect {
                        x: spinner_x,
                        y: rect.y + (rect.height - side) / 2.,
                        width: side,
                        height: side,
                    },
                    angle,
                    look.on_accent,
                );
                scene.label(
                    control.label.clone(),
                    Rect {
                        x: label_x,
                        width: label + 4. * scale,
                        ..rect
                    },
                    14. * scale,
                    look.on_accent,
                    false,
                    Weight::Medium,
                );
            } else {
                scene.button(view, settings, control, rect, scale, false);
            }
        }
        // A visible field or the default action carries the spinner itself.
        if let Some(angle) = scene.spinner.filter(|_| {
            (view.prompt.is_none() || view.hide_input) && view.primary_control.is_none()
        }) {
            let side = 22. * scale;
            let x = if rtl { edge } else { edge - side };
            scene.spinner(
                Rect {
                    x,
                    y: row.y + (row.height - side) / 2.,
                    width: side,
                    height: side,
                },
                angle,
                Look::new(settings).palette.accent,
                Look::new(settings).track(),
            );
        }
        if let (Some(control), Some(width)) = (self.footer_disclosure, disclosure_width) {
            let width = width.min(row.width);
            let back = control.kind == ControlKind::Back;
            scene.styled_button(
                settings,
                control,
                Rect {
                    // A link-like action keeps its text, not its padding, on the
                    // content edge.
                    x: if rtl {
                        row.x + row.width - width + if back { 0. } else { 12. * scale }
                    } else if back {
                        row.x
                    } else {
                        row.x - 12. * scale
                    },
                    width,
                    ..row
                },
                scale,
                // Going back weighs the same as Cancel; details are an outlined
                // secondary action, lighter than the footer's buttons.
                // Details are a quiet link-like action, so only Cancel and the
                // main action read as buttons.
                if back { Kind::Secondary } else { Kind::Quiet },
                Look::new(settings).button_radius(row.height, scale),
                if control.kind == ControlKind::Back {
                    ButtonContent::Chip {
                        icon: Some(Emblem::ArrowBack),
                        label: &control.label,
                        trailing: None,
                    }
                } else {
                    ButtonContent::Chip {
                        icon: None,
                        label: &control.label,
                        trailing: Some(Emblem::Chevron),
                    }
                },
            );
        }
    }

    fn populate_requester(
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        requester: &Requester,
        path: Option<&str>,
        note: &[String],
        row: Rect,
        scale: f32,
    ) {
        let look = Look::new(settings);
        let palette = look.palette;
        let rtl = canopa_i18n::direction().is_rtl();
        let height = requester.height(path, note) * scale;
        let (fill, border) = if requester.warning {
            (
                style::rgba(palette.warning, 0.12),
                style::rgba(palette.warning, 0.6),
            )
        } else {
            (
                style::rgba(palette.raised, if look.dark { 0.75 } else { 0.7 }),
                look.hairline(),
            )
        };
        scene.surface(
            Rect { height, ..row },
            (look.radius.card * scale).min(height / 2.),
            fill,
            border,
            scale,
            iced::Shadow::default(),
        );
        let indent = if requester.warning { 40. * scale } else { 0. };
        let area = Rect {
            x: row.x + 16. * scale + if rtl { 0. } else { indent },
            width: row.width - 32. * scale - indent,
            height: 20. * scale,
            ..row
        };
        if requester.warning {
            let side = 24. * scale;
            scene.icon(
                Emblem::Alert,
                Rect {
                    x: if rtl {
                        row.x + row.width - 16. * scale - side
                    } else {
                        row.x + 16. * scale
                    },
                    y: row.y + 12. * scale,
                    width: side,
                    height: side,
                },
                look.warning(),
            );
        }
        let mut y = row.y + 11. * scale;
        if !requester.warning {
            scene.label(
                fl!("session-requested-by"),
                Rect {
                    y,
                    height: 18. * scale,
                    ..area
                },
                13. * scale,
                palette.muted,
                false,
                Weight::Medium,
            );
            y += 18. * scale;
        }
        scene.label(
            requester.title.as_str(),
            Rect {
                y,
                height: 24. * scale,
                ..area
            },
            15. * scale,
            palette.text,
            false,
            Weight::Semibold,
        );
        y += 25. * scale;
        if let Some(path) = path {
            scene.code(
                &short_path(path),
                Rect { y, ..area },
                13. * scale,
                palette.text,
            );
            y += REQUESTER_LINE * scale;
        }
        scene.lines(
            note,
            Rect {
                y,
                height: REQUESTER_LINE * note.len() as f32 * scale,
                ..area
            },
            13. * scale,
            REQUESTER_LINE * scale,
            palette.muted,
            false,
            Weight::Normal,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_request(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        request: &Request<'_>,
        row: Rect,
        scale: f32,
    ) {
        let look = Look::new(settings);
        let palette = look.palette;
        let rtl = canopa_i18n::direction().is_rtl();
        let (left, width, top) = (row.x, row.width, row.y);
        let height = request.height() * scale;
        scene.surface(
            Rect { height, ..row },
            (look.radius.card * scale).min(height / 2.),
            style::rgba(palette.raised, if look.dark { 0.75 } else { 0.7 }),
            look.hairline(),
            scale,
            iced::Shadow::default(),
        );
        if !request.policy
            && let Some((caption, groups)) = fingerprint_groups(&request.lines)
        {
            let area = Rect {
                x: left + 16. * scale,
                width: width - 32. * scale,
                height: 20. * scale,
                ..row
            };
            let mut base = top;
            if let Some(subject) = request.subject {
                let (name, details) = key_subject(subject);
                scene.label(
                    fl!("session-key-identity"),
                    Rect {
                        y: top + 10. * scale,
                        ..area
                    },
                    13. * scale,
                    palette.muted,
                    false,
                    Weight::Medium,
                );
                scene.label(
                    name,
                    Rect {
                        y: top + 31. * scale,
                        height: 24. * scale,
                        ..area
                    },
                    15.5 * scale,
                    palette.text,
                    false,
                    Weight::Semibold,
                );
                if !details.is_empty() {
                    scene.label(
                        details.join(" · "),
                        Rect {
                            y: top + 53. * scale,
                            ..area
                        },
                        13.5 * scale,
                        palette.muted,
                        false,
                        Weight::Normal,
                    );
                }
                base += KEY_IDENTITY * scale;
                scene.surface(
                    Rect {
                        y: base,
                        height: scale.max(1.),
                        ..area
                    },
                    0.,
                    look.hairline(),
                    iced::Color::TRANSPARENT,
                    0.,
                    iced::Shadow::default(),
                );
            }
            scene.label(
                caption,
                Rect {
                    y: base + 11. * scale,
                    ..area
                },
                13. * scale,
                palette.muted,
                false,
                Weight::Medium,
            );
            for (index, group) in groups.iter().enumerate() {
                scene.code(
                    group.trim(),
                    Rect {
                        y: base + (34. + 22. * index as f32) * scale,
                        height: 22. * scale,
                        ..area
                    },
                    14.5 * scale,
                    palette.text,
                );
            }
            return;
        }
        let alone = request.subject.is_none() && request.lines.is_empty();
        let mut y = top + if alone { 10. } else { 12. } * scale;
        if let Some(subject) = request.subject {
            scene.label(
                subject,
                Rect {
                    x: left + 16. * scale,
                    y,
                    width: width - 32. * scale,
                    height: 24. * scale,
                },
                15. * scale,
                palette.text,
                false,
                Weight::Semibold,
            );
            y += 27. * scale;
        }
        if !request.lines.is_empty() {
            scene.lines(
                &request.lines,
                Rect {
                    x: left + 16. * scale,
                    y,
                    width: width - 32. * scale,
                    height: 21. * request.lines.len() as f32 * scale,
                },
                14. * scale,
                21. * scale,
                palette.text,
                false,
                Weight::Normal,
            );
            y += 21. * request.lines.len() as f32 * scale;
        }
        if let Some(account) = request.account {
            if request.subject.is_some() || !request.lines.is_empty() {
                y += 2. * scale;
            }
            let side = 40. * scale;
            let avatar = Rect {
                x: if rtl {
                    left + width - 14. * scale - side
                } else {
                    left + 14. * scale
                },
                y: y + 2. * scale,
                width: side,
                height: side,
            };
            if view.user_avatar.is_some() || view.avatar.is_some() {
                scene.avatar(view, avatar, settings);
            } else {
                scene.initials(&initials(account), avatar, settings);
            }
            let text_x = left + if rtl { 14. } else { 68. } * scale;
            let text_width = width - 82. * scale;
            // The account that authenticates, then what kind of account it is,
            // as in a choice between several.
            scene.label(
                view.custom
                    .get("account-caption")
                    .cloned()
                    .unwrap_or_else(|| fl!("session-authenticating-as")),
                Rect {
                    x: text_x,
                    y: y + 25. * scale,
                    width: text_width,
                    height: 18. * scale,
                },
                13. * scale,
                palette.muted,
                false,
                Weight::Normal,
            );
            scene.label(
                account,
                Rect {
                    x: text_x,
                    y: y + 1. * scale,
                    width: text_width,
                    height: 24. * scale,
                },
                15. * scale,
                palette.text,
                false,
                Weight::Semibold,
            );
        }
    }
    fn populate_corners(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        scale: f32,
        screen: iced::Size,
    ) {
        let staged = (scene.alpha, scene.offset);
        (scene.alpha, scene.offset) = scene.base;
        // At rest the corner controls recede; waking brings them back.
        scene.alpha *= 1. - 0.15 * scene.rest;
        if !self.system_inline && !self.system.is_empty() {
            let margin = settings.layout.margin * scale;
            self.populate_system(
                view,
                settings,
                scene,
                Rect {
                    x: margin,
                    y: screen.height - margin - CHIP * scale,
                    width: screen.width - 2. * margin,
                    height: CHIP * scale,
                },
                scale,
                false,
            );
        }
        (scene.alpha, scene.offset) = staged;
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_buttons(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        controls: &[&Control],
        row: Rect,
        scale: f32,
        quiet: bool,
    ) {
        let gap = 10. * scale;
        let width = (row.width - gap * controls.len().saturating_sub(1) as f32)
            / controls.len().max(1) as f32;
        for (index, control) in controls.iter().enumerate() {
            let column = if canopa_i18n::direction().is_rtl() {
                controls.len() - 1 - index
            } else {
                index
            };
            scene.button_detail(
                view,
                settings,
                control,
                Rect {
                    x: row.x + (width + gap) * column as f32,
                    width,
                    ..row
                },
                scale,
                quiet,
                self.panel
                    .choice_details
                    .get(&control.id)
                    .map(String::as_str),
            );
        }
    }

    fn populate_system(
        &self,
        view: &SessionView,
        settings: &crate::settings::Settings,
        scene: &mut Scene,
        row: Rect,
        scale: f32,
        centered: bool,
    ) {
        let look = Look::new(settings);
        let palette = look.palette;
        let rtl = canopa_i18n::direction().is_rtl();
        let mut chips = Vec::new();
        for item in &self.system {
            let (control, label, icon, start, level, trailing) = match item {
                SystemItem::Desktop(c) => {
                    // "Desktop: Canopa" says what the chooser changes.
                    let label = c.label.clone();
                    (
                        Some(*c),
                        label,
                        Emblem::Display,
                        true,
                        None,
                        Some(Emblem::ChevronDown),
                    )
                }
                SystemItem::Keyboard(c) => (
                    *c,
                    view.layout.clone(),
                    Emblem::Keyboard,
                    false,
                    None,
                    // It cycles through the layouts rather than opening a list.
                    c.map(|_| Emblem::Cycle),
                ),
                SystemItem::Power(c) => (Some(*c), String::new(), Emblem::Power, false, None, None),
                SystemItem::Status(icon, label, level) => {
                    (None, label.clone(), *icon, false, *level, None)
                }
            };
            let label = chip_label(view, &label, trailing.is_some());
            let width = if label.is_empty() {
                CHIP * scale
            } else {
                chip_width(view, &label, trailing.is_some(), scale)
            };
            chips.push((control, label, icon, start, width, level, trailing));
        }
        let total = chips.iter().map(|c| c.4).sum::<f32>()
            + 10. * scale * chips.len().saturating_sub(1) as f32;
        let mut left = if centered {
            row.x + (row.width - total) / 2.
        } else {
            row.x
        };
        let mut right = row.x + row.width;
        // A passive status has no pill, so its own edge lines up instead.
        let outermost = (self.system.iter()).find(|item| !matches!(item, SystemItem::Desktop(_)));
        if matches!(outermost, Some(SystemItem::Status(..))) && !centered {
            right += if rtl { 0. } else { 14. * scale };
            left -= if rtl { 14. * scale } else { 0. };
        }
        for (control, label, icon, start, width, level, trailing) in chips {
            let from_start = if rtl { !start } else { start };
            let x = if centered || from_start {
                let x = left;
                left += width + 10. * scale;
                x
            } else {
                right -= width;
                let x = right;
                right -= 10. * scale;
                x
            };
            let rect = Rect { x, width, ..row };
            let control = control.map(|control| view.ready(control));
            if let Some(control) = control.as_deref() {
                if label.is_empty() {
                    scene.icon_button(view, settings, control, icon, rect, scale);
                } else {
                    // Selectors are filled pills; switching account is a quiet action.
                    scene.styled_button(
                        settings,
                        control,
                        rect,
                        scale,
                        if matches!(control.kind, ControlKind::AccountChooser { .. }) {
                            Kind::Quiet
                        } else {
                            Kind::Glass
                        },
                        look.button_radius(rect.height, scale),
                        ButtonContent::Chip {
                            icon: Some(icon),
                            label: &label,
                            trailing,
                        },
                    );
                }
            } else {
                // A passive status reads as status, not as a control: no pill.
                // It steps back with the controls beside it.
                let staged = scene.alpha;
                if !view.layout_ready() {
                    scene.alpha *= 0.7;
                }
                let side = 20. * scale;
                let inner = Rect {
                    x: rect.x + 14. * scale,
                    width: rect.width - 28. * scale,
                    ..rect
                };
                scene.status_icon(
                    icon,
                    Rect {
                        x: if rtl {
                            inner.x + inner.width - side
                        } else {
                            inner.x
                        },
                        y: rect.y + (rect.height - side) / 2.,
                        width: side,
                        height: side,
                    },
                    palette.text,
                    level,
                );
                scene.label(
                    label,
                    Rect {
                        x: inner.x + if rtl { 0. } else { side + 8. * scale },
                        width: (inner.width - side - 8. * scale).max(1.),
                        ..rect
                    },
                    14. * scale,
                    palette.text,
                    false,
                    Weight::Medium,
                );
                scene.alpha = staged;
            }
        }
    }
}

/// A labelled chip in the bottom corners.
/// A chip's label, shortened to what the widest chip shows.
fn chip_label(view: &SessionView, label: &str, chooses: bool) -> String {
    let around = if chooses { 74. } else { 58. };
    view.ellipsize(label, 15., CHIP_WIDTH - around)
}
const CHIP_WIDTH: f32 = 260.;
fn chip_width(view: &SessionView, label: &str, chooses: bool, scale: f32) -> f32 {
    let around = if chooses { 74. } else { 58. };
    (view.text_width(label, 15. * scale) + around * scale).min(CHIP_WIDTH * scale)
}

/// Break text into lines that fit a logical width.
fn flow(view: &SessionView, text: &str, size: f32, width: f32) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let words = text.split_whitespace().flat_map(|word| {
        // An address longer than a line continues on the next one.
        let mut parts = vec![String::new()];
        let long = view.text_width(word, size) > width;
        for c in word.chars() {
            let part = parts.last_mut().expect("one part");
            part.push(c);
            if long && view.text_width(part, size) > width {
                part.pop();
                parts.push(c.into());
            }
        }
        parts
    });
    for word in words {
        match rows.last_mut() {
            Some(row) if view.text_width(&format!("{row} {word}"), size) <= width => {
                row.push(' ');
                row.push_str(&word);
            }
            _ => rows.push(word),
        }
    }
    // No word alone on the last line: it takes its neighbour along.
    if let [.., before, last] = rows.as_mut_slice()
        && !last.contains(' ')
        && let Some((rest, moved)) = before.rsplit_once(' ')
        && view.text_width(&format!("{moved} {last}"), size) <= width
    {
        *last = format!("{moved} {last}");
        *before = rest.to_owned();
    }
    rows
}

/// The colour of a strength rating from -1 (rejected) to 1, in the meter's bands.
fn strength_color(level: f32, look: &Look) -> canopa_theme::Rgb {
    let palette = &look.palette;
    match level {
        level if level < 0. => look.danger(),
        level if level <= 0. => palette.muted,
        // Weak is advice, not an error; only a rejected passphrase is.
        level if level < 0.60 => look.warning(),
        _ => palette.accent,
    }
}

/// A troubleshooting session, shown with its own icon.
fn is_recovery(label: &str) -> bool {
    let label = label.to_lowercase();
    [
        "recovery",
        "rescue",
        "safe",
        "failsafe",
        "secours",
        "dépannage",
    ]
    .iter()
    .any(|word| label.contains(word))
}

/// Up to two initials for a display name.
pub fn initials(name: &str) -> String {
    let mut words = name
        .split_whitespace()
        .filter_map(|word| word.chars().next());
    match (words.next(), words.next_back()) {
        (Some(first), Some(last)) => [first, last].iter().collect(),
        (Some(first), None) => first.to_string(),
        _ => String::new(),
    }
}

impl Request<'_> {
    fn height(&self) -> f32 {
        if !self.policy
            && let Some((_, groups)) = fingerprint_groups(&self.lines)
        {
            return if self.subject.is_some() {
                KEY_IDENTITY
            } else {
                0.
            } + 46.
                + 22. * groups.len() as f32;
        }
        let mut height = 0.;
        if self.subject.is_some() || !self.lines.is_empty() {
            height = 27. - 7.
                + if self.subject.is_some() { 23. } else { 0. }
                + 21. * self.lines.len() as f32
                + if self.account.is_some() { 9. } else { 14. };
            if self.subject.is_some() && self.lines.is_empty() && self.account.is_none() {
                height -= 2.;
            }
        }
        if self.account.is_some() {
            height += ACCOUNT_SECTION;
        }
        height
    }
}

fn key_subject(subject: &str) -> (&str, Vec<&str>) {
    let mut parts = subject.split(" · ");
    let name = parts.next().unwrap_or(subject);
    (name, parts.take(2).collect())
}

/// The height of a key card's identity part, above its fingerprint.
const KEY_IDENTITY: f32 = 84.;

fn hex_groups(groups: &[&str]) -> bool {
    groups.len() >= 4
        && groups
            .iter()
            .all(|group| group.len() == 4 && group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// A caption over a fingerprint or key ID, which is read digit by digit.
fn fingerprint_groups(lines: &[String]) -> Option<(&str, &[String])> {
    let (caption, groups) = lines.split_first()?;
    (!groups.is_empty()
        && groups
            .iter()
            .all(|group| hex_groups(&group.split_ascii_whitespace().collect::<Vec<_>>())))
    .then_some((caption.trim_end_matches(':'), groups))
}

#[cfg(test)]
mod tests {
    use super::super::iced::tests::rasterize;
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn fingerprint_card_keeps_identity_caption_and_monospace_hex_rows() {
        let _english = crate::i18n::english();
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Pinentry,
        )
        .unwrap()
        .0;
        let view = SessionView::new(&settings, "Alice".into()).unwrap();
        let panel = AuthenticationPanel {
            height_reserve: 0.,
            heading: "OpenPGP".into(),
            subtitle: String::new(),
            emblem: Emblem::Key,
            dialog: true,
            choices: &[],
            utilities: &[],
            disclosure: None,
            list_actions: false,
            checked_control: None,
            choice_details: Default::default(),
            requester: None,
            account: None,
            confirm_identity: false,
            facts: Vec::new(),
            question: None,
        };
        let groups = ["00DD 88BB 0123 4567 89AB", "CDEF 0123 4567 89AB CDEF"];
        let request = Request {
            subject: Some("Alice · alice@example.com · RSA"),
            lines: std::iter::once("Fingerprint:".to_owned())
                .chain(groups.iter().map(|s| s.to_string()))
                .collect(),
            account: None,
            policy: false,
        };
        let plan = Plan {
            panel: &panel,
            mode: Mode::Dialog,
            width: 528.,
            height: request.height() + 32.,
            height_reserve: 0.,
            username: false,
            avatar: false,
            rows: vec![(16., Content::Request(request))],
            footer: vec![],
            footer_disclosure: None,
            system: vec![],
            system_inline: false,
            shortcuts: Vec::new(),
            card: false,
            checking: String::new(),
            checking_instruction: String::new(),
            heading: Vec::new(),
            keyboard: None,
            pinned: None,
            density: Density::Comfortable,
        };
        let size = iced::Size::new(528., plan.height);
        let mut scene = Scene::new(view.assets.clone());
        plan.populate(
            &view,
            &settings,
            &mut scene,
            Rect {
                x: 0.,
                y: 0.,
                width: size.width,
                height: size.height,
            },
            1.,
            size,
        );
        let actual = rasterize(scene, size, &settings);
        let palette = settings.appearance.palette();
        let mut expected = Scene::new(view.assets.clone());
        let look = Look::new(&settings);
        expected.surface(
            Rect {
                x: 16.,
                y: 16.,
                width: 496.,
                height: plan.height - 32.,
            },
            14.,
            style::rgba(palette.raised, 0.75),
            look.hairline(),
            1.,
            iced::Shadow::default(),
        );
        expected.label(
            fl!("session-key-identity"),
            Rect {
                x: 32.,
                y: 26.,
                width: 464.,
                height: 20.,
            },
            13.,
            look.palette.muted,
            false,
            Weight::Medium,
        );
        // Render an independent Iced monospace text node as the expected hex
        // row, so a regression to the proportional label path is visible.
        for (index, group) in groups.iter().enumerate() {
            expected.place(
                iced::widget::container(
                    iced::widget::text(*group)
                        .font(iced::Font {
                            family: iced::font::Family::Monospace,
                            weight: Weight::Medium,
                            ..iced::Font::DEFAULT
                        })
                        .size(14.5)
                        .color(canopa_ui::color(palette.text))
                        .shaping(iced::advanced::text::Shaping::Advanced),
                )
                .center_y(iced::Length::Fill),
                Rect {
                    x: 32.,
                    y: 134. + 22. * index as f32,
                    width: 464.,
                    height: 22.,
                },
            );
        }
        let expected = rasterize(expected, size, &settings);
        for (start, end) in [(26, 46), (134, 178)] {
            for y in start..end {
                let range = ((y * 528 + 32) * 4)..((y * 528 + 496) * 4);
                assert_eq!(
                    &actual.data()[range.clone()],
                    &expected.data()[range],
                    "fingerprint card at row {y}"
                );
            }
        }
    }
}
