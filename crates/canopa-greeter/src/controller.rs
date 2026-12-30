use crate::{
    accounts::{self, Account},
    config::{Config, valid_user},
    protocol::{Command, Event, Kind},
};
use anyhow::Result;
use canopa_session_ui::view::{
    AuthenticationPanel, Control, ControlKind, Emblem, Prompt, SessionView,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    User,
    Waiting,
    Prompt,
    Canceling,
    Starting,
    Failed,
    Done,
    Fatal,
}
const FIRST_OPTION: usize = 100;
const CLOSE_CHOOSER: usize = 30;
/// A response left in the field after the login timeout is forgotten this long
/// after the last key.
const RESPONSE_KEPT: Duration = Duration::from_secs(30);
/// Letters typed later than this start another search.
const SEARCH_PAUSE: Duration = Duration::from_secs(1);
/// Shows the username field in place of the account list.
pub const ENTER_USERNAME: usize = 5;
/// Leaves a check that takes long, as Escape does.
pub const CANCEL_CHECK: usize = 6;
/// Account rows on the sign-in screen: this plus the account's index.
pub const FIRST_ACCOUNT: usize = 1000;
/// Other accounts under the field switch to that account directly.
pub const SWITCH_ACCOUNT: usize = 2000;
/// Other accounts are offered under the field when there are at most this many
/// accounts; with more, the account link opens the full list.
const OFFERED_ACCOUNTS: usize = 3;

#[derive(Clone, Copy)]
pub enum Choice {
    Account,
    Desktop,
}

struct Chooser {
    kind: Choice,
    // Keep the displayed choices tied to their IDs across live catalog updates.
    options: Vec<ChoiceOption>,
    selected: usize,
    current: Option<usize>,
}

struct ChoiceOption {
    key: String,
    title: String,
    detail: Option<String>,
}

pub struct Controller {
    pub ui: SessionView,
    pub phase: Phase,
    pub session: usize,
    pub user: String,
    pub generation: u64,
    started: Instant,
    retry_after: Instant,
    sessions: Vec<crate::config::Session>,
    auth_session: Option<crate::config::Session>,
    pub preferences: crate::preferences::Preferences,
    pub power_menu: crate::power::Menu,
    /// Keyboard focus in the power options starts on Back, so opening them
    /// and pressing Enter never shuts the computer down.
    pub power_focus_back: bool,
    pub power_capabilities: crate::power::Capabilities,
    chooser: Option<Chooser>,
    session_edited: bool,
    accounts: Vec<Account>,
    /// Pictures looked for so far, by username; `None` for an account without one.
    pub pictures: HashMap<String, Option<Arc<image::RgbaImage>>>,
    user_edited: bool,
    /// A username is being typed, so the field shows instead of the chosen account.
    typing: bool,
    /// The field is offered before PAM asks anything: what is typed answers
    /// its first question.
    early: bool,
    /// The last secret prompt, kept so a failed attempt leaves its field open;
    /// a response typed there is sent when the restarted attempt asks again.
    secret_prompt: Option<String>,
    carry: bool,
    said: canopa_session_ui::conversation::Said,
    /// When the field last changed.
    typed: Instant,
    /// The startup selection is the remembered last user, or the only one, not
    /// yet signed in as.
    remembered: bool,
    /// The current attempt started by itself and nobody has touched it yet.
    automatic: bool,
    /// Something was answered in this attempt.
    answered: bool,
    /// The accounts of this computer are still being looked for.
    discovering: bool,
    /// What was typed to find a choice, and when.
    search: (String, Instant),
    /// The account left for the username field, to come back to.
    left: String,
    /// What the attempt asks for when it is not the password.
    question: Option<String>,
    /// A submission waiting for the delay after a failure to pass.
    held: bool,
    /// The power options or the account list interrupted a sign-in, which going
    /// back resumes.
    resume: bool,
    /// Open the power menu once the current attempt's cancellation completes.
    power_after_cancel: bool,
    /// Where to go once the attempt is cancelled.
    switch_after_cancel: Option<Switch>,
}
/// Where the password step can be left for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Account(usize),
    /// An empty username field.
    Username,
    /// Every account.
    List,
}
/// The next of `count` choices after `selected` with one of its `names`, or a
/// word in them, that starts with `text`. More than one letter keeps the
/// selected choice while it still matches.
fn find<'a>(
    text: &str,
    selected: usize,
    count: usize,
    names: impl Fn(usize) -> [Option<&'a str>; 2],
) -> Option<usize> {
    let text = text.to_lowercase();
    if text.trim().is_empty() {
        return None;
    }
    let first = usize::from(text.chars().count() == 1);
    (first..first + count)
        .map(|step| (selected + step) % count)
        .find(|index| {
            names(*index)
                .into_iter()
                .flatten()
                .flat_map(|name| std::iter::once(name).chain(name.split_whitespace()))
                .any(|word| word.to_lowercase().starts_with(&text))
        })
}
impl Controller {
    pub fn new(config: &Config) -> Result<Self> {
        let user = if config.default_user.is_empty() {
            config.users.first().cloned().unwrap_or_default()
        } else {
            config.default_user.clone()
        };
        let mut ui = SessionView::new(&config.view, user.clone())?;
        ui.authentication_panel = Some(AuthenticationPanel {
            height_reserve: 420.,
            heading: fl!("greeter-sign-in"),
            subtitle: String::new(),
            emblem: Emblem::Canopa,
            dialog: false,
            choices: &[(1, Emblem::Accounts), (2, Emblem::Cycle)],
            utilities: &[20, 23, CLOSE_CHOOSER],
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
        let mut this = Self {
            ui,
            phase: Phase::User,
            session: 0,
            user,
            generation: 0,
            started: Instant::now(),
            retry_after: Instant::now(),
            sessions: config.sessions.clone(),
            auth_session: None,
            preferences: Default::default(),
            power_menu: Default::default(),
            power_focus_back: true,
            power_capabilities: Default::default(),
            chooser: None,
            session_edited: false,
            accounts: accounts::merge(&config.users, Vec::new()),
            user_edited: false,
            typing: false,
            early: false,
            secret_prompt: None,
            carry: false,
            said: Default::default(),
            typed: Instant::now(),
            // The only account, unless there may be more to discover.
            remembered: config.default_user.is_empty()
                && !config.discover_users
                && config.users.len() == 1,
            automatic: false,
            answered: false,
            discovering: config.discover_users,
            search: (String::new(), Instant::now()),
            left: String::new(),
            question: None,
            pictures: HashMap::new(),
            held: false,
            resume: false,
            power_after_cancel: false,
            switch_after_cancel: None,
        };
        this.choose_user(&if config.sessions.is_empty() {
            fl!("greeter-no-sessions-help")
        } else {
            String::new()
        });
        this.refresh(config);
        Ok(this)
    }
    pub fn apply_preferences(
        &mut self,
        config: &Config,
        preferences: crate::preferences::Preferences,
    ) {
        self.preferences = preferences;
        if config.default_user.is_empty()
            && let Some(user) = &self.preferences.last_user
        {
            self.user = user.clone();
            self.choose_user("");
            self.remembered = true;
        }
        self.recall_session();
        self.refresh(config);
    }
    fn recall_session(&mut self) {
        self.session = self
            .preferences
            .sessions
            .get(&self.user)
            .and_then(|id| self.sessions.iter().position(|s| &s.id == id))
            .unwrap_or(0);
    }
    pub fn apply_sessions(&mut self, sessions: Vec<crate::config::Session>) -> Option<Command> {
        if matches!(self.phase, Phase::Starting | Phase::Done) {
            return None;
        }
        let selected = self.sessions.get(self.session).map(|s| s.id.clone());
        let same = self.auth_session.as_ref().is_none_or(|active| {
            sessions.iter().any(|session| {
                session.id == active.id
                    && session.label == active.label
                    && session.argv == active.argv
                    && session.env == active.env
                    && session.desktop_file == active.desktop_file
            })
        });
        self.sessions = sessions;
        self.session = selected
            .and_then(|id| self.sessions.iter().position(|s| s.id == id))
            .unwrap_or(0);
        if !same && matches!(self.phase, Phase::Waiting | Phase::Prompt) {
            self.cancel()
        } else {
            None
        }
    }
    pub fn power_action(&mut self, id: usize) -> Option<crate::power::Action> {
        use crate::power::{Action, Menu};
        match (id, self.power_menu) {
            (20, Menu::Closed) if matches!(self.phase, Phase::User | Phase::Failed) => {
                let action = Action::ALL
                    .into_iter()
                    .find(|action| self.power_capabilities.allows(*action))?;
                if self.phase == Phase::User {
                    self.user = self.ui.secret.text().to_owned();
                }
                self.resume = self.phase == Phase::Failed;
                self.held = false;
                self.ui.secret.clear();
                self.power_menu = Menu::Choose(action);
                self.power_focus_back = true;
            }
            (21 | 22 | 26, Menu::Choose(_)) => {
                let action = match id {
                    21 => Action::Shutdown,
                    22 => Action::Restart,
                    _ => Action::Suspend,
                };
                if !self.power_capabilities.allows(action) {
                    return None;
                }
                if !(self.power_capabilities.sessions && action.ends_sessions()) {
                    // Nobody has work to lose, and this is already the second step.
                    self.power_menu = Menu::Pending(action);
                    return Some(action);
                }
                self.power_menu = Menu::Confirm(action);
                self.power_focus_back = true;
            }
            (24, Menu::Confirm(action)) if self.power_capabilities.allows(action) => {
                self.power_menu = Menu::Pending(action);
                return Some(action);
            }
            // Cancelling the confirmation steps back to the power options.
            (25, Menu::Confirm(action)) => {
                self.power_menu = Menu::Choose(action);
                self.power_focus_back = false;
            }
            (23, Menu::Choose(_) | Menu::Confirm(_)) => {
                self.power_menu = Menu::Closed;
                self.ask_username("", self.typing);
            }
            _ => {}
        }
        None
    }
    /// After a suspend, continues the sign-in that the power options interrupted.
    pub fn power_finished(&mut self, success: bool) -> Option<Command> {
        use crate::power::{Action, Menu};
        let Menu::Pending(action) = self.power_menu else {
            return None;
        };
        self.power_menu = Menu::Closed;
        let resumes = success && action == Action::Suspend;
        self.choose_user(&match action {
            _ if !success => action.failed(),
            // The next person to look is back at the computer.
            Action::Suspend => String::new(),
            _ => action.pending(),
        });
        self.resume &= resumes;
        self.resume()
    }
    fn choose_user(&mut self, message: &str) {
        self.ask_username(message, false);
    }
    /// Show the account list, or with `typing` the field for a username.
    fn ask_username(&mut self, message: &str, typing: bool) {
        self.phase = Phase::User;
        self.held = false;
        self.question = None;
        self.ui.set_focus(None);
        self.typing = typing;
        self.ui.secret.clear();
        self.ui.secret.push(&self.user);
        self.ui.prompt = Some(Prompt {
            id: 0,
            text: fl!("greeter-username-prompt"),
            echo: true,
        });
        self.ui.busy = false;
        self.ui.failed = false;
        self.ui.message = message.into();
        if self.awaits_accounts() {
            self.ui.prompt = None;
            self.ui.busy = true;
            if message.is_empty() {
                self.ui.message = fl!("greeter-looking-for-accounts");
            }
        }
    }
    /// Until it is known who can sign in there is nobody to choose, and no
    /// username field: a password typed there too early would show.
    fn awaits_accounts(&self) -> bool {
        self.discovering
            && self.phase == Phase::User
            && !self.typing
            && self.user.is_empty()
            && self.accounts.is_empty()
    }
    pub fn refresh(&mut self, config: &Config) {
        self.rebuild(config);
        let mut controls = std::mem::take(&mut self.ui.controls);
        for control in &mut controls {
            control.picture = self
                .listed(control.id)
                .and_then(|account| self.pictures.get(&account.username)?.clone());
        }
        self.ui.controls = controls;
    }
    /// The account a row or shortcut stands for.
    fn listed(&self, control: usize) -> Option<&Account> {
        let first = match &self.chooser {
            Some(chooser) if matches!(chooser.kind, Choice::Account) => FIRST_OPTION,
            Some(_) => return None,
            None if control >= SWITCH_ACCOUNT => SWITCH_ACCOUNT,
            None => FIRST_ACCOUNT,
        };
        self.accounts.get(control.checked_sub(first)?)
    }
    /// A listed account whose picture was not looked for yet, and where it can be.
    pub fn missing_picture(&self, config: &Config) -> Option<(String, Vec<std::path::PathBuf>)> {
        let account = self
            .ui
            .controls
            .iter()
            .filter_map(|control| self.listed(control.id))
            .find(|account| !self.pictures.contains_key(&account.username))?;
        let icon = account.icon_file.as_deref();
        Some((
            account.username.clone(),
            config.avatars.paths(&account.username, icon),
        ))
    }
    fn rebuild(&mut self, config: &Config) {
        use crate::power::{Action, Menu};
        self.ui.interaction_epoch = (self.generation, 0);
        self.ui.hide_input = self.power_menu != Menu::Closed || self.chooser.is_some();
        self.ui.primary_control = (!self.ui.hide_input && !self.ui.busy).then_some(3);
        self.ui.accepts_empty = self.answered && self.phase == Phase::Prompt;
        let panel = self
            .ui
            .authentication_panel
            .as_mut()
            .expect("greeter panel");
        panel.list_actions = self.chooser.is_some();
        panel.question = self.question.clone();
        panel.choice_details.clear();
        // Under the power options there is nothing to type; a chooser is searched.
        self.ui.layout_unavailable = self.power_menu != crate::power::Menu::Closed;
        // Choosers and power options carry their own heading only; the form
        // sets its instruction below.
        panel.subtitle.clear();
        panel.checked_control = self
            .chooser
            .as_ref()
            .and_then(|chooser| chooser.current)
            .map(|index| FIRST_OPTION + index);
        (panel.heading, panel.emblem) = match self.chooser.as_ref().map(|chooser| chooser.kind) {
            Some(Choice::Account) => (fl!("greeter-choose-an-account"), Emblem::Accounts),
            Some(Choice::Desktop) => (fl!("greeter-choose-a-desktop"), Emblem::Display),
            None if matches!(self.power_menu, Menu::Confirm(_)) => (
                match self.power_menu {
                    Menu::Confirm(action) => action.question(),
                    _ => unreachable!(),
                },
                Emblem::Power,
            ),
            None if self.ui.hide_input => (fl!("greeter-power-options"), Emblem::Power),
            None => (fl!("greeter-sign-in"), Emblem::Canopa),
        };
        if let Some(chooser) = &self.chooser {
            self.ui.controls = chooser
                .options
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    let id = FIRST_OPTION + index;
                    if let Some(detail) = &option.detail {
                        panel.choice_details.insert(id, detail.clone());
                    }
                    let mut control = Control::new(id, option.title.clone());
                    control.selected = chooser.selected == index;
                    control
                })
                .collect();
            if matches!(chooser.kind, Choice::Account) && self.phase == Phase::User {
                // The switcher offers the same way out as the account list.
                self.ui.controls.push(
                    Control::new(ENTER_USERNAME, fl!("greeter-not-listed")).with_kind(
                        ControlKind::AccountChooser {
                            text: fl!("greeter-not-listed"),
                            known: false,
                        },
                    ),
                );
            }
            self.ui
                .controls
                .push(Control::new(CLOSE_CHOOSER, self.back_label()).with_kind(ControlKind::Back));
            self.inert_session_controls(config);
            return;
        }
        if let Menu::Choose(action) | Menu::Confirm(action) | Menu::Pending(action) =
            self.power_menu
        {
            self.ui.prompt = None;
            self.ui.busy = matches!(self.power_menu, Menu::Pending(_));
            self.ui.controls.clear();
            match self.power_menu {
                Menu::Choose(_) => {
                    // The heading says it; no repeated instruction.
                    self.ui.message.clear();
                    for (id, value) in [
                        (26, Action::Suspend),
                        (21, Action::Shutdown),
                        (22, Action::Restart),
                    ] {
                        if self.power_capabilities.allows(value) {
                            let mut control = Control::new(id, value.label()).with_kind(
                                ControlKind::Tile(match value {
                                    Action::Suspend => Emblem::Moon,
                                    Action::Shutdown => Emblem::Power,
                                    Action::Restart => Emblem::Restart,
                                }),
                            );
                            control.selected = !self.power_focus_back && action == value;
                            self.ui.controls.push(control);
                        }
                    }
                }
                Menu::Confirm(_) => {
                    // The question's two answers side by side, the safe one first
                    // and focused, as in every destructive confirmation.
                    self.ui.message = action.warning();
                    let mut cancel = Control::new(25, fl!("greeter-cancel"));
                    cancel.selected = self.power_focus_back;
                    let mut confirm = Control::new(24, action.confirm_label())
                        .with_kind(ControlKind::Destructive);
                    confirm.selected = !self.power_focus_back;
                    self.ui.controls.push(cancel);
                    self.ui.controls.push(confirm);
                }
                Menu::Pending(action) => self.ui.message = action.pending(),
                Menu::Closed => {}
            }
            if !self.ui.busy && !matches!(self.power_menu, Menu::Confirm(_)) {
                let mut back = Control::new(23, self.back_label()).with_kind(ControlKind::Back);
                back.selected = self.power_focus_back;
                self.ui.controls.push(back);
            }
            self.inert_session_controls(config);
            return;
        }

        let displayed_user = if self.phase == Phase::User {
            self.ui.secret.text()
        } else {
            &self.user
        };
        let account = self.accounts.iter().find(|a| a.username == displayed_user);
        let chooser_label = if displayed_user.is_empty() {
            fl!("greeter-enter-username-placeholder")
        } else {
            account
                .map(Account::chooser_label)
                .unwrap_or_else(|| displayed_user.to_owned())
        };
        let account_is_username = chooser_label == displayed_user;
        self.ui.username = account
            .map(|a| a.display_name.clone())
            .unwrap_or_else(|| displayed_user.to_owned());
        let known = self.phase != Phase::User || account.is_some();
        // A chosen account signs in with one action.
        let chosen = self.phase == Phase::User && !self.typing && account.is_some();
        if let Some(panel) = self.ui.authentication_panel.as_mut() {
            panel.confirm_identity = chosen;
        }
        self.ui.set_avatar_initials(
            (config.avatars_enabled() && known && !self.ui.username.is_empty())
                .then(|| crate::avatars::initials(&self.ui.username)),
        );
        // The form names the account once it is known; otherwise it asks to sign in.
        if chosen {
            // As its card is titled, for screen readers too.
            panel_heading(&mut self.ui, fl!("greeter-choose-an-account"));
        } else if known && !self.ui.username.is_empty() {
            let name = self.ui.username.clone();
            panel_heading(&mut self.ui, name);
        }
        let awaits_accounts = self.awaits_accounts();
        if let Some(panel) = self.ui.authentication_panel.as_mut() {
            // Every sign-in state says what the field asks for, so the field
            // keeps one position.
            panel.subtitle = if chosen || awaits_accounts {
                String::new()
            } else if self.phase == Phase::User {
                fl!("greeter-enter-your-username")
            } else {
                fl!("greeter-enter-password")
            };
        }
        let (account_label, account_text) = if chosen {
            (
                fl!(
                    "greeter-change-account-for",
                    account = chooser_label.as_str()
                ),
                fl!("greeter-change-account"),
            )
        } else if self.phase == Phase::User && account_is_username {
            (fl!("greeter-choose-account"), fl!("greeter-choose-account"))
        } else if self.phase == Phase::User {
            (
                fl!(
                    "greeter-choose-account-for",
                    account = chooser_label.as_str()
                ),
                fl!("greeter-choose-account"),
            )
        } else {
            (
                fl!(
                    "greeter-change-account-for",
                    account = chooser_label.as_str()
                ),
                fl!("greeter-change-account"),
            )
        };
        // Submitting comes first: its button is in the field.
        self.ui.controls = vec![
            Control::new(
                3,
                match self.phase {
                    Phase::User if chosen => fl!("greeter-sign-in"),
                    Phase::User => fl!("greeter-continue"),
                    // A question after the password's may lead to another.
                    Phase::Prompt if self.answered => fl!("greeter-continue"),
                    _ if self.asks() => fl!("greeter-sign-in"),
                    Phase::Failed if self.ui.prompt.is_some() => fl!("greeter-sign-in"),
                    Phase::Failed => fl!("greeter-retry"),
                    Phase::Starting => fl!("greeter-starting-session"),
                    Phase::Canceling => fl!("greeter-cancelling"),
                    _ => fl!("greeter-authenticating"),
                },
            ),
            Control::new(1, account_label).with_kind(ControlKind::AccountChooser {
                text: account_text,
                known: true,
            }),
            self.desktop_control(config),
        ];
        let waits = self.asks() || matches!(self.phase, Phase::User | Phase::Failed);
        for control in &mut self.ui.controls {
            // Submitting, and switching account, wait while the system checks.
            if control.id == 3 || control.id == 1 {
                control.enabled = waits;
            }
        }
        if self.accounts.is_empty() {
            // Nobody to choose from: another username is the way to switch.
            if self.phase == Phase::User {
                self.ui.controls.retain(|control| control.id != 1);
            } else if let Some(control) = self.ui.controls.iter_mut().find(|c| c.id == 1) {
                let enabled = control.enabled;
                *control = Control::new(ENTER_USERNAME, fl!("greeter-not-listed")).with_kind(
                    ControlKind::AccountChooser {
                        text: fl!("greeter-not-listed"),
                        known: false,
                    },
                );
                control.enabled = enabled;
            }
        }
        if self.phase == Phase::User && !chosen && self.ui.secret.is_empty() {
            // There is no name to continue with yet.
            self.ui.controls[0].enabled = false;
        }
        if awaits_accounts {
            self.ui.controls[0] = Control::new(ENTER_USERNAME, fl!("greeter-not-listed"))
                .with_kind(ControlKind::AccountChooser {
                    text: fl!("greeter-not-listed"),
                    known: false,
                });
            self.ui.controls[0].selected = true;
        }
        if chosen {
            let current_user = account.map(|a| a.username.clone());
            // The account list: Enter or a row signs in.
            let current = self
                .accounts
                .iter()
                .position(|a| Some(a.username.as_str()) == current_user.as_deref())
                .unwrap_or(0);
            let rows = self.accounts.iter().enumerate().map(|(index, account)| {
                let label = account.chooser_label();
                let mut control = Control::new(
                    FIRST_ACCOUNT + index,
                    fl!("greeter-sign-in-as", account = label.as_str()),
                )
                .with_kind(ControlKind::Account {
                    name: account.display_name.clone(),
                    detail: (account.display_name != account.username)
                        .then(|| account.username.clone()),
                    initials: crate::avatars::initials(&account.display_name),
                });
                control.selected = index == current;
                control
            });
            let mut controls: Vec<_> = rows.collect();
            controls.push(
                Control::new(ENTER_USERNAME, fl!("greeter-not-listed")).with_kind(
                    ControlKind::AccountChooser {
                        text: fl!("greeter-not-listed"),
                        known: false,
                    },
                ),
            );
            self.ui.controls.retain(|control| control.id == 2);
            controls.append(&mut self.ui.controls);
            self.ui.controls = controls;
            self.ui.primary_control = None;
        }
        // With a few accounts, the others are offered under the field during
        // the password step, so switching is one click; they replace the link.
        if !chosen
            && matches!(self.phase, Phase::Prompt | Phase::Failed | Phase::Waiting)
            && (2..=OFFERED_ACCOUNTS).contains(&self.accounts.len())
            && self.accounts.iter().any(|a| a.username == self.user)
        {
            self.ui.controls.retain(|control| control.id != 1);
            let enabled = self.asks() || self.phase == Phase::Failed;
            for (index, account) in self.accounts.iter().enumerate() {
                if account.username == self.user {
                    continue;
                }
                let label = account.chooser_label();
                let mut control = Control::new(
                    SWITCH_ACCOUNT + index,
                    fl!("greeter-sign-in-as", account = label.as_str()),
                )
                .with_kind(ControlKind::AccountShortcut {
                    name: account.display_name.clone(),
                    initials: crate::avatars::initials(&account.display_name),
                });
                control.enabled = enabled;
                self.ui.controls.push(control);
            }
            let mut other = Control::new(ENTER_USERNAME, fl!("greeter-not-listed")).with_kind(
                ControlKind::AccountShortcut {
                    name: fl!("greeter-not-listed"),
                    initials: String::new(),
                },
            );
            other.enabled = enabled;
            self.ui.controls.push(other);
        }
        // A way out of a slow check, and back from a later question.
        if self.phase == Phase::Waiting && self.ui.slow()
            || self.phase == Phase::Prompt && self.answered
        {
            self.ui.controls.push(
                Control::new(CANCEL_CHECK, fl!("greeter-cancel")).with_kind(ControlKind::Cancel),
            );
        }
        if config.power_controls
            && matches!(
                self.phase,
                Phase::User | Phase::Failed | Phase::Waiting | Phase::Prompt
            )
            && self.power_capabilities.any()
        {
            self.ui
                .controls
                .push(Control::new(20, fl!("greeter-power-control")).with_kind(ControlKind::Power));
        }
    }
    /// Going back leads to the form, or to the account list before it.
    fn back_label(&self) -> String {
        if self.resume || self.phase != Phase::User || self.typing {
            fl!("greeter-back-to-sign-in")
        } else {
            fl!("greeter-back")
        }
    }
    /// The desktop to sign in to, unavailable when there is none.
    fn desktop_control(&self, config: &Config) -> Control {
        let session = config.sessions.get(self.session);
        let label = match session {
            Some(session) => fl!("greeter-desktop", session = session.label.as_str()),
            None => fl!("greeter-no-sessions"),
        };
        let mut control = Control::new(2, label).with_kind(ControlKind::DesktopChooser {
            session: session
                .map(|session| session.label.clone())
                .unwrap_or_default(),
        });
        control.enabled = session.is_some();
        control
    }
    /// While a chooser or the power options cover the form, the desktop and
    /// power controls stay in place, unavailable, so the corners do not jump.
    fn inert_session_controls(&mut self, config: &Config) {
        let mut desktop = self.desktop_control(config);
        desktop.enabled = false;
        self.ui.controls.push(desktop);
        if config.power_controls && self.power_capabilities.any() {
            let mut power =
                Control::new(20, fl!("greeter-power-control")).with_kind(ControlKind::Power);
            power.enabled = false;
            self.ui.controls.push(power);
        }
    }
    pub fn avatar_request(&self, config: &Config) -> (String, Vec<std::path::PathBuf>) {
        let username = if self.phase == Phase::User {
            self.ui.secret.text()
        } else {
            &self.user
        };
        let icon = self
            .accounts
            .iter()
            .find(|a| a.username == username)
            .and_then(|a| a.icon_file.as_deref());
        (username.into(), config.avatars.paths(username, icon))
    }
    pub fn submit(&mut self) -> Option<Command> {
        if self.power_menu != crate::power::Menu::Closed || self.chooser.is_some() {
            return None;
        }
        match self.phase {
            Phase::User if self.awaits_accounts() => None,
            Phase::User | Phase::Failed => {
                if self.sessions.is_empty() {
                    self.ui.message = fl!("greeter-no-sessions-help");
                    return None;
                }
                if self.phase == Phase::Failed
                    && self.ui.prompt.is_some()
                    && self.ui.secret.is_empty()
                {
                    return None;
                }
                if Instant::now() < self.retry_after {
                    // Accepted now, sent once the delay after a failure is over.
                    self.held = true;
                    self.ui.busy = true;
                    self.ui.failed = false;
                    self.ui.message.clear();
                    if self.phase == Phase::Failed {
                        self.ui.prompt = None;
                    }
                    return None;
                }
                if self.phase == Phase::User {
                    self.user_edited = true;
                    self.secret_prompt = None;
                    self.user = self.ui.secret.text().to_owned();
                    if !valid_user(&self.user) {
                        // It stays, to be corrected.
                        self.typing = true;
                        self.ui.failed = true;
                        self.ui.message = fl!("greeter-invalid-username");
                        return None;
                    }
                }
                self.carry = self.phase == Phase::Failed && !self.ui.secret.is_empty();
                if !self.carry {
                    self.ui.secret.clear();
                }
                if !valid_user(&self.user) {
                    self.ui.failed = true;
                    self.ui.message = fl!("greeter-invalid-username");
                    return None;
                }
                if !self.session_edited {
                    self.recall_session();
                }
                self.auth_session = self.sessions.get(self.session).cloned();
                self.generation = self.generation.wrapping_add(1);
                self.started = Instant::now();
                self.phase = Phase::Waiting;
                self.answered = false;
                self.said = Default::default();
                self.question = None;
                self.ui.set_focus(None);
                self.ui.mask_response();
                self.early = !self.carry;
                self.ui.prompt = self.early.then(first_question);
                self.ui.busy = !self.early;
                self.ui.failed = false;
                self.ui.message.clear();
                Some(Command::Begin {
                    generation: self.generation,
                    user: self.user.clone(),
                })
            }
            // Sent when PAM asks.
            Phase::Waiting if self.early && !self.ui.secret.is_empty() => {
                self.early = false;
                self.carry = true;
                self.ui.prompt = None;
                self.ui.busy = true;
                self.ui.failed = false;
                self.ui.message.clear();
                None
            }
            // An empty field is not an attempt at the password. A later question
            // can expect Enter alone.
            Phase::Prompt
                if !self.answered
                    && self.ui.secret.is_empty()
                    && self.ui.prompt.as_ref().is_some_and(|prompt| !prompt.echo) =>
            {
                None
            }
            Phase::Prompt => {
                self.answered = true;
                self.said.answered();
                self.phase = Phase::Waiting;
                self.ui.prompt = None;
                self.ui.busy = true;
                let answer = std::mem::take(&mut self.ui.secret);
                // Meaningless masked characters keep the field's length while
                // greetd checks the response.
                self.ui
                    .secret
                    .push(&"x".repeat(answer.text().chars().count().min(64)));
                Some(Command::Answer {
                    generation: self.generation,
                    answer,
                })
            }
            _ => None,
        }
    }
    /// When a held submission can be sent.
    pub fn held_until(&self) -> Option<Instant> {
        self.held.then_some(self.retry_after)
    }
    /// Send the submission held since a failure.
    pub fn release(&mut self) -> Option<Command> {
        if !std::mem::take(&mut self.held) {
            return None;
        }
        self.ui.busy = false;
        self.submit()
    }
    /// Continue the sign-in that the power options or the account list interrupted.
    pub fn resume(&mut self) -> Option<Command> {
        if self.power_menu != crate::power::Menu::Closed
            || self.phase != Phase::User
            || !std::mem::take(&mut self.resume)
        {
            return None;
        }
        self.submit()
    }
    pub fn cancel(&mut self) -> Option<Command> {
        // A person cancelled: an automatic attempt does not restart itself.
        self.automatic = false;
        match self.phase {
            Phase::Starting | Phase::Done | Phase::Fatal | Phase::Canceling => None,
            Phase::User | Phase::Failed => {
                self.choose_user("");
                None
            }
            _ => {
                self.generation = self.generation.wrapping_add(1);
                self.phase = Phase::Canceling;
                self.ui.mask_response();
                self.ui.secret.clear();
                // The field stays, unavailable: this takes a moment only.
                self.ui.busy = true;
                self.ui.message.clear();
                Some(Command::Cancel {
                    generation: self.generation,
                })
            }
        }
    }
    pub fn escape(&mut self) -> Option<Command> {
        if self.power_menu != crate::power::Menu::Closed {
            self.power_action(23);
            return None;
        }
        if self.phase == Phase::User && !self.typing {
            // The account list is where going back leads.
            None
        } else if self.phase == Phase::User && self.ui.secret.is_empty() {
            if self.user.is_empty()
                && let Some(account) = (self.accounts.iter())
                    .find(|account| account.username == self.left)
                    .or(self.accounts.first())
            {
                self.user = account.username.clone();
            }
            self.choose_user("");
            None
        } else if self.editable() && !self.ui.secret.is_empty() {
            self.clear_input();
            None
        } else {
            self.cancel()
        }
    }
    /// Up and Down go through the account list, then its last rows (all
    /// accounts, a username). A name being typed is left alone.
    pub fn user_next(&mut self, previous: bool) {
        if self.phase != Phase::User || self.accounts.is_empty() || self.typing {
            return;
        }
        let accounts = self.accounts.len();
        let others: Vec<_> = self
            .ui
            .controls
            .iter()
            .filter(|control| matches!(control.kind, ControlKind::AccountChooser { .. }))
            .map(|control| control.id)
            .collect();
        let rows = accounts + others.len();
        let focused = self.ui.focused();
        // From where Tab went, when that is an account.
        let tabbed = focused
            .and_then(|id| id.checked_sub(FIRST_ACCOUNT))
            .filter(|index| *index < accounts);
        let at = match others.iter().position(|id| Some(*id) == focused) {
            Some(other) => Some(accounts + other),
            None if tabbed.is_some() => tabbed,
            None => self
                .accounts
                .iter()
                .position(|a| a.username == self.ui.secret.text()),
        };
        let next = match at {
            Some(at) => (at + if previous { rows - 1 } else { 1 }) % rows,
            None if previous => rows - 1,
            None => 0,
        };
        match next.checked_sub(accounts) {
            Some(other) => self.ui.set_focus(Some(others[other])),
            None => self.pick_account(next),
        }
    }

    fn pick_account(&mut self, index: usize) {
        self.user_edited = true;
        self.user = self.accounts[index].username.clone();
        // A desktop chosen on this screen applies to whoever signs in.
        if !self.session_edited {
            self.recall_session();
        }
        self.choose_user("");
    }

    pub fn open_chooser(&mut self, kind: Choice) {
        // The desktop can also be changed while a password is asked for.
        let desktop_during_password =
            matches!(kind, Choice::Desktop) && (self.asks() || self.phase == Phase::Failed);
        if (self.phase != Phase::User && !desktop_during_password)
            || self.power_menu != crate::power::Menu::Closed
        {
            return;
        }
        self.automatic = false;
        self.resume = false;
        self.ui.mask_response();
        let (options, current) = match kind {
            Choice::Account => (
                self.accounts
                    .iter()
                    .map(|account| ChoiceOption {
                        key: account.username.clone(),
                        title: account.display_name.clone(),
                        detail: (account.username != account.display_name)
                            .then(|| account.username.clone()),
                    })
                    .collect::<Vec<_>>(),
                self.accounts
                    .iter()
                    .position(|account| account.username == self.ui.secret.text()),
            ),
            Choice::Desktop => (
                self.sessions
                    .iter()
                    .map(|session| ChoiceOption {
                        key: session.id.clone(),
                        title: session.label.clone(),
                        detail: session.comment.clone(),
                    })
                    .collect(),
                Some(self.session),
            ),
        };
        if !options.is_empty() {
            let current = current.filter(|index| *index < options.len());
            self.chooser = Some(Chooser {
                kind,
                options,
                selected: current.unwrap_or(0),
                current,
            });
            self.ui.set_focus(None);
        }
    }

    pub fn choosing(&self) -> bool {
        self.chooser.is_some()
    }

    /// Go back without choosing, to the sign-in the list interrupted.
    pub fn close_chooser(&mut self) -> Option<Command> {
        self.chooser = None;
        self.ui.set_focus(None);
        self.resume()
    }

    /// Typing goes to the next choice with a word that starts with it: a first
    /// or last name, or a username.
    pub fn find_choice(&mut self, text: &str) {
        let text = &self.searched(text);
        if let Some(chooser) = &mut self.chooser {
            let found = find(text, chooser.selected, chooser.options.len(), |index| {
                let option = &chooser.options[index];
                let username = matches!(chooser.kind, Choice::Account).then_some(&*option.key);
                [Some(&*option.title), username]
            });
            if let Some(index) = found {
                chooser.selected = index;
                self.ui.set_focus(None);
            }
        }
    }
    /// Whether a name is being typed to find it, so that Space is part of it.
    pub fn searching(&self) -> bool {
        let (typed, at) = &self.search;
        !typed.is_empty() && at.elapsed() <= SEARCH_PAUSE
    }
    /// The keyboard moved elsewhere: the next letter starts another name.
    pub fn end_search(&mut self) {
        self.search.0.clear();
    }
    /// Letters typed one after another make one search; the same letter again
    /// goes to the next match.
    fn searched(&mut self, text: &str) -> String {
        let (typed, at) = &mut self.search;
        if at.elapsed() > SEARCH_PAUSE {
            typed.clear();
        }
        *at = Instant::now();
        typed.push_str(text);
        let mut letters = typed.chars();
        let first = letters.next();
        if letters.all(|letter| Some(letter) == first) {
            text.to_owned()
        } else {
            typed.clone()
        }
    }
    /// The same in the start-up list, whose rows are the accounts.
    fn find_account(&mut self, text: &str) {
        let text = &self.searched(text);
        let accounts = &self.accounts;
        let selected = (accounts.iter())
            .position(|account| account.username == self.ui.secret.text())
            .unwrap_or(0);
        let found = find(text, selected, accounts.len(), |index| {
            let account = &accounts[index];
            [Some(&*account.display_name), Some(&*account.username)]
        });
        if let Some(index) = found {
            self.pick_account(index);
        }
    }

    /// Up and Down go through every choice, then to entering a username, as in
    /// the start-up list.
    pub fn move_choice(&mut self, previous: bool) {
        if let Some(chooser) = &mut self.chooser {
            let count = chooser.options.len();
            let controls = &self.ui.controls;
            let other = controls.iter().any(|control| control.id == ENTER_USERNAME);
            let rows = count + usize::from(other);
            // From where Tab went, when that is a choice.
            let from = match self.ui.focused() {
                Some(ENTER_USERNAME) => count,
                focused => focused
                    .and_then(|id| id.checked_sub(FIRST_OPTION))
                    .filter(|index| *index < count)
                    .unwrap_or(chooser.selected),
            };
            let next = (from + if previous { rows - 1 } else { 1 }) % rows;
            if next < count {
                chooser.selected = next;
            }
            self.ui.set_focus((next == count).then_some(ENTER_USERNAME));
        }
    }

    pub fn confirm_choice(&mut self) -> Option<Command> {
        let selected = self.chooser.as_ref()?.selected;
        self.chooser_action(FIRST_OPTION + selected)
    }

    pub fn chooser_action(&mut self, id: usize) -> Option<Command> {
        let chooser = self.chooser.as_ref()?;
        match id {
            CLOSE_CHOOSER => return self.close_chooser(),
            ENTER_USERNAME => self.enter_username(),
            id if id >= FIRST_OPTION
                && (self.phase == Phase::User
                    || ((self.asks() || self.phase == Phase::Failed)
                        && matches!(chooser.kind, Choice::Desktop))) =>
            {
                let option = chooser.options.get(id - FIRST_OPTION)?;
                let index = match chooser.kind {
                    Choice::Account => self
                        .accounts
                        .iter()
                        .position(|account| account.username == option.key),
                    Choice::Desktop => self
                        .sessions
                        .iter()
                        .position(|session| session.id == option.key),
                };
                let kind = chooser.kind;
                self.chooser = None;
                self.resume = false;
                self.ui.set_focus(None);
                match (kind, index) {
                    (Choice::Account, Some(index)) => return self.sign_in_as(index),
                    (Choice::Desktop, Some(index)) => {
                        self.session = index;
                        self.session_edited = true;
                        // Chosen during the password step: this attempt starts it.
                        if self.asks() {
                            self.auth_session = self.sessions.get(index).cloned();
                        }
                    }
                    _ => self.ui.message = fl!("greeter-choice-unavailable"),
                }
            }
            _ => {}
        }
        None
    }

    /// Begin signing in as the remembered last user, or the only one, once, so
    /// the screen opens on their password.
    pub fn start_remembered(&mut self) -> Option<Command> {
        if !std::mem::take(&mut self.remembered)
            || self.phase != Phase::User
            || self.typing
            || self.power_menu != crate::power::Menu::Closed
            || self.chooser.is_some()
        {
            return None;
        }
        let command = self.submit();
        self.automatic = command.is_some();
        command
    }

    /// The power control during the password step: cancel the attempt, then
    /// open the power menu.
    pub fn power_from_prompt(&mut self) -> Option<Command> {
        if !matches!(self.phase, Phase::Waiting | Phase::Prompt) {
            return None;
        }
        let command = self.cancel();
        self.power_after_cancel = command.is_some();
        command
    }

    /// Sign in as a listed account: choose it and begin authentication.
    pub fn sign_in_as(&mut self, index: usize) -> Option<Command> {
        if self.phase != Phase::User
            || self.power_menu != crate::power::Menu::Closed
            || index >= self.accounts.len()
        {
            return None;
        }
        self.pick_account(index);
        self.submit()
    }

    /// Leave the password step for another account, ending the current attempt
    /// first.
    pub fn switch_to(&mut self, target: Switch) -> Option<Command> {
        if self.power_menu != crate::power::Menu::Closed
            || matches!(target, Switch::Account(index) if index >= self.accounts.len())
        {
            return None;
        }
        match self.phase {
            Phase::User | Phase::Failed => {
                self.automatic = false;
                self.choose_user("");
                self.finish_switch(target)
            }
            Phase::Waiting | Phase::Prompt => {
                let command = self.cancel();
                if command.is_some() {
                    if let Switch::Account(index) = target {
                        self.user = self.accounts[index].username.clone();
                        self.question = None;
                        self.ui.prompt = Some(first_question());
                    }
                    self.switch_after_cancel = Some(target);
                }
                command
            }
            _ => None,
        }
    }

    fn finish_switch(&mut self, target: Switch) -> Option<Command> {
        match target {
            Switch::Account(index) => return self.sign_in_as(index),
            Switch::Username => self.enter_username(),
            // The start-up list, with a way back to the password.
            Switch::List => {
                self.open_chooser(Choice::Account);
                self.resume = true;
            }
        }
        None
    }

    /// Replace the account list with an empty username field.
    pub fn enter_username(&mut self) {
        if self.phase == Phase::User && self.power_menu == crate::power::Menu::Closed {
            self.chooser = None;
            self.resume = false;
            self.user_edited = true;
            if !self.user.is_empty() {
                self.left = std::mem::take(&mut self.user);
            }
            self.ask_username("", true);
        }
    }

    pub fn apply_accounts(&mut self, config: &Config, detected: Vec<Account>) {
        let awaited = self.awaits_accounts();
        self.discovering = false;
        self.accounts = accounts::merge(&config.users, detected);
        self.pictures.clear();
        if awaited && !self.sessions.is_empty() {
            self.ui.message.clear();
        }
        if awaited && self.accounts.is_empty() {
            let message = std::mem::take(&mut self.ui.message);
            self.choose_user(&message);
        }
        if self.phase == Phase::User
            && !self.user_edited
            && self.user.is_empty()
            && self.ui.secret.is_empty()
            && let Some(first) = self.accounts.first()
        {
            self.user = first.username.clone();
            let message = self.ui.message.clone();
            self.choose_user(&message);
        }
        // A list of one is no choice, unless someone came back to it.
        self.remembered |= config.default_user.is_empty()
            && self.accounts.len() == 1
            && self.generation == 0
            && !self.user_edited;
    }
    pub fn clear_input(&mut self) {
        if !self.editable() {
            return;
        }
        self.automatic = false;
        if self.phase == Phase::User {
            self.user_edited = true;
            self.typing = true;
        }
        self.ui.secret.clear();
    }
    /// When to mask a response nobody is typing any more, and to forget one
    /// left after the login timeout.
    pub fn forget_at(&self) -> Option<Instant> {
        (self.left_behind() || self.ui.revealed()).then(|| self.typed + RESPONSE_KEPT)
    }
    pub fn forget(&mut self) {
        if self.left_behind() {
            self.ui.secret.clear();
        }
        self.ui.mask_response();
    }
    fn left_behind(&self) -> bool {
        self.phase == Phase::Failed && !self.held && !self.ui.secret.is_empty()
    }
    /// Show what is typed, or mask it again.
    pub fn reveal(&mut self) {
        self.typed = Instant::now();
        self.ui.toggle_reveal();
    }
    /// The field takes input: a username, an answer, or another try after a
    /// failure. The account list has none, so a password typed there too early
    /// is never shown as a username.
    pub fn editable(&self) -> bool {
        match self.phase {
            Phase::User if self.awaits_accounts() => false,
            Phase::User => {
                let listed = |account: &Account| account.username == self.ui.secret.text();
                !self.held && (self.typing || !self.accounts.iter().any(listed))
            }
            Phase::Failed => !self.held && self.ui.prompt.is_some(),
            _ => self.asks() && !self.held,
        }
    }
    /// The attempt takes a response, or will as soon as PAM asks.
    fn asks(&self) -> bool {
        self.phase == Phase::Prompt || self.phase == Phase::Waiting && self.early
    }
    pub fn input(&mut self, text: &str) {
        self.automatic = false;
        if self.editable() {
            self.typed = Instant::now();
            if self.phase == Phase::User && !text.is_empty() {
                self.user_edited = true;
                self.typing = true;
            }
            self.ui.secret.push(text);
            // A new attempt replaces the previous failure; Caps Lock stays.
            if self.ui.failed && !text.is_empty() {
                self.ui.failed = false;
                self.ui.message.clear();
            }
        } else if self.phase == Phase::User && !self.held {
            self.find_account(text);
        }
    }
    pub fn backspace(&mut self) {
        self.edit(canopa_session_ui::secret::Edit::Backspace);
    }
    pub fn select_input(&mut self, anchor: usize, cursor: usize) {
        if self.editable() && !self.ui.hide_input && self.ui.secret.set_selection(anchor, cursor) {
            self.automatic = false;
            if self.phase == Phase::User {
                self.user_edited = true;
                self.typing = true;
            }
        }
    }
    pub fn edit(&mut self, edit: canopa_session_ui::secret::Edit) {
        self.automatic = false;
        if self.editable() {
            self.typed = Instant::now();
            if self.phase == Phase::User {
                self.user_edited = true;
                self.typing = true;
            }
            self.ui.secret.edit(edit);
            if self.phase == Phase::User && std::mem::take(&mut self.ui.failed) {
                self.ui.message.clear();
            }
        }
    }
    pub fn event(&mut self, event: Event, _config: &Config) -> Option<Command> {
        if matches!(event.kind, Kind::Fatal) {
            self.phase = Phase::Fatal;
            self.ui.secret.clear();
            self.ui.prompt = None;
            self.ui.message = fl!("greeter-service-unavailable");
            return None;
        }
        if event.generation != self.generation {
            return None;
        }
        match event.kind {
            Kind::Prompt { text, echo } if self.phase == Phase::Waiting => {
                let submitted = std::mem::take(&mut self.carry);
                let early = std::mem::take(&mut self.early);
                let prompt = Prompt {
                    id: event.generation,
                    text,
                    echo,
                };
                // What was typed already answers only the question it was typed
                // for: the last one after a failure, before that the password.
                let same = match &self.secret_prompt {
                    Some(last) => *last == prompt.text,
                    None => prompt.is_password(),
                };
                let kept = (submitted || early) && !echo && same;
                if kept && !submitted {
                    self.ui.carry_reveal(prompt.id);
                } else {
                    self.ui.mask_response();
                }
                if !kept {
                    self.ui.secret.clear();
                }
                // The field offered after a failure asks what came first.
                if !echo && !self.answered {
                    self.secret_prompt = Some(prompt.text.clone());
                }
                self.question = (!prompt.is_password()).then(|| prompt.question().to_owned());
                self.ui.prompt = Some(prompt);
                self.phase = Phase::Prompt;
                self.ui.busy = false;
                if submitted && kept {
                    return self.submit();
                }
            }
            Kind::Message { text, error } if self.phase == Phase::Waiting => {
                self.ui.message = self.said.say(text);
                self.ui.failed = error;
            }
            Kind::Authenticated if self.phase == Phase::Waiting => {
                self.phase = Phase::Starting;
                self.ui.secret.clear();
                self.ui.prompt = None;
                self.ui.busy = true;
                self.ui.message = fl!("greeter-starting-session");
                let Some(session) = self.auth_session.clone() else {
                    self.phase = Phase::Fatal;
                    return None;
                };
                return Some(Command::Commit {
                    generation: self.generation,
                    session,
                });
            }
            Kind::Started if self.phase == Phase::Starting => {
                self.phase = Phase::Done;
                if let Some(session) = &self.auth_session {
                    self.preferences.record_success(&self.user, &session.id);
                }
            }
            Kind::Cancelled(_) if let Some(target) = self.switch_after_cancel.take() => {
                self.automatic = false;
                self.power_after_cancel = false;
                self.choose_user("");
                return self.finish_switch(target);
            }
            Kind::Cancelled(message) => {
                let restart = self.automatic && !self.power_after_cancel;
                self.automatic = false;
                if std::mem::take(&mut self.power_after_cancel) {
                    self.choose_user("");
                    self.power_action(20);
                    self.resume = true;
                } else if restart {
                    // Nobody is at the screen: ask again rather than show a timeout.
                    self.choose_user("");
                    let command = self.submit();
                    self.automatic = command.is_some();
                    return command;
                } else if self.phase != Phase::Canceling && self.secret_prompt.is_some() {
                    // Out of time. A response being typed is no failure.
                    self.ui.message.clear();
                    if self.answered {
                        self.ui.secret.clear();
                        self.ui.message = message;
                    }
                    self.ui.failed = self.answered;
                    self.offer_retry();
                } else {
                    self.choose_user(&message);
                }
            }
            Kind::Refused | Kind::Failed(_) => {
                let message = match event.kind {
                    Kind::Failed(message) => message,
                    // A fingerprint that did not match is no wrong password.
                    _ => self.said.refusal(
                        self.answered && self.question.is_none(),
                        fl!("greeter-authentication-failed"),
                    ),
                };
                self.retry_after =
                    Instant::now() + Duration::from_secs(2).saturating_sub(self.started.elapsed());
                self.ui.secret.clear();
                self.ui.failed = true;
                self.ui.message = message;
                self.offer_retry();
            }
            _ => {}
        }
        None
    }
    /// Keep the field open after an attempt: a response there starts the next one.
    fn offer_retry(&mut self) {
        self.phase = Phase::Failed;
        self.typed = Instant::now();
        self.carry = false;
        self.ui.mask_response();
        self.ui.prompt = self.secret_prompt.clone().map(|text| Prompt {
            id: u64::MAX,
            text,
            echo: false,
        });
        // A PIN or a code asked first is asked again as such.
        self.question = (self.ui.prompt.as_ref())
            .filter(|prompt| !prompt.is_password())
            .map(|prompt| prompt.question().to_owned());
        self.ui.busy = false;
    }
}
/// What the field asks until PAM does: nearly always the password.
fn first_question() -> Prompt {
    Prompt {
        id: 0,
        text: canopa_session_ui::password_prompt(),
        echo: false,
    }
}
fn panel_heading(ui: &mut SessionView, heading: String) {
    if let Some(panel) = ui.authentication_panel.as_mut() {
        panel.heading = heading;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_password_typed_before_pam_asks_is_sent_when_it_does() {
        let mut c = Controller::new(&configured()).unwrap();
        c.user = "alice".into();
        for (asked, sent) in [("Password:", true), ("PIN:", false)] {
            c.choose_user("");
            assert!(matches!(c.submit(), Some(Command::Begin { .. })));
            // One shown for the last account says nothing about this one.
            assert!(!c.ui.revealed());
            c.input("correct");
            c.ui.toggle_reveal();
            assert!(c.submit().is_none() && c.ui.busy);
            let event = Event {
                generation: c.generation,
                kind: Kind::Prompt {
                    text: asked.into(),
                    echo: false,
                },
            };
            match c.event(event, &configured()) {
                Some(Command::Answer { answer, .. }) => {
                    assert!(sent && answer.text() == "correct");
                }
                command => assert!(!sent && command.is_none() && c.ui.secret.is_empty()),
            }
        }
    }
    #[test]
    fn preferences_commit_only_after_handoff_and_catalog_changes_cannot_redirect_authentication() {
        let mut config = configured();
        config.users = vec!["alice".into(), "bob".into()];
        let mut other = config.sessions[0].clone();
        other.id = "other".into();
        other.label = "Other".into();
        config.sessions.push(other);
        let mut preferences = crate::preferences::Preferences::default();
        preferences.record_success("bob", "other");
        let mut c = Controller::new(&config).unwrap();
        c.apply_preferences(&config, preferences.clone());
        assert_eq!(c.user, "bob");
        assert_eq!(c.session, 1);
        c.user_next(true);
        assert_eq!(c.user, "alice");
        assert_eq!(c.session, 0);
        assert!(matches!(c.submit(), Some(Command::Begin { .. })));
        let generation = c.generation;
        let commit = c.event(
            Event {
                generation,
                kind: Kind::Authenticated,
            },
            &config,
        );
        assert!(matches!(commit,Some(Command::Commit{session,..}) if session.id=="test"));
        assert_eq!(c.preferences, preferences);
        c.event(
            Event {
                generation,
                kind: Kind::Started,
            },
            &config,
        );
        assert_eq!(c.preferences.last_user.as_deref(), Some("alice"));
        assert_eq!(c.preferences.sessions["alice"], "test");
        let mut c = Controller::new(&config).unwrap();
        c.submit();
        let old = c.generation;
        let mut changed = config.sessions.clone();
        changed[0].comment = Some("Presentation-only update".into());
        assert!(c.apply_sessions(changed.clone()).is_none());
        changed[0].argv = vec!["different-program".into()];
        assert!(matches!(
            c.apply_sessions(changed),
            Some(Command::Cancel { .. })
        ));
        assert!(
            c.event(
                Event {
                    generation: old,
                    kind: Kind::Authenticated
                },
                &config
            )
            .is_none()
        );
        assert!(c.phase == Phase::Canceling);
    }
    #[test]
    fn power_requires_a_permitted_choice_and_separate_confirmation_and_blocks_login_submission() {
        let _english = crate::i18n::english();
        use crate::power::{Action, Capabilities, Menu};
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        assert!(c.power_action(20).is_none());
        assert_eq!(c.power_menu, Menu::Closed);
        c.power_capabilities = Capabilities {
            suspend: false,
            shutdown: true,
            restart: false,
            sessions: true,
        };
        assert!(c.power_action(20).is_none());
        assert_eq!(c.power_menu, Menu::Choose(Action::Shutdown));
        assert!(c.submit().is_none());
        assert!(c.ui.secret.is_empty());
        assert!(c.power_action(22).is_none());
        assert_eq!(c.power_menu, Menu::Choose(Action::Shutdown));
        assert!(c.power_action(21).is_none());
        assert_eq!(c.power_menu, Menu::Confirm(Action::Shutdown));
        assert_eq!(c.power_action(24), Some(Action::Shutdown));
        assert!(c.power_action(24).is_none());
        c.power_finished(false);
        assert_eq!(c.power_menu, Menu::Closed);
        assert_eq!(c.ui.message, fl!("greeter-shut-down-failed"));
        // With nobody logged in there is nothing to lose: the choice is enough.
        c.power_capabilities.sessions = false;
        assert!(c.power_action(20).is_none());
        assert_eq!(c.power_action(21), Some(Action::Shutdown));
        assert_eq!(c.power_menu, Menu::Pending(Action::Shutdown));
    }
    #[test]
    fn sign_in_screen_is_translated_and_rows_carry_their_meaning() {
        let _french = crate::i18n::French::select();
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        c.refresh(&config);
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(panel.heading, "Se connecter");
        // The list says what to do, to screen readers too.
        c.apply_accounts(&config, vec![alice()]);
        c.refresh(&config);
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(
            (panel.heading.as_str(), panel.subtitle.as_str()),
            ("Choisir un compte", "")
        );
        assert_eq!(c.ui.secret.text(), "alice");
        assert_eq!(
            c.ui.prompt.as_ref().unwrap().text,
            "Nom d\u{2019}utilisateur\u{a0}:"
        );
        // The account list: rows that sign in, manual entry, then the desktop.
        assert_eq!(
            c.ui.controls[0].label,
            "Se connecter en tant que Alice Example (alice)"
        );
        assert!(c.ui.controls[0].selected);
        assert!(matches!(
            &c.ui.controls[0].kind,
            ControlKind::Account { name, detail: Some(detail), initials }
                if name == "Alice Example" && detail == "alice" && initials == "AE"
        ));
        assert!(matches!(
            &c.ui.controls[1].kind,
            ControlKind::AccountChooser { text, .. } if text == "Saisir un nom d’utilisateur"
        ));
        assert_eq!(c.ui.controls[2].label, "Bureau\u{a0}: Test");
        assert_eq!(
            c.ui.controls[2].kind,
            ControlKind::DesktopChooser {
                session: "Test".into()
            }
        );
        // Another account shows the field and the account chooser link.
        c.enter_username();
        c.refresh(&config);
        assert!(matches!(
            &c.ui.controls[1].kind,
            ControlKind::AccountChooser { text, .. } if text == "Choisir un compte"
        ));
        c.open_chooser(Choice::Account);
        c.refresh(&config);
        let back =
            c.ui.controls
                .iter()
                .find(|control| control.kind == ControlKind::Back)
                .unwrap();
        assert_eq!(back.label, "Retour à la connexion");
        // The desktop control stays in its corner, unavailable under the chooser.
        assert!(
            c.ui.controls
                .iter()
                .any(|control| control.id == 2 && !control.enabled)
        );
        assert!(c.ui.controls[0].selected);
    }
    #[test]
    fn a_chosen_account_signs_in_with_one_action_and_never_shows_what_is_typed() {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice()]);
        c.refresh(&config);
        let confirming =
            |c: &Controller| c.ui.authentication_panel.as_ref().unwrap().confirm_identity;
        assert!(confirming(&c));
        assert_eq!(c.ui.secret.text(), "alice");
        // A password typed before choosing is not taken for a username.
        c.input("hunter2");
        c.clear_input();
        c.refresh(&config);
        assert!(confirming(&c));
        assert_eq!(c.ui.secret.text(), "alice");
        c.enter_username();
        c.input("alice");
        c.refresh(&config);
        assert!(!confirming(&c));
        // A listed account's name is still a username while it is typed.
        assert_eq!(
            c.ui.authentication_panel.as_ref().unwrap().subtitle,
            fl!("greeter-enter-your-username")
        );
        // Choosing the account again returns to the one-action sign-in.
        // Up and Down never replace a name being typed.
        c.user_next(false);
        assert!(!confirming(&c));
        c.pick_account(0);
        c.refresh(&config);
        assert!(confirming(&c));
        assert_eq!(c.ui.secret.text(), "alice");
        assert!(matches!(c.submit(), Some(Command::Begin { user, .. }) if user == "alice"));
    }
    #[test]
    fn listed_accounts_sign_in_directly_and_manual_entry_starts_empty() {
        let mut config = configured();
        let mut other = config.sessions[0].clone();
        other.id = "other".into();
        config.sessions.push(other);
        let bob = Account {
            username: "bob".into(),
            display_name: "Bob Example".into(),
            uid: Some(1001),
            icon_file: None,
        };
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice(), bob]);
        c.refresh(&config);
        // An explicitly chosen desktop survives signing in from a row.
        c.open_chooser(Choice::Desktop);
        c.chooser_action(FIRST_OPTION + 1);
        let desktop = c.session;
        assert_eq!(desktop, 1);
        assert!(matches!(c.sign_in_as(1), Some(Command::Begin { user, .. }) if user == "bob"));
        assert_eq!(c.session, desktop);
        assert!(
            c.sign_in_as(0).is_none(),
            "an attempt is already in progress"
        );
        // It can also be changed before PAM asks for the password.
        c.open_chooser(Choice::Desktop);
        c.chooser_action(FIRST_OPTION);
        assert!(!c.choosing() && c.session == 0);
        assert_eq!(c.auth_session.as_ref().unwrap().id, config.sessions[0].id);
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice()]);
        c.refresh(&config);
        assert!(c.sign_in_as(5).is_none());
        c.enter_username();
        c.refresh(&config);
        assert!(c.ui.secret.is_empty());
        assert!(!c.ui.authentication_panel.as_ref().unwrap().confirm_identity);
        assert!(
            c.ui.controls
                .iter()
                .all(|control| !matches!(control.kind, ControlKind::Account { .. }))
        );
    }
    fn remembered(config: &Config) -> Controller {
        let mut preferences = crate::preferences::Preferences::default();
        preferences.record_success("bob", "other");
        let mut c = Controller::new(config).unwrap();
        c.apply_preferences(config, preferences);
        c
    }
    fn two_desktops() -> Config {
        let mut config = configured();
        let mut other = config.sessions[0].clone();
        other.id = "other".into();
        config.sessions.push(other);
        config
    }
    fn prompt(c: &mut Controller, config: &Config) {
        let generation = c.generation;
        c.event(
            Event {
                generation,
                kind: Kind::Prompt {
                    text: "Password:".into(),
                    echo: false,
                },
            },
            config,
        );
    }
    fn cancelled(c: &mut Controller, config: &Config) -> Option<Command> {
        let generation = c.generation;
        c.event(
            Event {
                generation,
                kind: Kind::Cancelled("Authentication timed out".into()),
            },
            config,
        )
    }
    #[test]
    fn a_remembered_user_opens_on_their_password_once() {
        let config = two_desktops();
        let mut c = remembered(&config);
        assert!(matches!(c.start_remembered(), Some(Command::Begin { user, .. }) if user == "bob"));
        assert!(c.start_remembered().is_none(), "only once per startup");
        prompt(&mut c, &config);
        // Escape returns to the account list and nothing starts by itself again.
        assert!(matches!(c.cancel(), Some(Command::Cancel { .. })));
        assert!(cancelled(&mut c, &config).is_none());
        assert_eq!(c.phase, Phase::User);
        assert!(c.start_remembered().is_none());
        // Nor is there a choice with one account.
        let mut only = Controller::new(&config).unwrap();
        only.apply_accounts(&config, vec![alice()]);
        assert!(
            matches!(only.start_remembered(), Some(Command::Begin { user, .. }) if user == "alice")
        );
        // No remembered user, or an administrator's default user: no automatic start.
        assert!(
            Controller::new(&config)
                .unwrap()
                .start_remembered()
                .is_none()
        );
        let mut fixed = config.clone();
        fixed.default_user = "alice".into();
        assert!(remembered(&fixed).start_remembered().is_none());
    }
    #[test]
    fn an_untouched_automatic_attempt_restarts_quietly_but_a_touched_one_does_not() {
        let config = two_desktops();
        let mut c = remembered(&config);
        c.start_remembered();
        prompt(&mut c, &config);
        let first = c.generation;
        // The greetd deadline passed with nobody at the screen.
        let restart = cancelled(&mut c, &config);
        assert!(
            matches!(restart, Some(Command::Begin { user, generation }) if user == "bob" && generation > first)
        );
        assert_ne!(c.ui.message, "Authentication timed out");
        assert!(!c.ui.failed);
        prompt(&mut c, &config);
        // What is being typed stays, and answers the next attempt.
        c.input("x");
        assert!(cancelled(&mut c, &config).is_none());
        assert!(!c.ui.failed && c.ui.message.is_empty());
        assert_eq!(c.ui.secret.text(), "x");
        assert!(c.forget_at().is_some(), "but not for ever");
        assert!(matches!(c.submit(), Some(Command::Begin { user, .. }) if user == "bob"));
    }
    #[test]
    fn power_and_desktop_stay_available_during_the_password_step() {
        let config = two_desktops();
        let mut c = remembered(&config);
        c.power_capabilities = crate::power::Capabilities {
            suspend: false,
            shutdown: true,
            restart: true,
            sessions: true,
        };
        c.start_remembered();
        prompt(&mut c, &config);
        c.refresh(&config);
        assert!(c.ui.controls.iter().any(|control| control.id == 20));
        // The desktop chooser applies to this attempt without cancelling it.
        c.open_chooser(Choice::Desktop);
        assert!(c.choosing());
        c.chooser_action(FIRST_OPTION);
        assert_eq!(c.phase, Phase::Prompt);
        c.input("password");
        assert!(matches!(c.submit(), Some(Command::Answer { .. })));
        let generation = c.generation;
        let commit = c.event(
            Event {
                generation,
                kind: Kind::Authenticated,
            },
            &config,
        );
        assert!(matches!(commit, Some(Command::Commit { session, .. }) if session.id == "test"));
        // Power cancels the attempt first, then opens its menu.
        let mut c = remembered(&config);
        c.power_capabilities = crate::power::Capabilities {
            suspend: false,
            shutdown: true,
            restart: true,
            sessions: true,
        };
        c.start_remembered();
        prompt(&mut c, &config);
        assert!(matches!(
            c.power_from_prompt(),
            Some(Command::Cancel { .. })
        ));
        assert!(
            cancelled(&mut c, &config).is_none(),
            "no restart after a person acted"
        );
        assert!(matches!(c.power_menu, crate::power::Menu::Choose(_)));
    }
    fn configured() -> Config {
        let (mut config, _) = Config::load(&canopa_config::Request::Defaults).unwrap();
        config.sessions.push(crate::config::Session {
            id: "test".into(),
            label: "Test".into(),
            argv: vec!["true".into()],
            env: Vec::new(),
            comment: None,
            desktop_file: None,
        });
        config
    }
    fn alice() -> Account {
        Account {
            username: "alice".into(),
            display_name: "Alice Example".into(),
            uid: Some(1000),
            icon_file: None,
        }
    }
    #[test]
    fn choosers_change_nothing_before_confirmation_and_lead_to_every_account() {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice(), Account::manual("bob")]);
        c.open_chooser(Choice::Account);
        c.move_choice(false);
        c.refresh(&config);
        // Down goes on to the last row, and back up from it.
        c.move_choice(false);
        assert_eq!(c.ui.focused(), Some(ENTER_USERNAME));
        c.move_choice(true);
        c.refresh(&config);

        assert_eq!(
            c.ui.authentication_panel.as_ref().unwrap().checked_control,
            Some(FIRST_OPTION)
        );
        assert_eq!(c.ui.secret.text(), "alice");
        // Every visible control is reached from the keyboard.
        for _ in 0..2 {
            c.ui.focus_key(smithay_client_toolkit::seat::keyboard::Keysym::Tab);
        }
        assert_eq!(c.ui.focused(), Some(CLOSE_CHOOSER));
        assert!(
            matches!(c.confirm_choice(), Some(Command::Begin { user, .. }) if user == "bob"),
            "an account chosen in the list signs in"
        );
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice()]);
        c.open_chooser(Choice::Account);
        assert!(c.chooser_action(ENTER_USERNAME).is_none());
        assert!(!c.choosing() && c.editable());
    }

    #[test]
    fn switching_account_ends_the_attempt_and_opens_the_whole_list() {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        let mut accounts = vec![alice()];
        accounts.extend(["bob", "carol", "dave", "erin"].map(Account::manual));
        c.apply_accounts(&config, accounts);
        assert!(matches!(c.sign_in_as(0), Some(Command::Begin { .. })));
        assert!(matches!(
            c.switch_to(Switch::List),
            Some(Command::Cancel { .. })
        ));
        assert!(!c.choosing(), "the attempt ends first");
        let generation = c.generation;
        c.event(
            Event {
                generation,
                kind: Kind::Cancelled(String::new()),
            },
            &config,
        );
        c.refresh(&config);
        for index in 0..5 {
            assert!(c.ui.controls.iter().any(|x| x.id == FIRST_OPTION + index));
        }
        c.find_choice("d");
        assert_eq!(c.chooser.as_ref().unwrap().selected, 3);
        // More letters narrow the search down instead of starting another.
        c.search.0.clear();
        c.find_choice("c");
        c.find_choice("a");
        assert_eq!(c.chooser.as_ref().unwrap().selected, 2);
        // Going back returns to the password that was asked for.
        assert!(matches!(
            c.chooser_action(CLOSE_CHOOSER),
            Some(Command::Begin { user, .. }) if user == "alice"
        ));
    }

    #[test]
    fn avatar_sources_follow_canonical_selection_and_never_read_password_input() {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        let mut a = alice();
        a.icon_file = Some("/faces/alice.png".into());
        let mut b = Account::manual("bob");
        b.icon_file = Some("/faces/bob.png".into());
        c.apply_accounts(&config, vec![a, b]);
        assert_eq!(
            c.avatar_request(&config).1[0],
            std::path::PathBuf::from("/faces/alice.png")
        );
        c.user_next(false);
        assert_eq!(c.avatar_request(&config).0, "bob");
        c.submit();
        c.event(
            Event {
                generation: c.generation,
                kind: Kind::Prompt {
                    text: "Password".into(),
                    echo: false,
                },
            },
            &config,
        );
        c.input("private-password");
        c.apply_accounts(&config, vec![alice()]);
        c.refresh(&config);
        assert_eq!(c.avatar_request(&config).0, "bob");
        assert_eq!(c.ui.secret.text(), "private-password");
        assert!(c.phase == Phase::Prompt);
    }
    #[test]
    fn discovered_display_names_never_replace_the_canonical_authentication_username_or_active_prompt()
     {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice()]);
        c.refresh(&config);
        assert_eq!(c.ui.username, "Alice Example");
        assert!(c.ui.controls[0].label.contains("alice"));
        assert!(matches!(c.submit(),Some(Command::Begin{user,..}) if user=="alice"));
        let generation = c.generation;
        c.event(
            Event {
                generation,
                kind: Kind::Prompt {
                    text: "Password:".into(),
                    echo: false,
                },
            },
            &config,
        );
        c.input("test-response");
        c.apply_accounts(&config, Vec::new());
        assert!(c.phase == Phase::Prompt);
        assert_eq!(c.generation, generation);
        assert_eq!(c.user, "alice");
        assert_eq!(c.ui.secret.text(), "test-response");
    }
    #[test]
    fn late_discovery_preserves_typed_and_default_usernames() {
        let config = configured();
        let mut c = Controller::new(&config).unwrap();
        // A password typed before the accounts are known is never shown.
        c.input("secret");
        assert!(c.submit().is_none() && c.ui.secret.is_empty());
        assert!(c.ui.prompt.is_none());
        c.enter_username();
        assert!(c.ui.prompt.is_some() && !c.ui.busy && c.ui.message.is_empty());
        c.input("remote-user");
        c.apply_accounts(&config, vec![alice()]);
        assert_eq!(c.ui.secret.text(), "remote-user");
        c.pick_account(0);
        assert_eq!(c.ui.secret.text(), "alice");
        // Without any account to list, the username is asked for.
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, Vec::new());
        assert!(c.editable() && c.ui.prompt.is_some() && !c.ui.busy);
        // One that cannot be right stays, to be corrected.
        c.input("remote user");
        assert!(c.submit().is_none() && c.ui.failed);
        assert_eq!(c.ui.secret.text(), "remote user");
        c.backspace();
        assert!(!c.ui.failed);
        let mut config = config;
        config.default_user = "configured-default".into();
        let mut c = Controller::new(&config).unwrap();
        c.apply_accounts(&config, vec![alice()]);
        assert_eq!(c.ui.secret.text(), "configured-default");
    }
    #[test]
    fn cancelled_or_old_success_cannot_commit_a_desktop_and_new_prompts_clear_secrets() {
        let (mut config, _) = Config::load(&canopa_config::Request::Defaults).unwrap();
        config.sessions.push(crate::config::Session {
            id: "test".into(),
            label: "Test".into(),
            argv: vec!["true".into()],
            env: Vec::new(),
            comment: None,
            desktop_file: None,
        });
        let mut c = Controller::new(&config).unwrap();
        c.enter_username();
        c.input("alice");
        assert!(matches!(c.submit(), Some(Command::Begin { .. })));
        let first = c.generation;
        c.event(
            Event {
                generation: first,
                kind: Kind::Prompt {
                    text: "Password".into(),
                    echo: false,
                },
            },
            &config,
        );
        c.input("secret");
        assert!(c.ui.toggle_reveal());
        assert!(c.ui.revealed());
        c.submit();
        c.event(
            Event {
                generation: first,
                kind: Kind::Prompt {
                    text: "Password".into(),
                    echo: false,
                },
            },
            &config,
        );
        assert!(!c.ui.revealed(), "a reused prompt ID must start masked");
        c.submit();
        c.event(
            Event {
                generation: first,
                kind: Kind::Prompt {
                    text: "OTP".into(),
                    echo: true,
                },
            },
            &config,
        );
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.prompt.as_ref().unwrap().echo);
        let cancel = c.cancel();
        assert!(matches!(cancel, Some(Command::Cancel { .. })));
        assert!(
            c.event(
                Event {
                    generation: first,
                    kind: Kind::Authenticated
                },
                &config
            )
            .is_none()
        );
        assert!(c.phase == Phase::Canceling);
        c.event(
            Event {
                generation: c.generation,
                kind: Kind::Cancelled("cancelled".into()),
            },
            &config,
        );
        assert!(c.phase == Phase::User);
    }
}
