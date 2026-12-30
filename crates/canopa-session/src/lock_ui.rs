use canopa_session_ui::view::{AuthenticationPanel, Control, ControlKind, Emblem};
pub use canopa_session_ui::view::{Prompt, SessionView as LockUi};

pub const UNLOCK: usize = usize::MAX - 4;
pub(crate) const CHANGE_PASSWORD: usize = usize::MAX - 2;
pub(crate) const CANCEL_CHANGE: usize = usize::MAX - 3;
pub(crate) const STEP_BACK: usize = usize::MAX - 7;

pub fn configure(ui: &mut LockUi) {
    ui.authentication_panel = Some(AuthenticationPanel {
        // The login screen's, so the clock and identity sit at the same place.
        height_reserve: 420.,
        heading: fl!("lock-heading"),
        subtitle: fl!("lock-subtitle"),
        emblem: Emblem::Lock,
        dialog: false,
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
    });
}

/// Keep a question other than the password's in view while it is answered.
pub fn ask(ui: &mut LockUi, prompt: &Prompt) {
    if let Some(panel) = &mut ui.authentication_panel {
        panel.heading = fl!("lock-heading");
        panel.subtitle = fl!("lock-subtitle");
        panel.question = (!prompt.is_password()).then(|| prompt.question().to_owned());
    }
}

/// Why the last password was not accepted.
pub fn refused() -> String {
    fl!("lock-failed")
}

/// Ask before running the password stack: an expired password can be changed,
/// or left as it is with the screen locked.
pub fn password_expired(ui: &mut LockUi, id: u64) {
    ui.busy = false;
    ui.secret.clear();
    ui.hide_input = true;
    ui.prompt = Some(Prompt {
        id,
        text: String::new(),
        echo: false,
    });
    if let Some(panel) = &mut ui.authentication_panel {
        panel.heading = fl!("lock-password-change-required");
        panel.subtitle.clear();
        panel.question = None;
    }
    ui.message = fl!("lock-password-expired");
    ui.controls = vec![
        Control::new(CANCEL_CHANGE, fl!("lock-cancel")),
        Control::new(CHANGE_PASSWORD, fl!("lock-change-password")),
    ];
    ui.set_focus(Some(CHANGE_PASSWORD));
    update_actions(ui, false);
}

/// Forget how the last attempt ended. What PAM says about the current one, such
/// as to touch a fingerprint reader, stays.
pub(crate) fn forget_attempt(ui: &mut LockUi) {
    if ui.failed || ui.message == fl!("lock-cancelled") {
        ui.failed = false;
        ui.message.clear();
    }
}

/// Leave the form for someone who comes back as it first appears: the field
/// masked and focused, without an earlier attempt's error. A layout that
/// `rests` shows its clock alone meanwhile.
pub(crate) fn rest(ui: &mut LockUi, rests: bool) {
    forget_attempt(ui);
    ui.mask_response();
    ui.set_focus(None);
    ui.resting = rests;
}

/// Back to the password, as Escape does.
fn step_back() -> Control {
    Control::new(STEP_BACK, fl!("lock-cancel")).with_kind(ControlKind::Cancel)
}

/// Offer what the current step allows. Of the questions after the first
/// (`later`), any but the password's leads to another or to the desktop.
pub fn update_actions(ui: &mut LockUi, later: bool) {
    ui.layout_unavailable = ui.hide_input;
    ui.controls
        .retain(|control| ![UNLOCK, STEP_BACK].contains(&control.id));
    ui.primary_control = if ui.hide_input {
        Some(CHANGE_PASSWORD)
    } else if ui.prompt.is_some() {
        let question =
            (ui.authentication_panel.as_ref()).is_some_and(|panel| panel.question.is_some());
        let label = if later && question {
            fl!("lock-continue")
        } else {
            fl!("lock-unlock")
        };
        ui.controls.push(Control::new(UNLOCK, label));
        if later {
            ui.controls.push(step_back());
        }
        Some(UNLOCK)
    } else {
        if ui.slow() {
            ui.controls.push(step_back());
        }
        None
    };
}

/// Show who is locked: their picture when they have one, else their initials.
/// The picture is the configured `avatar`, the account's AccountsService icon or
/// `~/.face`; each is read through the bounded image loader.
pub fn identify(ui: &mut LockUi, login: &str) {
    ui.set_avatar_initials(
        Some(canopa_session_ui::view::initials(&ui.username)).filter(|s| !s.is_empty()),
    );
    if ui.has_configured_avatar() {
        return;
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let candidates = [
        (!login.is_empty() && !login.contains('/'))
            .then(|| std::path::Path::new("/var/lib/AccountsService/icons").join(login)),
        home.map(|home| home.join(".face")),
    ];
    if let Some(image) = candidates
        .into_iter()
        .flatten()
        .filter(|path| path.is_file())
        .find_map(|path| canopa_session_ui::background::load(&path).ok())
    {
        ui.set_user_avatar(Some(std::sync::Arc::new(image::imageops::thumbnail(
            &image, 256, 256,
        ))));
    }
}
