use crate::{background, secret::Secret, settings::Settings};
use anyhow::Result;
use canopa_theme::Rgb;
use image::RgbImage;
use xkbcommon::xkb::Keysym;

mod iced;
mod panel;
mod raster;
mod style;
pub use panel::{
    AuthenticationPanel, DIALOG_MARGIN, DIALOG_MAX_HEIGHT, DIALOG_MIN_HEIGHT, DIALOG_WIDTH,
    Requester, account_label, initials,
};
pub use raster::Emblem;

pub const REQUEST_PAGE_LINES: usize = 6;

#[derive(Clone, Debug)]
pub struct Prompt {
    pub id: u64,
    pub text: String,
    pub echo: bool,
}
impl Prompt {
    /// The question as PAM asks it, without its colon.
    pub fn question(&self) -> &str {
        self.text.trim().trim_end_matches(':').trim()
    }
    /// The question as the surfaces show it: PAM often asks for the password in
    /// English only.
    pub(crate) fn shown(&self) -> String {
        if self.is_password() {
            let known = fl!("session-password-prompt");
            known.trim_end_matches(':').trim().to_owned()
        } else {
            self.question().to_owned()
        }
    }
    /// Whether this asks for the account's password in PAM's own words, rather
    /// than for a PIN, a one-time code or something else.
    pub fn is_password(&self) -> bool {
        let known = fl!("session-password-prompt");
        !self.echo
            && [known.trim_end_matches(':').trim(), "password"]
                .iter()
                .any(|name| self.question().eq_ignore_ascii_case(name))
    }
}

/// What a key did to the keyboard focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusKey {
    /// It moved the focus.
    Moved,
    /// It presses this control.
    Press(usize),
    /// It is for the surface: typing, Escape or Enter in the response field.
    Other,
}

/// What a control means, so the shared view lays it out without reading its
/// (translated) label.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ControlKind {
    #[default]
    Action,
    /// Returns to the previous screen; drawn with a back arrow.
    Back,
    /// Leads to other accounts; `text` is the short label drawn on the row,
    /// `known` whether they are listed there rather than typed.
    AccountChooser { text: String, known: bool },
    /// Opens the desktop chooser; `session` is the selected desktop's name.
    DesktopChooser { session: String },
    /// Opens the power menu; drawn as a round button with the power symbol.
    Power,
    /// A large choice drawn with its icon above the label (power actions).
    Tile(Emblem),
    /// An action that cannot be undone, drawn in the danger colour.
    Destructive,
    /// Chooses a listed account: signs in with it, or authenticates as it in a
    /// dialog, where the panel's `checked_control` is the chosen one. `selected`
    /// marks the current one, which shows the consumer's avatar.
    Account {
        name: String,
        detail: Option<String>,
        initials: String,
    },
    /// An account offered beside the form, which switches to it directly.
    /// Empty initials draw the generic person (another account).
    AccountShortcut { name: String, initials: String },
    /// Leaves a later question or a slow check of a form, in the place of the
    /// accounts under its field.
    Cancel,
}

/// How long a response is checked before a form offers to cancel it.
const SLOW: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Clone, Debug)]
pub struct Control {
    pub id: usize,
    /// The accessible name, and the visible text unless `kind` draws its own.
    pub label: String,
    pub kind: ControlKind,
    /// The account's own picture, in place of its initials.
    pub picture: Option<std::sync::Arc<image::RgbaImage>>,
    /// Where the keyboard focus starts, on surfaces without a response field.
    pub selected: bool,
    pub enabled: bool,
}

impl Control {
    pub fn new(id: usize, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            kind: ControlKind::Action,
            picture: None,
            selected: false,
            enabled: true,
        }
    }

    pub fn with_kind(mut self, kind: ControlKind) -> Self {
        self.kind = kind;
        self
    }
}

/// The Shell's selected player, as the lock screen shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    /// The player's name, such as "Music".
    pub player: String,
    pub playing: bool,
}

pub(crate) type VisualRevision = (u64, (usize, u64), usize, usize, bool, Option<usize>, u64);
/// How large the lock and login screens are drawn on a display of this size,
/// in physical pixels: the same turned upright as lying down.
pub fn screen_scale(width: u32, height: u32) -> f32 {
    let (long, short) = (width.max(height) as f32, width.min(height) as f32);
    (long / 1280.).min(short / 800.).clamp(0.2, 3.)
}

#[derive(PartialEq)]
struct Observed {
    clock: String,
    date: String,
    weather: Option<String>,
}
impl Observed {
    fn read(settings: &Settings) -> Self {
        let now = chrono::Local::now();
        Self {
            clock: settings.clock_text(&now),
            date: settings.date_text(&now),
            weather: settings
                .weather_file
                .as_deref()
                .and_then(|path| {
                    canopa_widgets::weather::Weather::read(
                        path,
                        chrono::Utc::now().timestamp().max(0) as u64,
                    )
                })
                .map(|w| w.label()),
        }
    }
}

/// An output's wallpaper, fitted as the desktop shows it.
pub struct Wallpaper {
    image: RgbImage,
    /// False for a plain backdrop, which is never softened.
    picture: bool,
}
impl Wallpaper {
    /// Behind the sign-in form: softened and dimmed as configured.
    pub fn form(&self, settings: &Settings) -> Result<RgbImage> {
        self.softened(settings, settings.blur, settings.dim)
    }
    /// Behind a resting lock screen: barely softened and lifted less, so the
    /// picture reads before anyone signs in. None when there is no picture.
    pub fn rest(&self, settings: &Settings) -> Result<Option<RgbImage>> {
        self.picture
            .then(|| self.softened(settings, settings.blur / 8, settings.dim * 3 / 5))
            .transpose()
    }
    /// The picture exactly as on the desktop, when there is one.
    pub(crate) fn picture(self) -> Option<RgbImage> {
        self.picture.then_some(self.image)
    }

    fn softened(&self, settings: &Settings, blur: u8, dim: u8) -> Result<RgbImage> {
        let mut image = self.image.clone();
        if !self.picture {
            return Ok(image);
        }
        let (width, height) = image.dimensions();
        background::soften(&mut image, f32::from(blur) * screen_scale(width, height))?;
        // A gentle scrim keeps the clock and the bottom controls legible
        // over bright parts of a picture; the configured dim lies over it.
        let dark = settings.appearance.color_scheme == canopa_theme::ColorScheme::Dark;
        let shade = if dark { 0. } else { 255. };
        let color = [settings.color.0, settings.color.1, settings.color.2];
        for (y, row) in image.chunks_exact_mut(width as usize * 3).enumerate() {
            let t = y as f32 / height as f32;
            let weight =
                0.22 * (1. - t / 0.35).max(0.).powi(2) + 0.30 * ((t - 0.72) / 0.28).max(0.).powi(2);
            // One table per row and channel: every pixel is a lookup.
            let tables = color.map(|color| {
                std::array::from_fn::<u8, 256, _>(|value| {
                    let value = (value as f32 * (1. - weight) + shade * weight) as u16;
                    ((value * u16::from(100 - dim) + u16::from(color) * u16::from(dim)) / 100) as u8
                })
            });
            for pixel in row.chunks_exact_mut(3) {
                for (channel, table) in pixel.iter_mut().zip(&tables) {
                    *channel = table[usize::from(*channel)];
                }
            }
        }
        Ok(image)
    }
}

/// The card on screen, relative to the screen's centre in logical pixels, so
/// that the next step's card grows out of it.
#[derive(Clone, Copy, Default)]
struct Card {
    /// The step that is shown, and the card it took over from.
    step: Option<std::time::Instant>,
    from: Option<crate::layout::Rect>,
    shown: Option<crate::layout::Rect>,
}

pub struct SessionView {
    scene_revision: std::cell::Cell<u64>,
    observed: std::cell::RefCell<Observed>,
    text_renderer: std::rc::Rc<std::cell::RefCell<crate::text::Text>>,
    assets: std::rc::Rc<std::cell::RefCell<iced::Assets>>,
    pub(crate) presentation: std::cell::RefCell<crate::presentation::Host>,
    avatar: Option<image::RgbaImage>,
    user_avatar: Option<std::sync::Arc<image::RgbaImage>>,
    avatar_initials: Option<String>,
    pub controls: Vec<Control>,
    pub primary_control: Option<usize>,
    pub authentication_panel: Option<AuthenticationPanel>,
    /// Pair controls when the consumer has a dedicated settings surface.
    pub pair_controls: bool,
    pub username: String,
    pub secret: Secret,
    pub busy: bool,
    /// Since when a response is being checked.
    check: Option<std::time::Instant>,
    /// The choice that shows the work while `busy`, instead of the default action.
    pub working: Option<usize>,
    /// Confirmation/message dialogs retain controls without a response field.
    pub hide_input: bool,
    /// Enter alone answers the current question. An empty password is not an
    /// attempt, but later questions and new passphrases may be left empty.
    pub accepts_empty: bool,
    /// Draw only the background: the neutral frame a surface leaves on screen
    /// when it hands the display to the next program.
    pub blank: bool,
    pub prompt: Option<Prompt>,
    pub message: String,
    pub failed: bool,
    pub caps: bool,
    pub layout: String,
    pub can_select_layout: bool,
    /// Consumer-owned generation for asynchronous actions; contains no response data.
    pub interaction_epoch: (u64, u64),
    pub battery: Option<canopa_widgets::battery::BatteryState>,
    pub media: Option<NowPlaying>,
    /// A lock screen nobody is using rests: a large clock and the passive
    /// cards over a clearer wallpaper, until a key or the pointer wakes it.
    pub resting: bool,
    /// Lock-screen notification lines from Notify, display text only.
    pub notifications: Option<String>,
    pub custom: std::collections::BTreeMap<String, String>,
    /// The prompt whose secret response is shown; any other prompt is masked.
    reveal: Option<u64>,
    /// The only surface that shows it, when the view is on several displays.
    reveal_on: Option<String>,
    /// Another surface than `reveal_on` is being painted or pointed at.
    veiled: std::cell::Cell<bool>,
    /// The control Tab moved the keyboard focus to. None is the surface's own
    /// start: the response field, or the control marked `selected`.
    focus: Option<usize>,
    motion: crate::motion::Motion,
    card: std::cell::Cell<Card>,
    /// The full-screen submit action's last label, kept while the system checks
    /// so the button keeps its size with a spinner in it.
    pub(crate) last_submit: std::cell::RefCell<Option<String>>,
    /// The keyboard layout control is shown but unavailable (a consumer's
    /// panel covers the form).
    pub layout_unavailable: bool,
}
impl SessionView {
    pub fn new(settings: &Settings, username: String) -> Result<Self> {
        let text_renderer = std::rc::Rc::new(std::cell::RefCell::new(crate::text::Text::new(
            settings.font.clone(),
        )?));
        let assets = std::rc::Rc::new(std::cell::RefCell::new(iced::Assets::with_text(
            text_renderer.clone(),
        )));
        Ok(Self {
            scene_revision: std::cell::Cell::new(1),
            observed: std::cell::RefCell::new(Observed::read(settings)),
            presentation: Default::default(),
            assets,
            text_renderer,
            avatar: settings
                .avatar
                .as_deref()
                .and_then(|path| background::load(path).ok())
                .map(|image| image::imageops::thumbnail(&image, 256, 256)),
            user_avatar: None,
            avatar_initials: None,
            controls: Vec::new(),
            primary_control: None,
            authentication_panel: None,
            pair_controls: false,
            username,
            secret: Secret::default(),
            busy: false,
            working: None,
            check: None,
            hide_input: false,
            accepts_empty: false,
            blank: false,
            prompt: None,
            message: String::new(),
            failed: false,
            caps: false,
            layout: String::new(),
            can_select_layout: false,
            interaction_epoch: (0, 0),
            battery: None,
            media: None,
            resting: false,
            notifications: None,
            custom: Default::default(),
            reveal: None,
            reveal_on: None,
            veiled: Default::default(),
            focus: None,
            last_submit: Default::default(),
            card: Default::default(),
            layout_unavailable: false,
            motion: {
                let motion = crate::motion::Motion::default();
                motion.set_reduced(settings.appearance.reduced_motion());
                motion
            },
        })
    }
    /// Whether the settings name a picture for this surface.
    pub fn has_configured_avatar(&self) -> bool {
        self.avatar.is_some()
    }
    /// The surface's motion: hosts render while it animates; previews fix its clock.
    pub fn motion(&self) -> &crate::motion::Motion {
        &self.motion
    }
    /// Whether the next frame differs from the current one by motion alone.
    pub fn animating(&self) -> bool {
        self.observe_motion();
        self.motion.animating()
    }
    /// When the caret next changes, for hosts to present again.
    pub(crate) fn next_blink(&self) -> Option<std::time::Instant> {
        self.motion.next_blink()
    }
    fn observe_motion(&self) {
        use std::hash::{Hash, Hasher};
        let mut stage = std::collections::hash_map::DefaultHasher::new();
        if let Some(panel) = &self.authentication_panel {
            panel.heading.hash(&mut stage);
            panel.list_actions.hash(&mut stage);
            panel.facts.is_empty().hash(&mut stage);
            panel.confirm_identity.hash(&mut stage);
        }
        self.hide_input.hash(&mut stage);
        self.blank.hash(&mut stage);
        self.motion.observe_rest(self.resting);
        self.motion.observe(stage.finish(), self.failed, self.busy);
        let accepts = self.prompt.is_some() && !self.busy && !self.hide_input && !self.resting;
        self.motion
            .observe_input(accepts.then(|| (self.secret.revision().1, self.secret.count())));
    }
    /// Where to draw a step's card on its way from the previous step's one, and
    /// how present its contents are. None when there was no card before it.
    fn carry_card(
        &self,
        target: crate::layout::Rect,
        screen: ::iced::Size,
        scale: f32,
    ) -> (crate::layout::Rect, Option<f32>) {
        use crate::layout::Rect;
        let target = Rect {
            x: (target.x - screen.width / 2.) / scale,
            y: (target.y - screen.height / 2.) / scale,
            width: target.width / scale,
            height: target.height / scale,
        };
        let mut card = self.enter_step();
        let motion = self.motion.frame();
        let stage = motion.stage;
        let lerp = |from: f32, to: f32| from + (to - from) * stage;
        let shown = card.from.map_or(target, |from| Rect {
            x: lerp(from.x, target.x),
            y: lerp(from.y, target.y),
            width: lerp(from.width, target.width),
            height: lerp(from.height, target.height),
        });
        card.shown = Some(shown);
        self.card.set(card);
        let bounds = Rect {
            x: shown.x * scale + screen.width / 2.,
            y: shown.y * scale + screen.height / 2.,
            width: shown.width * scale,
            height: shown.height * scale,
        };
        (bounds, card.from.map(|_| motion.stage_opacity))
    }
    fn enter_step(&self) -> Card {
        let mut card = self.card.get();
        if card.step != self.motion.step() {
            card.step = self.motion.step();
            card.from = card.shown.take();
        }
        card
    }
    /// Show or mask the current secret response. Returns false when no masked
    /// response is being entered. A new prompt is always masked again.
    pub fn toggle_reveal(&mut self) -> bool {
        let Some(prompt) = self.prompt.as_ref().filter(|_| self.can_reveal()) else {
            return false;
        };
        self.reveal = if self.revealed() {
            None
        } else {
            Some(prompt.id)
        };
        true
    }
    /// Show or mask the response on one of several displays, so it never
    /// appears on the others (a projector, for example).
    pub fn toggle_reveal_on(&mut self, surface: &str) {
        let elsewhere = self.revealed() && self.reveal_on.as_deref() != Some(surface);
        if elsewhere || self.toggle_reveal() {
            self.reveal_on = Some(surface.to_owned());
        }
    }
    /// The question arrived for what is being typed: a response shown by the eye
    /// button stays shown, where a new question starts masked.
    pub fn carry_reveal(&mut self, prompt: u64) {
        let shown = self.prompt.as_ref().map(|prompt| prompt.id);
        if self.reveal.is_some() && self.reveal == shown {
            self.reveal = Some(prompt);
        }
    }
    /// Do something with one surface, which shows the response only when it is
    /// the surface it was revealed on.
    pub(crate) fn on_surface<T>(&self, surface: &str, act: impl FnOnce() -> T) -> T {
        let elsewhere = self.reveal_on.as_deref().is_some_and(|on| on != surface);
        self.veiled.set(elsewhere);
        let result = act();
        self.veiled.set(false);
        result
    }
    /// Whether the current secret response is shown as typed.
    pub fn revealed(&self) -> bool {
        !self.veiled.get()
            // Once submitted, nobody needs to read it.
            && !self.busy
            && self
                .prompt
                .as_ref()
                .is_some_and(|p| !p.echo && !self.hide_input && self.reveal == Some(p.id))
    }
    /// Whether the field runs from right to left, so that Left moves on and
    /// Right moves back: bullets as the interface does, text as it is written.
    pub fn mirrored(&self) -> bool {
        match &self.prompt {
            Some(prompt) if prompt.echo || self.revealed() => {
                crate::text::right_to_left(self.secret.text())
            }
            Some(_) => canopa_i18n::direction().is_rtl(),
            None => false,
        }
    }
    /// Whether the reveal control is offered for the current prompt. While a
    /// response is checked the field holds placeholders, not the response.
    pub fn can_reveal(&self) -> bool {
        self.prompt.as_ref().is_some_and(|p| !p.echo) && !self.hide_input && !self.busy
    }
    /// Whether a response field takes the keyboard when no control has it.
    pub fn has_field(&self) -> bool {
        self.prompt.is_some()
            && !self.hide_input
            // A chosen account confirms with one action: its list shows focus.
            && !self
                .authentication_panel
                .as_ref()
                .is_some_and(|panel| panel.confirm_identity)
    }
    /// Whether the keyboard layout can be changed here: in a dialog the control
    /// belongs to the response field.
    pub(crate) fn offers_layout(&self) -> bool {
        let dialog = self
            .authentication_panel
            .as_ref()
            .is_some_and(|panel| panel.dialog);
        self.can_select_layout && !self.layout.is_empty() && (!dialog || self.has_field())
    }
    /// Where Tab goes, in order: the response field (None) and what belongs to
    /// it, then the available controls. The keyboard layout is beside power, or
    /// belongs to a dialog's field, as on screen.
    fn focus_stops(&self) -> impl Iterator<Item = Option<usize>> {
        let layout = (self.offers_layout() && self.layout_ready())
            .then_some(Some(crate::input::LAYOUT_CONTROL));
        let dialog = self
            .authentication_panel
            .as_ref()
            .is_some_and(|panel| panel.dialog);
        self.has_field()
            .then_some(None)
            .into_iter()
            .chain(
                (self.has_field() && self.can_reveal())
                    .then_some(Some(crate::input::REVEAL_CONTROL)),
            )
            .chain(layout.filter(|_| dialog))
            .chain(self.available(false))
            .chain(layout.filter(|_| !dialog))
            .chain(self.available(true))
    }
    fn available(&self, power: bool) -> impl Iterator<Item = Option<usize>> {
        self.controls
            .iter()
            .filter(move |control| {
                self.ready(control).enabled && (control.kind == ControlKind::Power) == power
            })
            .map(|control| Some(control.id))
    }
    /// Whether a full-screen form is checking a response, while everything
    /// beside its field waits.
    pub fn checking(&self) -> bool {
        self.busy
            && !self.searching()
            && !self.hide_input
            && self
                .authentication_panel
                .as_ref()
                .is_none_or(|panel| !panel.dialog && !panel.list_actions)
    }
    /// Whether a check takes long enough to offer a way out of it.
    pub fn slow(&self) -> bool {
        self.checking() && self.check.is_some_and(|since| since.elapsed() >= SLOW)
    }
    /// Follow the check on every change. Returns when it will be a slow one.
    pub fn follow_check(&mut self) -> Option<std::time::Instant> {
        if !self.checking() {
            self.check = None;
            return None;
        }
        let since = *self.check.get_or_insert_with(std::time::Instant::now);
        (!self.slow()).then(|| since + SLOW)
    }
    /// Whether the keyboard layout can be changed now.
    pub fn layout_ready(&self) -> bool {
        !self.layout_unavailable && !self.checking()
    }
    /// A control as it is now: the default action waits for a response, and
    /// the session's controls wait while one is checked.
    pub(crate) fn ready<'a>(&self, control: &'a Control) -> std::borrow::Cow<'a, Control> {
        let unanswered = self.primary_control == Some(control.id)
            && self.has_field()
            && self.prompt.as_ref().is_some_and(|prompt| !prompt.echo)
            && self.secret.is_empty()
            && !self.accepts_empty;
        let session = matches!(
            control.kind,
            ControlKind::Power | ControlKind::DesktopChooser { .. }
        );
        if (unanswered || session && self.checking()) && control.enabled {
            let mut control = control.clone();
            control.enabled = false;
            std::borrow::Cow::Owned(control)
        } else {
            std::borrow::Cow::Borrowed(control)
        }
    }
    /// Scroll a dialog with a key: its details, or what is above its actions.
    /// Returns false when the key is for something else: arrows move between
    /// buttons where there is no field, and Page Down opens the details once
    /// there is nothing further down.
    pub fn scroll_key(&self, settings: &Settings, key: Keysym) -> bool {
        let Some(panel) = &self.authentication_panel else {
            return false;
        };
        let Some(lines) = crate::input::scroll_key(key) else {
            return false;
        };
        let details = !panel.facts.is_empty();
        let arrow = matches!(
            key,
            Keysym::Up | Keysym::Down | Keysym::KP_Up | Keysym::KP_Down
        );
        if arrow && !details && !self.has_field() {
            return false;
        }
        let moved = self.scroll(settings, "", lines);
        moved || details || key != Keysym::Page_Down || panel.disclosure.is_none()
    }
    /// The control with keyboard focus, or None for the response field.
    pub fn focused(&self) -> Option<usize> {
        let moved = self
            .focus
            .filter(|_| self.focus_stops().any(|stop| stop == self.focus));
        moved.or_else(|| {
            let start = self.controls.iter().find(|control| control.selected)?;
            (!self.has_field()).then_some(start.id)
        })
    }
    /// Give a control the keyboard focus, or return it to where it starts.
    pub fn set_focus(&mut self, control: Option<usize>) {
        self.focus = control;
    }
    fn move_focus(&mut self, backwards: bool) {
        let stops: Vec<_> = self.focus_stops().collect();
        if stops.is_empty() {
            return;
        }
        let at = stops.iter().position(|stop| *stop == self.focused());
        self.focus = stops[match (at, backwards) {
            (Some(at), false) => (at + 1) % stops.len(),
            (Some(at), true) => (at + stops.len() - 1) % stops.len(),
            (None, false) => 0,
            (None, true) => stops.len() - 1,
        }];
    }
    /// Offer a key to the keyboard focus before the surface's own keys. Tab
    /// moves it, and so do the arrows where there is no response field; Enter
    /// and Space press the focused control; typing goes back to the field.
    pub fn focus_key(&mut self, key: Keysym) -> FocusKey {
        let arrows = !self.has_field();
        let rtl = canopa_i18n::direction().is_rtl();
        match key {
            Keysym::Tab => self.move_focus(false),
            Keysym::ISO_Left_Tab => self.move_focus(true),
            Keysym::Down if arrows => self.move_focus(false),
            Keysym::Up if arrows => self.move_focus(true),
            Keysym::Right if arrows => self.move_focus(rtl),
            Keysym::Left if arrows => self.move_focus(!rtl),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                return self.focused().map_or(FocusKey::Other, FocusKey::Press);
            }
            _ => {
                let typing = key.key_char().is_some_and(|c| c != '\u{1b}')
                    || crate::input::edit_key(key, false, false).is_some();
                if typing && self.has_field() {
                    self.focus = None;
                }
                return FocusKey::Other;
            }
        }
        FocusKey::Moved
    }
    /// A fresh backend challenge always starts masked, even if it reuses an ID.
    pub fn mask_response(&mut self) {
        self.reveal = None;
        self.reveal_on = None;
        self.assets.borrow_mut().clear_fields();
        self.cancel_interactions();
    }
    /// The consumer owns asynchronous loading, selection and stale-result policy.
    pub fn set_user_avatar(&mut self, image: Option<std::sync::Arc<image::RgbaImage>>) {
        let unchanged = match (&self.user_avatar, &image) {
            (Some(old), Some(new)) => std::sync::Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            return;
        }
        self.assets.borrow_mut().clear_avatar();
        self.user_avatar = image;
        self.changed();
    }
    pub fn set_avatar_initials(&mut self, initials: Option<String>) {
        let initials = initials.map(|s| s.chars().take(2).collect());
        if self.avatar_initials != initials {
            self.avatar_initials = initials;
            self.changed();
        }
    }
    /// Draw a passive label in consumer-owned content, using shared shaping/fallback.
    pub fn draw_label(
        &self,
        image: &mut RgbImage,
        text: &str,
        position: (f32, f32),
        size: f32,
        max_width: f32,
        color: Rgb,
    ) {
        self.text(image, text, position, size, max_width, color);
    }
    pub fn preview(settings: &Settings, username: String) -> Result<Self> {
        let mut ui = Self::new(settings, username)?;
        ui.prompt = Some(Prompt {
            id: 0,
            text: fl!("session-password-prompt"),
            echo: false,
        });
        ui.custom = settings
            .custom
            .iter()
            .filter(|(_, w)| !w.preview.is_empty())
            .map(|(n, w)| (n.clone(), w.preview.clone()))
            .collect();
        Ok(ui)
    }
    pub fn render(
        &self,
        settings: &Settings,
        name: &str,
        width: u32,
        height: u32,
    ) -> Result<RgbImage> {
        let wallpaper = Self::wallpaper(settings, name, width, height)?;
        let image = self.backdrop(
            wallpaper.form(settings)?,
            wallpaper.rest(settings)?.as_ref(),
            Some(&wallpaper),
        );
        Ok(self.render_on_output(settings, name, image)?.0)
    }

    /// For previews: the wallpaper as the surface shows it at this moment,
    /// blending in the resting and the untouched picture. Native hosts fade
    /// textures instead.
    pub fn backdrop(
        &self,
        mut image: RgbImage,
        rest: Option<&RgbImage>,
        wallpaper: Option<&Wallpaper>,
    ) -> RgbImage {
        self.observe_motion();
        if self
            .authentication_panel
            .as_ref()
            .is_none_or(|panel| panel.dialog)
        {
            return image;
        }
        let motion = self.motion.frame();
        for (layer, opacity) in [
            (rest, motion.rest),
            (wallpaper.map(|wallpaper| &wallpaper.image), motion.clear),
        ] {
            let Some(layer) =
                layer.filter(|layer| opacity > 0. && layer.dimensions() == image.dimensions())
            else {
                continue;
            };
            for (target, source) in image.iter_mut().zip(layer.iter()) {
                *target = (f32::from(*target) * (1. - opacity) + f32::from(*source) * opacity)
                    .round() as u8;
            }
        }
        image
    }
    pub fn prepare_background(
        settings: &Settings,
        name: &str,
        width: u32,
        height: u32,
    ) -> Result<RgbImage> {
        Self::wallpaper(settings, name, width, height)?.form(settings)
    }

    /// Decode and fit an output's wallpaper once, for every way this surface
    /// shows it.
    pub fn wallpaper(
        settings: &Settings,
        name: &str,
        width: u32,
        height: u32,
    ) -> Result<Wallpaper> {
        let bg = settings.for_output(name);
        // Match a desktop that shows the embedded wallpaper on this output.
        let built_in = bg.image.is_none()
            && (settings.built_in_wallpaper.contains(name)
                || settings.built_in_everywhere
                    && background::shows_built_in(settings.solid_color, &settings.appearance));
        if bg.image.is_none()
            && !built_in
            && !settings.solid_color
            && settings.color == settings.appearance.palette().background
        {
            return Ok(Wallpaper {
                image: raster::backdrop(&settings.appearance, width, height)?,
                picture: false,
            });
        }
        background::dimensions(width, height)?;
        let source = if built_in {
            Some(background::built_in(&settings.appearance)?)
        } else {
            bg.image.as_deref().map(background::load).transpose()?
        };
        Ok(Wallpaper {
            image: background::render_source(
                source.as_ref(),
                bg.fit,
                settings.color,
                width,
                height,
            )?,
            picture: source.is_some(),
        })
    }
    pub fn render_over(&self, settings: &Settings, image: RgbImage) -> Result<RgbImage> {
        Ok(self.render_with_hits(settings, image)?.0)
    }
    pub fn render_with_hits(
        &self,
        settings: &Settings,
        image: RgbImage,
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        self.render_on_output(settings, "", image)
    }

    pub fn render_on_output(
        &self,
        settings: &Settings,
        output: &str,
        image: RgbImage,
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        self.render_on_surface(settings, output, output, image)
    }

    /// Native hosts identify widget state by the surface, independently of the
    /// optional output name used for configuration and per-output visibility.
    pub fn render_on_surface(
        &self,
        settings: &Settings,
        surface: &str,
        output: &str,
        image: RgbImage,
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        let (width, height) = image.dimensions();
        let scale = screen_scale(width, height);
        self.render_filtered(settings, surface, image, scale, settings.hidden_on(output))
    }

    /// Ordinary windows choose their logical scale; fullscreen consumers derive it above.
    pub fn render_at_scale(
        &self,
        settings: &Settings,
        image: RgbImage,
        scale: f32,
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        self.render_filtered(settings, "", image, scale, &[])
    }

    pub fn render_dialog(
        &self,
        settings: &Settings,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        background::dimensions(width, height)?;
        let Rgb(r, g, b) = settings.appearance.palette().surface;
        self.render_at_scale(
            settings,
            RgbImage::from_pixel(width, height, image::Rgb([r, g, b])),
            scale,
        )
    }

    fn render_filtered(
        &self,
        settings: &Settings,
        output: &str,
        image: RgbImage,
        scale: f32,
        hidden: &[String],
    ) -> Result<(RgbImage, Vec<(usize, crate::layout::Rect)>)> {
        self.presentation
            .borrow_mut()
            .render(self, settings, output, image, scale, hidden)
    }

    pub(crate) fn scene(
        &self,
        settings: &Settings,
        size: ::iced::Size,
        scale: f32,
        hidden: &[String],
    ) -> iced::Scene {
        use crate::layout::Item;
        if self.blank {
            return iced::Scene::new(self.assets.clone());
        }
        let (width, height) = (size.width, size.height);
        let palette = settings.appearance.palette();
        let observed = self.observed.borrow();
        let mut content = std::collections::BTreeMap::new();
        content.insert(
            "clock".to_owned(),
            Content::Text {
                lines: vec![observed.clock.clone()],
                size: settings.clock_size as f32,
                color: palette.text,
                weight: cosmic_text::Weight::LIGHT,
                icon: None,
            },
        );
        content.insert(
            "date".to_owned(),
            Content::Text {
                lines: vec![observed.date.clone()],
                size: settings.text_size as f32,
                color: raster::mix(palette.muted, palette.text, 0.3),
                weight: cosmic_text::Weight::MEDIUM,
                icon: None,
            },
        );
        content.insert("authentication".to_owned(), Content::Authentication);
        content.retain(|name, _| name == "authentication" || !hidden.contains(name));
        for widget in settings
            .widgets
            .iter()
            .filter(|name| !hidden.contains(name))
        {
            if self.authentication_panel.as_ref().is_some_and(|panel| {
                panel.dialog
                    && matches!(
                        widget.as_str(),
                        "heading"
                            | "subject"
                            | "request-title"
                            | "message-0"
                            | "message-1"
                            | "account"
                            | "avatar"
                    )
            }) {
                continue;
            }
            let value = match widget.as_str() {
                "username" => Some(self.username.clone()),
                "keyboard" => Some(self.layout.clone()).filter(|s| !s.is_empty()),
                "battery" => self.battery_text(),
                "media" => {
                    if let Some(now) = self.media.clone() {
                        content.insert(widget.clone(), Content::Media(now));
                    }
                    None
                }
                "notifications" => {
                    if let Some(lines) = self.notifications.as_deref() {
                        let lines: Vec<String> = lines.lines().map(str::to_owned).take(4).collect();
                        if !lines.is_empty() {
                            content.insert(widget.clone(), Content::Notices(lines));
                        }
                    }
                    None
                }
                "weather" => observed.weather.clone(),
                "avatar" => {
                    if self.avatar.is_some()
                        || self.user_avatar.is_some()
                        || self.avatar_initials.is_some()
                    {
                        content.insert(widget.clone(), Content::Avatar);
                    }
                    None
                }
                _ => self.custom.get(widget).cloned(),
            };
            if let Some(value) = value.filter(|s| !s.is_empty()) {
                let definition = settings.custom.get(widget);
                let text =
                    definition.map_or(value.clone(), |w| w.format.replace("{output}", &value));
                let size = definition.map_or(15., |w| w.size as f32);
                let default_color = if widget == "keyboard" && self.authentication_panel.is_some() {
                    palette.text
                } else {
                    palette.muted
                };
                let color = definition.map_or(default_color, |w| match w.color.as_str() {
                    "text" => palette.text,
                    "accent" => palette.accent,
                    "warning" => palette.warning,
                    "danger" => palette.danger,
                    "success" => palette.success,
                    _ => Rgb::parse_hex(&w.color).unwrap_or(palette.muted),
                });
                content.insert(
                    widget.clone(),
                    Content::Text {
                        lines: wrap(&text, 64, 4),
                        size,
                        color,
                        weight: cosmic_text::Weight::NORMAL,
                        icon: match widget.as_str() {
                            "battery" => Some(Emblem::Battery),
                            "keyboard" => Some(Emblem::Keyboard),
                            _ => None,
                        },
                    },
                );
            }
        }
        let prompt = self.prompt.as_ref().filter(|_| !self.hide_input);
        let label = prompt.map(|prompt| wrap(prompt.text.trim_end_matches(':'), 56, 8));
        let label_height = label.as_ref().map_or(0., |lines| 21. * lines.len() as f32);
        let hints = self.authentication_hints();
        let layout_control = self.layout_control();
        let input_offset = if self.hide_input { 52. } else { 0. };
        let columns = if self.pair_controls { 2 } else { 1 };
        let control_rows =
            (self.controls.len() + usize::from(layout_control.is_some())).div_ceil(columns);
        let auth_height = 70. - input_offset
            + label_height
            + 20. * hints.len().max(1) as f32
            + 42. * control_rows as f32;
        // Adjacent identity widgets share the authentication header in a column.
        // Independently placed widgets and per-output visibility remain intact.
        let auth_region = settings.layout.regions.iter().find(|region| {
            !region.row && region.widgets.iter().any(|name| name == "authentication")
        });
        let inline_identity = auth_region
            .and_then(|region| {
                region
                    .widgets
                    .windows(2)
                    .find(|pair| pair[1] == "authentication")
            })
            .map(|pair| pair[0].as_str());
        let pin_origin = settings.layout.glances();
        let corners_free = !settings.layout.regions.iter().any(|region| {
            use crate::layout::Anchor;
            matches!(region.anchor, Anchor::BottomLeft | Anchor::BottomRight)
                && region
                    .widgets
                    .iter()
                    .any(|name| content.contains_key(name) || settings.widgets.contains(name))
        });
        // With large text on a small display the form closes up and its clock
        // keeps the usual size, before the text itself has to shrink.
        let text_scale = settings.text_scale();
        let tight = pin_origin
            && self.authentication_panel.as_ref().is_some_and(|panel| {
                let above = ["clock", "date"].iter().filter_map(|name| {
                    auth_region?.widgets.iter().find(|widget| widget == name)?;
                    match content.get(*name)? {
                        Content::Text { size, .. } => Some(size + 7. + settings.layout.gap),
                        _ => None,
                    }
                });
                !panel.dialog
                    && text_scale > 1.
                    && above.sum::<f32>()
                        + panel.height_reserve
                        + 2. * settings.layout.margin
                        + CORNERS
                        > height / scale
            });
        let shrunk = if tight { 1. / text_scale } else { 1. };
        if let Some(Content::Text { size, .. }) = content.get_mut("clock") {
            *size *= shrunk;
        }
        let mut panel = self.authentication_panel.as_ref().map(|panel| {
            let username =
                inline_identity == Some("username") && content.remove("username").is_some();
            let avatar = inline_identity == Some("avatar") && content.remove("avatar").is_some();
            let keyboard_inline = !panel.dialog
                && auth_region.is_some_and(|region| {
                    region
                        .widgets
                        .windows(2)
                        .any(|pair| pair[0] == "authentication" && pair[1] == "keyboard")
                })
                && content.remove("keyboard").is_some();
            panel.plan(
                self,
                layout_control.as_ref(),
                keyboard_inline,
                username,
                avatar,
                pin_origin,
                corners_free,
                height / scale,
                tight,
            )
        });
        // A card takes the clock's place when both would be small.
        if tight && panel.as_ref().is_some_and(|plan| plan.has_card()) {
            content.remove("clock");
            content.remove("date");
        }
        // A battery level at the bottom centre joins the corner controls.
        if let Some(plan) = panel.as_mut()
            && settings.layout.regions.iter().any(|region| {
                region.anchor == crate::layout::Anchor::BottomCenter
                    && region.widgets.iter().any(|name| name == "battery")
            })
            && let Some(Content::Text { lines, .. }) = content.get("battery")
            && plan.add_status(
                Emblem::Battery,
                lines.concat(),
                self.battery
                    .as_ref()
                    .map(|battery| (battery.percentage / 100.).clamp(0., 1.) as f32),
            )
        {
            content.remove("battery");
        }
        let above_corners = height
            - panel.as_ref().map_or(0., |plan| {
                plan.corner_reserve(self, width / scale, settings.layout.margin) * scale
            });
        let items: Vec<_> = content
            .iter()
            .map(|(name, content)| {
                let (w, h) = match content {
                    Content::Text {
                        lines, size, icon, ..
                    } => (
                        lines
                            .iter()
                            .map(|s| self.clock_width(s, *size, name == "clock"))
                            .fold(0., f32::max)
                            .max(1.)
                            + if icon.is_some() { size * 1.6 } else { 0. },
                        (size + 7.) * lines.len() as f32,
                    ),
                    Content::Avatar => (64., 64.),
                    Content::Media(_) => (CARD_WIDTH, MEDIA_HEIGHT),
                    Content::Notices(lines) => {
                        (CARD_WIDTH, 54. + 22. * notice_rows(lines).len() as f32)
                    }
                    Content::Authentication => {
                        panel.as_ref().map_or((400., auth_height), |panel| {
                            panel
                                .size((above_corners / scale - 2. * settings.layout.margin).max(1.))
                        })
                    }
                };
                Item {
                    name: name.clone(),
                    width: w * scale,
                    height: h * scale,
                    reserve: match content {
                        // Every step keeps the clock where the form has it.
                        Content::Authentication if pin_origin => {
                            panel.as_ref().map_or(h, |plan| plan.reserve(h))
                        }
                        _ => h,
                    } * scale,
                }
            })
            .collect();
        let placements = settings.layout.plan(width, above_corners, scale, &items);
        let mut scene = iced::Scene::new(self.assets.clone());
        let dialog = self
            .authentication_panel
            .as_ref()
            .is_some_and(|panel| panel.dialog);
        scene.glass = !dialog;
        scene.glass_light = settings.appearance.color_scheme == canopa_theme::ColorScheme::Light;
        self.observe_motion();
        let motion = self.motion.frame();
        // The compositor animates dialog windows opening; full-screen surfaces
        // bring their own content in.
        if !dialog {
            scene.alpha = motion.opacity;
            scene.offset = (0., motion.rise * scale);
        }
        scene.base = (scene.alpha, scene.offset);
        // Only the sign-in form stacked under the clock rests; other layouts
        // and dialogs keep their content in place.
        let glance_capable = pin_origin && panel.as_ref().is_some_and(|plan| plan.rests());
        scene.rest = if glance_capable { motion.rest } else { 0. };
        scene.shake = motion.shake * scale;
        scene.spinner = motion.spinner;
        scene.clear = motion.clear;
        scene.typed = motion.typed;
        scene.caret = motion.caret;
        scene.accepted = self.motion.leaving();
        scene.focus = self.focused();
        scene.field_focus = self.has_field() && scene.focus.is_none();
        let rest = scene.rest;
        let mut media_placed = false;
        let lerp = |a: f32, b: f32| a + (b - a) * rest;
        let clock_size = settings.clock_size as f32 * shrunk;
        // One anchor whatever the cards: notifications appear below it.
        let rest_clock_top = height * 0.2;
        // A clock wider than the screen shrinks; the date stays close to it.
        let rest_clock = placements
            .iter()
            .find(|placement| placement.name == "clock")
            .map_or(1., |placement| placement.scale);
        let rest_date_top = rest_clock_top + (clock_size * REST_CLOCK * rest_clock + 22.) * scale;
        // The invitation keeps one place under the date; cards follow it.
        let rest_hint =
            rest_date_top + (settings.text_size as f32 * REST_DATE + 7. + 24. + 19.) * scale;
        let rest_cards = rest_hint + (19. + 28.) * scale;
        let rest_media = rest_cards
            + match content.get("notifications") {
                Some(Content::Notices(lines)) => (notices_height(lines) + 12.) * scale,
                _ => 0.,
            };
        // The bottom row's controls, when they reach under the centred cards.
        let beside = panel.as_ref().map_or(0., |plan| plan.corner_width(self))
            + settings.layout.margin
            + 12.;
        let under_cards = (width - CARD_WIDTH * scale) / 2. < beside * scale;
        let in_form =
            |name: &str| auth_region.is_some_and(|region| region.widgets.iter().any(|w| w == name));
        for placement in placements {
            let mut bounds = placement.bounds;
            let scale = scale * placement.scale;
            let base = (scene.alpha, scene.offset);
            let mut grow = 1.;
            if rest > 0. && in_form(&placement.name) {
                match placement.name.as_str() {
                    // The clock and date grow and rise into the glance view.
                    "clock" | "date" => {
                        let centre = lerp(bounds.x + bounds.width / 2., width / 2.);
                        let top = if placement.name == "clock" {
                            rest_clock_top
                        } else {
                            rest_date_top
                        };
                        grow = lerp(
                            1.,
                            if placement.name == "clock" {
                                REST_CLOCK
                            } else {
                                REST_DATE
                            },
                        );
                        bounds = crate::layout::Rect {
                            x: centre - width * 0.45,
                            y: lerp(bounds.y, top),
                            width: width * 0.9,
                            height: bounds.height * grow,
                        };
                    }
                    "authentication" => {}
                    _ => scene.alpha *= form_presence(rest),
                }
            }
            // The media card sits on the bottom row, level with the corner
            // controls, in both views: only the clock and the form move.
            if glance_capable && placement.name == "media" {
                bounds.y = height - (settings.layout.margin + 20. + MEDIA_HEIGHT / 2.) * scale;
                // Above that row when the controls would reach under the card.
                if under_cards {
                    bounds.y -= (MEDIA_HEIGHT / 2. + 32.) * scale;
                }
                media_placed = true;
                // At rest, notifications go before it on a small screen.
                if rest_media > bounds.y - MEDIA_HEIGHT / 2. * scale {
                    scene.alpha *= form_presence(rest);
                }
            }
            if rest > 0. && placement.name == "notifications" {
                scene.alpha *= form_presence(rest);
            }
            match &content[&placement.name] {
                Content::Text {
                    lines,
                    size,
                    color,
                    weight,
                    icon,
                } => {
                    let mut text_bounds = bounds;
                    if let Some(icon) = icon {
                        let side = size * 1.2 * scale;
                        scene.icon(
                            *icon,
                            crate::layout::Rect {
                                x: if canopa_i18n::direction().is_rtl() {
                                    bounds.x + bounds.width - side
                                } else {
                                    bounds.x
                                },
                                y: bounds.y,
                                width: side,
                                height: side,
                            },
                            *color,
                        );
                        if !canopa_i18n::direction().is_rtl() {
                            text_bounds.x += side + 6. * scale;
                        }
                        text_bounds.width = (text_bounds.width - side - 6. * scale).max(1.);
                    }
                    // The layout control is already reachable from the panel's
                    // system chips or the fallback control rows; this widget
                    // only reports the active layout.
                    if placement.name == "clock" && lines.len() == 1 {
                        scene.clock(self, &lines[0], text_bounds, size * grow * scale, *color);
                    } else {
                        scene.lines(
                            lines,
                            text_bounds,
                            size * grow * scale,
                            (size + 7.) * grow * scale,
                            *color,
                            true,
                            if *weight == cosmic_text::Weight::LIGHT {
                                ::iced::font::Weight::Light
                            } else if *weight == cosmic_text::Weight::MEDIUM {
                                ::iced::font::Weight::Medium
                            } else {
                                ::iced::font::Weight::Normal
                            },
                        );
                    }
                }
                Content::Avatar => scene.avatar(self, bounds, settings),
                Content::Media(now) => scene.media_card(self, settings, now, bounds, scale),
                Content::Notices(lines) => scene.notice_card(self, settings, lines, bounds, scale),
                Content::Authentication => {
                    if let Some(panel) = &panel {
                        let base = scene.base;
                        if !panel.has_card() {
                            self.card.set(Card {
                                shown: None,
                                ..self.enter_step()
                            });
                        }
                        scene.alpha = base.0 * motion.stage_opacity;
                        scene.offset = (base.1.0, base.1.1 + motion.stage_rise * scale);
                        panel.populate(self, settings, &mut scene, bounds, scale, size);
                        (scene.alpha, scene.offset) = base;
                    } else {
                        let mut y = bounds.y;
                        if let Some(lines) = &label {
                            scene.lines(
                                lines,
                                crate::layout::Rect {
                                    y,
                                    height: label_height * scale,
                                    ..bounds
                                },
                                14. * scale,
                                21. * scale,
                                palette.text,
                                false,
                                ::iced::font::Weight::Normal,
                            );
                            y += label_height * scale;
                        }
                        if !self.hide_input {
                            scene.field(
                                self,
                                settings,
                                crate::layout::Rect {
                                    y,
                                    height: 52. * scale,
                                    ..bounds
                                },
                                scale,
                                &self.field_placeholder(),
                            );
                            y += 62. * scale;
                        }
                        for (index, hint) in hints.iter().enumerate() {
                            scene.label(
                                hint,
                                crate::layout::Rect {
                                    y: y + 20. * index as f32 * scale,
                                    height: 20. * scale,
                                    ..bounds
                                },
                                14. * scale,
                                if self.caps && index + 1 == hints.len() {
                                    palette.warning
                                } else if self.failed {
                                    palette.danger
                                } else {
                                    palette.muted
                                },
                                true,
                                ::iced::font::Weight::Normal,
                            );
                        }
                        y += 20. * hints.len().max(1) as f32 * scale + 8. * scale;
                        let controls: Vec<_> = self
                            .controls
                            .iter()
                            .cloned()
                            .chain(layout_control.iter().cloned())
                            .collect();
                        let gap = 10. * scale;
                        let width = (bounds.width - gap * (columns - 1) as f32) / columns as f32;
                        for row in controls.chunks(columns) {
                            for (index, control) in row.iter().enumerate() {
                                let column = if canopa_i18n::direction().is_rtl() {
                                    row.len() - 1 - index
                                } else {
                                    index
                                };
                                scene.button(
                                    self,
                                    settings,
                                    control,
                                    crate::layout::Rect {
                                        x: bounds.x + (width + gap) * column as f32,
                                        y,
                                        width,
                                        height: 34. * scale,
                                    },
                                    scale,
                                    false,
                                );
                            }
                            y += 42. * scale;
                        }
                    }
                }
            }
            (scene.alpha, scene.offset) = base;
        }
        if rest > 0. {
            let base = (scene.alpha, scene.offset);
            let glance = glance_presence(rest);
            scene.alpha *= glance;
            scene.offset.1 += (1. - glance) * 16. * scale;
            scene.wake_hint(self, settings, (width / 2., rest_hint), scale);
            let card = |top: f32, height: f32| crate::layout::Rect {
                x: (width - CARD_WIDTH * scale) / 2.,
                y: top,
                width: CARD_WIDTH * scale,
                height: height * scale,
            };
            if let Some(Content::Notices(lines)) = content.get("notifications") {
                let bounds = card(rest_cards, notices_height(lines));
                scene.notice_card(self, settings, lines, bounds, scale);
            }
            // Shown here only when the form's layout has no room for it.
            let room =
                height - (settings.layout.margin + if under_cards { 52. } else { 0. }) * scale;
            if let Some(Content::Media(now)) = content.get("media")
                && !media_placed
                && rest_media + MEDIA_HEIGHT * scale <= room
            {
                scene.media_card(self, settings, now, card(rest_media, MEDIA_HEIGHT), scale);
            }
            (scene.alpha, scene.offset) = base;
        }
        scene
    }
    /// Shorten text to fit a logical width, ending it with an ellipsis.
    pub(crate) fn ellipsize(&self, text: &str, size: f32, width: f32) -> String {
        if self.text_width(text, size) <= width {
            return text.to_owned();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
            if self.text_width(&candidate, size) <= width {
                return candidate;
            }
        }
        "…".into()
    }
    pub(crate) fn clear_response_images(&self) {
        self.assets.borrow_mut().clear_fields();
    }
    /// At work before it is known who signs in: there is nothing to answer.
    pub(crate) fn searching(&self) -> bool {
        self.busy && self.username.is_empty()
    }
    pub(crate) fn field_placeholder(&self) -> String {
        if self.busy
            && self.secret.is_empty()
            && !self
                .authentication_panel
                .as_ref()
                .is_some_and(|panel| panel.dialog)
        {
            // The instruction above the field says what is happening.
            String::new()
        } else if let Some(prompt) = &self.prompt {
            if prompt.echo {
                fl!("session-placeholder-type-response")
            } else {
                fl!("session-placeholder-enter-response")
            }
        } else if self.busy {
            fl!("session-verifying")
        } else {
            fl!("session-placeholder-authenticate")
        }
    }
    /// Native hosts call this after changing presentation state. Widget-only
    /// hover/press redraws keep their tree and image handles.
    pub fn changed(&self) {
        self.scene_revision
            .set(self.scene_revision.get().wrapping_add(1));
    }
    pub(crate) fn battery_text(&self) -> Option<String> {
        let battery = self.battery.as_ref().filter(|b| b.present)?;
        let level = canopa_i18n::format::percent(battery.percentage.clamp(0., 100.).round());
        Some(if battery.power_state.is_charging() {
            fl!("session-battery-charging", level = level)
        } else {
            level
        })
    }
    pub(crate) fn weather_text(&self) -> Option<String> {
        self.observed.borrow().weather.clone()
    }
    /// The time and date as last observed.
    pub(crate) fn clock_texts(&self) -> [(&'static str, String); 2] {
        let observed = self.observed.borrow();
        [
            ("clock", observed.clock.clone()),
            ("date", observed.date.clone()),
        ]
    }
    /// Observe passive data only from the host's clock/watch event, never from
    /// present(). An unchanged weather document does not invalidate the scene.
    pub fn tick(&self, settings: &Settings) -> bool {
        let next = Observed::read(settings);
        let mut previous = self.observed.borrow_mut();
        if *previous == next {
            return false;
        }
        *previous = next;
        self.changed();
        true
    }
    pub(crate) fn visual_revision(&self) -> VisualRevision {
        self.observe_motion();
        (
            self.scene_revision.get(),
            self.secret.revision(),
            self.secret.anchor(),
            self.secret.cursor(),
            self.revealed(),
            self.focused(),
            self.motion.revision(),
        )
    }
    fn layout_control(&self) -> Option<Control> {
        self.offers_layout().then(|| {
            let mut control = Control::new(
                crate::input::LAYOUT_CONTROL,
                fl!("session-keyboard-control", layout = self.layout.as_str()),
            );
            control.enabled = self.layout_ready();
            control
        })
    }

    /// The window a dialog needs for its current content, in the compositor's
    /// logical pixels. `room` is the height the compositor says there is, if it
    /// does (see `dialog_limit`). A long request scrolls inside a bounded window.
    pub fn dialog_size(&self, settings: &Settings, room: Option<u32>) -> (u32, u32) {
        let scale = settings.text_scale();
        let limit = room.map_or(SAFE_HEIGHT, |room| dialog_limit(room) as f32);
        let maximum = (limit / scale).clamp(DIALOG_MIN_HEIGHT as f32, DIALOG_MAX_HEIGHT as f32);
        let layout_control = self.layout_control();
        let height = self.authentication_panel.as_ref().map_or(maximum, |panel| {
            panel
                .plan(
                    self,
                    layout_control.as_ref(),
                    false,
                    false,
                    false,
                    false,
                    true,
                    maximum,
                    false,
                )
                .natural_dialog_height()
        });
        let height = height.clamp(DIALOG_MIN_HEIGHT as f32, maximum);
        let scaled = |length: f32| (length * scale).ceil() as u32;
        (scaled(DIALOG_WIDTH as f32), scaled(height))
    }

    fn authentication_hints(&self) -> Vec<String> {
        let mut hints = Vec::new();
        if self.hide_input
            && let Some(prompt) = &self.prompt
        {
            hints.extend(wrap(&prompt.text, 56, 8));
        }
        if !self.message.is_empty() {
            hints.extend(wrap(&self.message, 56, 8));
        }
        if self.caps {
            hints.push(fl!("session-caps-lock-on"));
        }
        if hints.is_empty() {
            hints.push(if self.busy {
                fl!("session-hint-follow-instructions")
            } else if self.prompt.is_some() && self.controls.is_empty() {
                fl!("session-hint-press-enter")
            } else {
                fl!("session-hint-escape-cancels")
            });
        }
        hints
    }
    /// The clock's digits, and its day period ("PM") at a smaller size.
    fn clock_parts(text: &str) -> Vec<(&str, bool)> {
        // ICU separates the day period with a narrow no-break space.
        let parts: Vec<_> = text
            .split(char::is_whitespace)
            .filter(|part| !part.is_empty())
            .map(|part| {
                let period =
                    !part.chars().any(|c| c.is_numeric()) && part.chars().any(char::is_alphabetic);
                (part, period)
            })
            .collect();
        if parts.iter().any(|(_, period)| *period) && parts.iter().any(|(_, period)| !period) {
            parts
        } else {
            vec![(text, false)]
        }
    }

    fn clock_width(&self, text: &str, size: f32, clock: bool) -> f32 {
        if !clock {
            return self.text_width(text, size);
        }
        let parts = Self::clock_parts(text);
        let gap = size * 0.1;
        parts
            .iter()
            .map(|(part, period)| self.text_width(part, if *period { size * 0.34 } else { size }))
            .sum::<f32>()
            + gap * parts.len().saturating_sub(1) as f32
    }

    pub(crate) fn text_width(&self, text: &str, size: f32) -> f32 {
        self.text_renderer.borrow_mut().width(text, size)
    }
    fn text(
        &self,
        image: &mut RgbImage,
        text: &str,
        position: (f32, f32),
        size: f32,
        max_width: f32,
        color: Rgb,
    ) {
        let text = zeroize::Zeroizing::new(
            text.chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect::<String>(),
        );
        self.text_renderer
            .borrow_mut()
            .draw(image, &text, position, size, max_width, color, None);
    }
}

/// How much larger the clock and date are while a lock screen rests.
const REST_CLOCK: f32 = 2.;
/// The bottom row that a card or form may have to leave to the corner controls.
const CORNERS: f32 = 52.;
const REST_DATE: f32 = 1.2;
/// A dialog enlarged by the text scale still fits a small screen.
const SAFE_HEIGHT: f32 = 700.;
/// The tallest a dialog gets in the height the compositor says there is, which
/// leaves room for its frame.
pub fn dialog_limit(room: u32) -> u32 {
    room.saturating_sub(32)
}
/// The notification card's height while a lock screen rests.
fn notices_height(lines: &[String]) -> f32 {
    54. + 22. * notice_rows(lines).len() as f32
}
/// The passive cards' width, and the media card's height.
const CARD_WIDTH: f32 = 420.;
const MEDIA_HEIGHT: f32 = 56.;

/// The rows a notification card shows. When the lock-screen policy hides
/// what every entry says, the entries collapse into one row of applications.
pub(crate) fn notice_rows(lines: &[String]) -> Vec<String> {
    let entries: Vec<(&str, &str)> = lines
        .iter()
        .filter_map(|line| line.split_once(" — "))
        .collect();
    if entries.len() < 2 || entries.iter().any(|(_, text)| *text != entries[0].1) {
        return lines.to_vec();
    }
    let mut apps: Vec<&str> = Vec::new();
    for (app, _) in &entries {
        if !apps.contains(app) {
            apps.push(app);
        }
    }
    let mut row = apps.join(", ");
    for more in lines.iter().filter(|line| !line.contains(" — ")) {
        row.push_str(" · ");
        row.push_str(more);
    }
    vec![row]
}

/// How present the form is as a lock screen rests (0 to 1 rest), and how
/// present the glance view is: each has mostly given way before the other shows.
pub(crate) fn form_presence(rest: f32) -> f32 {
    (1. - rest / 0.5).clamp(0., 1.)
}
pub(crate) fn glance_presence(rest: f32) -> f32 {
    ((rest - 0.45) / 0.55).clamp(0., 1.)
}

enum Content {
    Media(NowPlaying),
    /// Notify's lines, at most four.
    Notices(Vec<String>),
    Text {
        lines: Vec<String>,
        size: f32,
        color: Rgb,
        weight: cosmic_text::Weight,
        /// A glyph before a one-line passive status.
        icon: Option<Emblem>,
    },
    Avatar,
    Authentication,
}
fn wrap(text: &str, columns: usize, maximum: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let chars: Vec<_> = line.chars().filter(|c| !c.is_control()).collect();
        let mut remaining = chars.as_slice();
        while !remaining.is_empty() {
            let limit = remaining.len().min(columns);
            let end = if limit < remaining.len() {
                remaining[..=limit]
                    .iter()
                    .rposition(|c| c.is_whitespace())
                    .filter(|&position| position > 0)
                    // Long identifiers break after a separator, not mid-word.
                    .or_else(|| {
                        remaining[..limit]
                            .iter()
                            .rposition(|c| matches!(c, '.' | '/' | '-' | '_'))
                            .filter(|&position| position > limit / 2)
                            .map(|position| position + 1)
                    })
                    .unwrap_or(limit)
            } else {
                limit
            };
            lines.push(remaining[..end].iter().collect());
            if lines.len() == maximum {
                return lines;
            }
            remaining = &remaining[end..];
            let start = remaining
                .iter()
                .position(|c| !c.is_whitespace())
                .unwrap_or(remaining.len());
            remaining = &remaining[start..];
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Wrap request text before paging so each displayed line is part of one page.
pub fn request_lines(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    wrap(text, 54, usize::MAX)
}

/// Keep the summary short enough for the credentials and actions to remain full size.
pub fn request_summary(text: &str) -> Vec<String> {
    let mut lines = request_lines(text);
    if lines.len() > 2 {
        lines.truncate(2);
        lines[1].push('…');
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_notifications_collapse_into_one_row_of_applications() {
        let hidden = [
            "Calendar — New notification",
            "Messages — New notification",
            "+2 more",
        ]
        .map(String::from);
        assert_eq!(
            notice_rows(&hidden),
            vec!["Calendar, Messages · +2 more".to_owned()]
        );
        let shown = ["Calendar — Review at 3", "Messages — New notification"].map(String::from);
        assert_eq!(notice_rows(&shown), shown.to_vec());
    }

    #[test]
    fn lock_matches_a_desktop_showing_the_embedded_wallpaper() {
        let mut settings = Settings::parse(
            &kdl::KdlDocument::new(),
            Default::default(),
            None,
            canopa_config::Component::Lockscreen,
        )
        .unwrap();
        let backdrop = SessionView::prepare_background(&settings, "DP-1", 320, 200).unwrap();
        assert_eq!(
            backdrop,
            raster::backdrop(&settings.appearance, 320, 200).unwrap()
        );

        settings.built_in_wallpaper.insert("DP-1".into());
        let wallpaper = SessionView::prepare_background(&settings, "DP-1", 320, 200).unwrap();
        assert_ne!(wallpaper, backdrop);
        let other = SessionView::prepare_background(&settings, "HDMI-A-1", 320, 200).unwrap();
        assert_eq!(other, backdrop);
    }

    #[test]
    fn tab_goes_through_the_field_and_what_can_be_pressed_and_typing_returns() {
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .unwrap()
        .0;
        let mut view = SessionView::preview(&settings, "alex".into()).unwrap();
        let mut waiting = Control::new(1, "Continue");
        waiting.enabled = false;
        view.controls = vec![waiting, Control::new(2, "Cancel")];
        assert_eq!(view.focus_key(Keysym::Return), FocusKey::Other);
        let mut stops = Vec::new();
        for _ in 0..3 {
            assert_eq!(view.focus_key(Keysym::Tab), FocusKey::Moved);
            stops.push(view.focused());
        }
        assert_eq!(stops, [Some(crate::input::REVEAL_CONTROL), Some(2), None]);
        view.focus_key(Keysym::ISO_Left_Tab);
        assert_eq!(view.focus_key(Keysym::Return), FocusKey::Press(2));
        assert_eq!(view.focus_key(Keysym::a), FocusKey::Other);
        assert_eq!(view.focused(), None);
        // While a response is checked, the session's controls wait.
        view.controls
            .push(Control::new(3, "Power").with_kind(ControlKind::Power));
        assert!(view.focus_stops().any(|stop| stop == Some(3)));
        view.busy = true;
        assert!(!view.focus_stops().any(|stop| stop == Some(3)));
        view.busy = false;
        view.controls.pop();
        // Without a field the arrows move, from the control the surface marks.
        view.hide_input = true;
        view.controls[0].enabled = true;
        view.controls[1].selected = true;
        assert_eq!(view.focused(), Some(2));
        view.focus_key(Keysym::Left);
        assert_eq!(view.focus_key(Keysym::space), FocusKey::Press(1));
    }
    #[test]
    fn a_step_with_a_card_takes_over_the_previous_card() {
        use crate::layout::Rect;
        use std::time::{Duration, Instant};
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .unwrap()
        .0;
        let view = SessionView::new(&settings, "Alice".into()).unwrap();
        let screen = ::iced::Size::new(1280., 800.);
        let card = |height| Rect {
            x: 430.,
            y: 200.,
            width: 420.,
            height,
        };
        let start = Instant::now();
        let at = |ms| {
            view.motion
                .set_clock(Some(start + Duration::from_millis(ms)))
        };
        at(0);
        view.motion.enable();
        view.motion.observe(1, false, false);
        let (first, before) = view.carry_card(card(200.), screen, 1.);
        assert_eq!((first.height, before), (200., None));
        at(1000);
        view.motion.observe(2, false, false);
        let (next, contents) = view.carry_card(card(400.), screen, 1.);
        assert_eq!(next.height, 200.);
        assert!(contents.is_some_and(|shown| shown > 0. && shown < 1.));
        at(2000);
        let (next, contents) = view.carry_card(card(400.), screen, 1.);
        assert_eq!((next.height, contents), (400., Some(1.)));
    }
    #[test]
    fn unchanged_identity_refreshes_preserve_the_scene_revision() {
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .unwrap()
        .0;
        let mut view = SessionView::new(&settings, "Alice".into()).unwrap();
        view.set_avatar_initials(Some("Alice".into()));
        let revision = view.visual_revision();
        view.set_avatar_initials(Some("Al".into()));
        view.set_user_avatar(None);
        assert_eq!(view.visual_revision(), revision);
        let avatar =
            std::sync::Arc::new(image::RgbaImage::from_pixel(64, 64, image::Rgba([255; 4])));
        view.set_user_avatar(Some(avatar.clone()));
        let revision = view.visual_revision();
        view.set_user_avatar(Some(avatar));
        assert_eq!(view.visual_revision(), revision);
        view.set_user_avatar(None);
        assert_ne!(view.visual_revision(), revision);
    }

    #[test]
    fn response_placeholder_tracks_prompt_and_authentication_state() {
        let _english = crate::i18n::english();
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .unwrap()
        .0;
        let mut view = SessionView::new(&settings, "Alice".into()).unwrap();
        assert_eq!(
            view.field_placeholder(),
            fl!("session-placeholder-authenticate")
        );
        // While checking, the instruction above a full-screen field says so.
        view.busy = true;
        assert_eq!(view.field_placeholder(), "");
        view.prompt = Some(Prompt {
            id: 1,
            text: "Password".into(),
            echo: false,
        });
        assert_eq!(
            view.field_placeholder(),
            "",
            "a submitted response is being checked"
        );
        view.busy = false;
        assert_eq!(
            view.field_placeholder(),
            fl!("session-placeholder-enter-response")
        );
        view.prompt.as_mut().unwrap().echo = true;
        assert_eq!(
            view.field_placeholder(),
            fl!("session-placeholder-type-response")
        );
    }

    #[test]
    fn monitor_visibility_hides_passive_content_and_keeps_authentication() {
        use canopa_config::Component;
        let nodes = r#"
widgets "username"
layout {
    top-left "username"
    bottom-center "authentication"
}
output "DP-1" { hide-widgets "username"; }
"#;
        let settings = Settings::parse(
            &nodes.parse().unwrap(),
            Default::default(),
            None,
            Component::Lockscreen,
        )
        .unwrap();
        let view = SessionView::preview(&settings, "Sample user".into()).unwrap();
        let visible = view.render(&settings, "eDP-1", 640, 400).unwrap();
        let hidden = view.render(&settings, "DP-1", 640, 400).unwrap();
        let background = SessionView::prepare_background(&settings, "DP-1", 640, 400).unwrap();
        assert!(
            visible
                .enumerate_pixels()
                .any(|(x, y, pixel)| y < 100 && pixel != background.get_pixel(x, y))
        );
        assert!(
            hidden
                .enumerate_pixels()
                .all(|(x, y, pixel)| y >= 100 || pixel == background.get_pixel(x, y))
        );
        assert!(
            hidden
                .enumerate_pixels()
                .any(|(x, y, pixel)| y > 250 && pixel != background.get_pixel(x, y))
        );
        assert!(
            Settings::parse(
                &nodes
                    .replace(
                        "hide-widgets \"username\"",
                        "hide-widgets \"authentication\""
                    )
                    .parse()
                    .unwrap(),
                Default::default(),
                None,
                Component::Lockscreen
            )
            .is_err()
        );
    }

    #[test]
    fn right_to_left_mirrors_panel_rows_and_back_buttons() {
        if !canopa_i18n::isolated_test!() {
            return;
        }
        let settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Greeter,
        )
        .unwrap()
        .0;
        let mut view = SessionView::new(&settings, "Alice".into()).unwrap();
        view.hide_input = true;
        view.authentication_panel = Some(AuthenticationPanel {
            height_reserve: 0.,
            heading: "Choose".into(),
            subtitle: String::new(),
            emblem: Emblem::Accounts,
            dialog: false,
            choices: &[],
            utilities: &[],
            disclosure: None,
            list_actions: true,
            checked_control: None,
            choice_details: Default::default(),
            requester: None,
            account: None,
            confirm_identity: false,
            facts: Vec::new(),
            question: None,
        });
        view.controls = vec![
            Control::new(1, "Alice"),
            Control::new(2, "Back").with_kind(ControlKind::Back),
        ];
        let hits = |view: &SessionView| {
            view.render_with_hits(&settings, RgbImage::new(1280, 800))
                .unwrap()
                .1
        };
        let ltr = hits(&view);
        let rtl = {
            let _rtl = crate::i18n::Selected::new("en", true);
            hits(&view)
        };
        let find = |hits: &[(usize, crate::layout::Rect)], id| {
            hits.iter().find(|(hit, _)| *hit == id).unwrap().1
        };
        let (row, back) = (find(&ltr, 1), find(&ltr, 2));
        let (mirrored_row, mirrored_back) = (find(&rtl, 1), find(&rtl, 2));
        assert_eq!(row.x, mirrored_row.x, "full-width rows keep their place");
        assert!(back.width < row.width);
        // The narrow back button moves from the start on the left to the right.
        assert!((back.x - row.x).abs() < 1.);
        let end = |rect: crate::layout::Rect| rect.x + rect.width;
        assert!((end(mirrored_back) - end(mirrored_row)).abs() < 1.);
    }

    #[test]
    fn consumer_avatars_are_circular_blend_alpha_and_return_to_initials_or_static_fallback() {
        let mut settings = Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .unwrap()
        .0;
        settings.widgets = vec!["avatar".into()];
        settings.layout.regions = vec![crate::layout::Region {
            anchor: crate::layout::Anchor::Center,
            widgets: vec!["avatar".into()],
            row: false,
            x: 0.,
            y: 0.,
        }];
        let mut view = SessionView::new(&settings, "Alice".into()).unwrap();
        let render = |view: &SessionView| {
            view.render_over(
                &settings,
                RgbImage::from_pixel(1280, 800, image::Rgb([0, 0, 255])),
            )
            .unwrap()
        };
        let empty = render(&view);
        view.set_avatar_initials(Some("AE".into()));
        let initials = render(&view);
        assert_ne!(empty, initials);
        view.set_user_avatar(Some(std::sync::Arc::new(image::RgbaImage::from_pixel(
            128,
            128,
            image::Rgba([255, 0, 0, 128]),
        ))));
        let avatar = render(&view);
        assert!(
            avatar.pixels().filter(|p| p.0 == [128, 0, 127]).count() > 3000,
            "center: {:?}",
            avatar.get_pixel(640, 400)
        );
        assert_eq!(avatar.get_pixel(608, 368).0, [0, 0, 255]);
        view.set_user_avatar(None);
        assert_eq!(render(&view), initials);
        view.avatar = Some(image::RgbaImage::from_pixel(
            64,
            64,
            image::Rgba([0, 255, 0, 255]),
        ));
        assert!(
            render(&view)
                .pixels()
                .filter(|p| p.0 == [0, 255, 0])
                .count()
                > 3000
        );
        view.avatar = None;
        view.set_avatar_initials(None);
        assert_eq!(render(&view), empty);
    }
}
