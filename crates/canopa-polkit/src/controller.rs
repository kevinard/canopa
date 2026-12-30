use crate::native::{Event, Runtime};
use canopa_session_ui::{
    process::{self, Program},
    settings::Settings,
    view::{AuthenticationPanel, Control, ControlKind, Emblem, Prompt, Requester, SessionView},
};
use std::{collections::HashMap, sync::Arc, time::Duration};

/// How long the agent refuses another attempt after a failure.
pub const RETRY_DELAY: Duration = Duration::from_secs(2);
/// Characters a request may have to be the dialog's heading.
const LONGEST_HEADING: usize = 110;
/// The accounts to choose from: this plus the account's index.
pub const FIRST_ACCOUNT: usize = 100;

/// How a permitted account is shown, once its name is known.
struct Account {
    username: String,
    name: String,
    picture: Option<Arc<image::RgbaImage>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Waiting,
    Prompt,
    Failed,
    Cancelling,
}
pub struct Controller {
    pub ui: SessionView,
    pub phase: Phase,
    pub generation: u64,
    pub serial: u64,
    uids: Vec<u32>,
    selected: usize,
    /// The accounts looked up for this request; `None` without a name.
    accounts: HashMap<u32, Option<Account>>,
    action: String,
    description: String,
    subject_pid: Option<u32>,
    /// The requesting program, as the agent read it for this request.
    subject: Option<Subject>,
    policy_publisher: String,
    notice: String,
    prompt: Option<Prompt>,
    /// What this conversation asked first, asked again after a failure.
    first_prompt: Option<Prompt>,
    said: canopa_session_ui::conversation::Said,
    details: bool,
    /// After a failure the field stays open while the next conversation
    /// starts: what is typed meanwhile is kept for its prompt.
    carry: bool,
    /// The kept response was submitted; it is sent when the prompt arrives.
    submit_on_prompt: bool,
    /// Something was answered in this conversation.
    answered: bool,
    /// The keyboard focus to return to from the details.
    focus: Option<usize>,
}
impl Controller {
    pub fn new(settings: &Settings) -> anyhow::Result<Self> {
        let mut ui = SessionView::new(settings, String::new())?;
        ui.authentication_panel = Some(AuthenticationPanel {
            height_reserve: 0.,
            heading: fl!("polkit-heading"),
            subtitle: fl!("polkit-subtitle"),
            emblem: Emblem::Shield,
            dialog: true,
            choices: &[],
            utilities: &[4],
            disclosure: Some(4),
            list_actions: false,
            checked_control: None,
            choice_details: Default::default(),
            requester: None,
            account: None,
            confirm_identity: false,
            facts: Vec::new(),
            question: None,
        });
        Ok(Self {
            ui,
            phase: Phase::Idle,
            generation: 0,
            serial: 0,
            uids: Vec::new(),
            selected: 0,
            accounts: HashMap::new(),
            action: String::new(),
            description: String::new(),
            subject_pid: None,
            subject: None,
            policy_publisher: String::new(),
            notice: String::new(),
            prompt: None,
            first_prompt: None,
            said: Default::default(),
            details: false,
            carry: false,
            submit_on_prompt: false,
            answered: false,
            focus: None,
        })
    }
    pub fn selected_uid(&self) -> Option<u32> {
        self.uids
            .get(self.selected)
            .copied()
            .filter(|_| self.active())
    }
    /// The next permitted account to look up: the selected one first.
    pub fn unknown_uid(&self) -> Option<u32> {
        self.selected_uid()
            .into_iter()
            .chain(self.uids.iter().copied().filter(|_| self.active()))
            .find(|uid| !self.accounts.contains_key(uid))
    }
    /// Name a permitted account. Metadata never adds one.
    pub fn identity(&mut self, uid: u32, identity: Option<crate::identity::Identity>) {
        if !self.active() || !self.uids.contains(&uid) {
            return;
        }
        let account = identity
            .filter(|identity| identity.uid == uid)
            .map(|identity| Account {
                username: identity.username,
                name: identity.name,
                picture: identity
                    .rgba
                    .and_then(|bytes| image::RgbaImage::from_raw(128, 128, bytes))
                    .map(Arc::new),
            });
        self.accounts.insert(uid, account);
        self.refresh();
    }
    fn account(&self, uid: u32) -> Option<&Account> {
        self.accounts.get(&uid)?.as_ref()
    }
    /// The account's name, else what is known about its number.
    fn label(&self, uid: u32) -> String {
        match self.account(uid) {
            Some(account) if account.name.is_empty() => account.username.clone(),
            Some(account) => account.name.clone(),
            None if uid == 0 => "root".into(),
            None if own(uid) => fl!("polkit-your-account"),
            None => fl!("polkit-user-id", uid = uid.to_string()),
        }
    }
    pub fn active(&self) -> bool {
        self.phase != Phase::Idle
    }
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Begin {
                generation,
                action,
                message,
                subject_pid,
                uids,
                selected,
            } if generation > self.generation => {
                self.accounts.clear();
                self.generation = generation;
                self.serial = 0;
                self.answered = false;
                self.ui.set_focus(None);
                self.uids = uids;
                self.selected = selected.min(self.uids.len().saturating_sub(1));
                // Prompts are numbered from the start again: one that was
                // revealed says nothing about these.
                self.ui.mask_response();
                self.ui.secret.clear();
                self.first_prompt = None;
                self.prompt = Some(self.first_question());
                self.said = Default::default();
                self.action = action;
                self.subject_pid = subject_pid;
                self.subject = None;
                self.policy_publisher.clear();
                self.description = message
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                self.details = false;
                self.carry = true;
                self.submit_on_prompt = false;
                self.phase = Phase::Waiting;
                self.notice.clear();
                self.ui.failed = false;
            }
            Event::Waiting {
                generation,
                serial,
                selected,
            } if self.active()
                && generation == self.generation
                && serial >= self.serial
                && self.phase != Phase::Cancelling =>
            {
                self.serial = serial;
                self.selected = selected.min(self.uids.len().saturating_sub(1));
                self.phase = Phase::Waiting;
                if !self.carry {
                    self.ui.secret.clear();
                    self.prompt = None;
                    self.notice = fl!("polkit-waiting-for-authentication");
                    self.ui.failed = false;
                }
            }
            Event::Prompt {
                generation,
                serial,
                text,
                echo,
            } if self.active()
                && generation == self.generation
                && serial > self.serial
                && self.phase != Phase::Cancelling =>
            {
                self.serial = serial;
                let prompt = Prompt {
                    id: serial,
                    text,
                    echo,
                };
                // What was typed already answers only the question it was typed
                // for: the last one after a failure, before that the password.
                let same = match &self.first_prompt {
                    Some(first) => first.text == prompt.text,
                    None => prompt.is_password(),
                };
                let carried = std::mem::take(&mut self.carry) && !echo && same;
                if carried && !self.submit_on_prompt {
                    self.ui.carry_reveal(serial);
                } else {
                    self.ui.mask_response();
                }
                if !carried {
                    self.submit_on_prompt = false;
                    self.ui.secret.clear();
                    self.notice.clear();
                    self.ui.failed = false;
                }
                if !echo && !self.answered {
                    self.first_prompt = Some(prompt.clone());
                }
                self.prompt = Some(prompt);
                self.phase = Phase::Prompt;
                if std::mem::take(&mut self.submit_on_prompt) {
                    self.submit();
                    return;
                }
            }
            Event::Info {
                generation,
                text,
                error,
            } if self.active()
                && generation == self.generation
                && self.phase != Phase::Cancelling =>
            {
                self.notice = self.said.say(text);
                self.ui.failed = error;
            }
            Event::Failed { generation }
                if self.active()
                    && generation == self.generation
                    && self.phase != Phase::Cancelling =>
            {
                // A fingerprint that did not match is no wrong password.
                let password =
                    self.answered && self.prompt.as_ref().is_some_and(Prompt::is_password);
                self.ui.secret.clear();
                self.ui.mask_response();
                self.carry = true;
                self.answered = false;
                self.submit_on_prompt = false;
                self.phase = Phase::Failed;
                self.notice = self.said.refusal(password, fl!("polkit-failed"));
                self.prompt = Some(self.first_question());
                self.ui.failed = true;
            }
            Event::PolicyPublisher { generation, name }
                if generation == self.generation && self.active() =>
            {
                self.policy_publisher = name
                    .chars()
                    .filter(|character| !character.is_control())
                    .collect::<String>()
                    .trim()
                    .to_owned();
            }
            Event::Closed { generation } if generation == self.generation => self.clear(),
            _ => {}
        }
        self.refresh();
    }
    fn clear(&mut self) {
        self.phase = Phase::Idle;
        self.carry = false;
        self.submit_on_prompt = false;
        self.ui.secret.clear();
        self.prompt = None;
        self.ui.custom.clear();
        self.action.clear();
        self.description.clear();
        self.subject_pid = None;
        self.subject = None;
        self.policy_publisher.clear();
        self.details = false;
        self.notice.clear();
        self.ui.username.clear();
        self.uids.clear();
        self.accounts.clear();
        self.first_prompt = None;
        self.ui.set_user_avatar(None);
    }
    pub fn refresh(&mut self) {
        self.ui.interaction_epoch = (self.generation, self.serial);
        let selected_uid = self.selected_uid();
        let own_account = selected_uid.is_some_and(own);
        let picture = selected_uid.and_then(|uid| self.account(uid)?.picture.clone());
        self.ui.set_user_avatar(picture);
        let panel = self.ui.authentication_panel.as_mut().expect("dialog panel");
        panel.disclosure = (!self.details).then_some(4);
        // What is asked is the heading, unless it is too long for one: then
        // the dialog starts with it and the details have it whole.
        let request = Some(self.description.trim())
            .filter(|text| !text.is_empty() && !text.contains('\n'))
            .filter(|text| text.chars().count() <= LONGEST_HEADING);
        panel.heading = match request {
            // A heading takes no full stop.
            Some(request) => match request.strip_suffix('.') {
                Some(text) if !text.ends_with('.') => text.to_owned(),
                _ => request.to_owned(),
            },
            None if self.details => fl!("polkit-request-details"),
            None => fl!("polkit-heading"),
        };
        let heads = request.is_some();
        self.ui.accepts_empty = self.answered;
        panel.account = None;
        // Who asked comes first, under what is asked.
        // A request that names no process says so; one that is still looked at
        // has no card yet.
        let unknown = Subject {
            name: String::new(),
            program: Program::Unknown,
            package: None,
        };
        let subject = (self.subject.as_ref()).or_else(|| {
            (self.phase != Phase::Idle && self.subject_pid.is_none()).then_some(&unknown)
        });
        // In the details it is one of the facts.
        panel.requester = subject.filter(|_| !self.details).map(Subject::requester);
        panel.subtitle = if self.details && !heads {
            String::new()
        } else if self.details {
            // The details keep the decision in view; the requester is a row there.
            fl!("polkit-request-details")
        } else {
            // Their own approval needs no explanation, nor does a choice of
            // accounts under what is asked.
            if self.uids.iter().all(|uid| own(*uid)) || (heads && self.uids.len() > 1) {
                String::new()
            } else {
                fl!("polkit-subtitle")
            }
        };
        self.ui.custom.clear();
        self.ui.prompt = if !self.details {
            self.prompt.as_ref().map(|p| Prompt {
                id: p.id,
                // PAM's plain "Password:" does not say whose.
                text: if p.is_password() && own_account {
                    fl!("polkit-your-password")
                } else if p.is_password() {
                    fl!("polkit-admin-password")
                } else {
                    p.text.clone()
                },
                echo: p.echo,
            })
        } else {
            None
        };
        panel.facts.clear();
        let mut facts = Vec::new();
        let display = if self.details {
            // The person first; the login name and UID on a secondary line.
            let account = selected_uid.map_or_else(String::new, |uid| {
                let Some(account) = self.account(uid) else {
                    return fl!("polkit-uid", uid = uid.to_string());
                };
                let secondary = fl!(
                    "polkit-identity",
                    username = account.username.as_str(),
                    uid = uid.to_string()
                );
                if account.name.is_empty() || account.name == account.username {
                    secondary
                } else {
                    format!("{}\n{secondary}", account.name)
                }
            });
            let process = self.subject_pid.map_or_else(
                || unknown.lines(),
                |pid| {
                    let process = fl!("polkit-process", pid = pid.to_string());
                    match &self.subject {
                        // The program first; the process on the last line.
                        Some(subject) => format!("{}\n{process}", subject.lines()),
                        None => process,
                    }
                },
            );
            // What is asked, by whom and as whom first; identifiers after.
            facts = [
                (
                    fl!("polkit-fact-description"),
                    if heads {
                        String::new()
                    } else {
                        self.description.clone()
                    },
                ),
                (fl!("polkit-fact-requester"), process),
                (fl!("polkit-fact-account"), account),
                (fl!("polkit-fact-action"), self.action.clone()),
                (fl!("polkit-fact-publisher"), self.policy_publisher.clone()),
            ]
            .into_iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .collect();
            Vec::new()
        } else {
            if heads {
                Vec::new()
            } else {
                vec![self.description.clone()]
            }
        };
        if let Some(panel) = self.ui.authentication_panel.as_mut() {
            panel.facts = facts;
        }
        for (index, part) in display.chunks(4).enumerate() {
            self.ui
                .custom
                .insert(format!("message-{index}"), part.join("\n"));
        }
        self.ui.message = if self.details {
            String::new()
        } else {
            self.notice.clone()
        };
        let label = selected_uid.map_or_else(String::new, |uid| self.label(uid));
        self.ui.username = label.clone();
        let account = canopa_session_ui::view::account_label(&label);
        if !self.details {
            self.ui.custom.insert(
                "account-caption".into(),
                if own_account {
                    fl!("polkit-your-account")
                } else {
                    fl!("polkit-admin-required")
                },
            );
        }
        if self.uids.len() == 1 && !self.details {
            self.ui.custom.insert("account".into(), account.clone());
            if let Some(panel) = self.ui.authentication_panel.as_mut() {
                panel.account = Some(label.clone());
            }
            if self.prompt.as_ref().is_some_and(Prompt::is_password) {
                self.ui.custom.insert(
                    "account-prompt".into(),
                    fl!("polkit-password-for", name = label.as_str()),
                );
            }
        }
        self.ui.busy =
            !self.details && (self.submit_on_prompt || self.phase == Phase::Waiting && !self.carry);
        // The default action keeps its place while polkit checks a response.
        self.ui.primary_control = (self.phase != Phase::Cancelling).then_some(2);
        let mut accept = Control::new(
            2,
            if self.ui.busy && self.prompt.is_some() {
                fl!("polkit-checking")
            } else {
                fl!("polkit-authenticate")
            },
        );
        accept.enabled = self.phase == Phase::Prompt || self.keeps_response();
        // The footer as it is drawn, then the accounts above the field, which
        // Tab reaches after going around.
        let mut details = Control::new(4, fl!("polkit-policy-details"));
        // Opening them forgets the response, so not while one is being checked.
        details.enabled =
            self.phase != Phase::Cancelling && !(self.ui.busy && self.prompt.is_some());
        self.ui.controls = vec![details, Control::new(3, fl!("polkit-cancel")), accept];
        let several = self.uids.len() > 1 && !self.details;
        if several {
            let accounts: Vec<_> = self
                .uids
                .iter()
                .enumerate()
                .map(|(index, uid)| self.account_choice(index, *uid))
                .collect();
            self.ui.controls.extend(accounts);
        }
        if let Some(panel) = self.ui.authentication_panel.as_mut() {
            panel.checked_control = several.then_some(FIRST_ACCOUNT + self.selected);
        }
        if self.details {
            // Going back sits where "Request details" was, so the footer keeps
            // its layout; it has keyboard focus, and Cancel stays at the end.
            let back =
                Control::new(2, fl!("polkit-back-to-authentication")).with_kind(ControlKind::Back);
            self.ui.controls = vec![back, Control::new(3, fl!("polkit-cancel"))];
            self.ui.primary_control = None;
            if let Some(panel) = self.ui.authentication_panel.as_mut() {
                panel.disclosure = Some(2);
            }
        }
    }
    /// An account that can approve the change, beside the others.
    fn account_choice(&self, index: usize, uid: u32) -> Control {
        let name = self.label(uid);
        let account = self.account(uid);
        let detail = if own(uid) {
            Some(fl!("polkit-your-account"))
        } else {
            account.map(|account| account.username.clone())
        };
        let mut control = Control::new(
            FIRST_ACCOUNT + index,
            canopa_session_ui::view::account_label(&name),
        )
        .with_kind(ControlKind::Account {
            initials: canopa_session_ui::view::initials(&name),
            detail: detail.filter(|detail| *detail != name),
            name,
        });
        control.picture = account.and_then(|account| account.picture.clone());
        control.enabled = self.waits_for_person();
        control
    }
    /// What the field asks until PAM does: the same as before, or the password.
    fn first_question(&self) -> Prompt {
        self.first_prompt.clone().unwrap_or_else(|| Prompt {
            id: 0,
            text: canopa_session_ui::password_prompt(),
            echo: false,
        })
    }
    /// Before the next prompt, a response not yet submitted.
    fn keeps_response(&self) -> bool {
        self.carry && !self.submit_on_prompt && self.prompt.is_some()
    }
    pub fn accepts_input(&self) -> bool {
        !self.details && (self.phase == Phase::Prompt || self.keeps_response())
    }
    pub fn input(&mut self, text: &str) {
        if self.accepts_input() {
            self.ui.secret.push(text);
            if self.ui.failed {
                // The new attempt starts now; the error has been read.
                self.ui.failed = false;
                self.notice.clear();
                self.refresh();
            }
        }
    }
    pub fn backspace(&mut self) {
        self.edit(canopa_session_ui::secret::Edit::Backspace);
    }
    pub fn select_input(&mut self, anchor: usize, cursor: usize) {
        if self.accepts_input() {
            self.ui.secret.set_selection(anchor, cursor);
        }
    }
    pub fn edit(&mut self, edit: canopa_session_ui::secret::Edit) {
        if self.accepts_input() {
            self.ui.secret.edit(edit);
        }
    }
    pub fn clear_input(&mut self) {
        self.ui.secret.clear();
    }
    pub fn submit(&mut self) {
        if self.details {
            self.close_details();
            return;
        }
        // An empty field is not an attempt at the password. A later question
        // can expect Enter alone.
        if self.ui.secret.is_empty()
            && !self.answered
            && self.prompt.as_ref().is_some_and(|prompt| !prompt.echo)
        {
            return;
        }
        self.ui.mask_response();
        if self.phase == Phase::Prompt {
            self.answered = true;
            self.said.answered();
            let secret = std::mem::take(&mut self.ui.secret);
            Runtime::command(self.generation, self.serial, 3, 0, Some(&secret));
            // The field keeps as many (meaningless) masked characters while
            // polkit checks, so the response does not seem to vanish.
            self.ui
                .secret
                .push(&"x".repeat(secret.text().chars().count().min(64)));
            // The field stays, quiet, with a spinner, until polkit answers.
            self.phase = Phase::Waiting;
            self.notice.clear();
            self.ui.failed = false;
        } else if self.keeps_response() {
            self.submit_on_prompt = true;
            self.notice.clear();
            self.ui.failed = false;
        }
        self.refresh();
    }
    /// Start the next conversation, `RETRY_DELAY` after the failure identified
    /// by `generation` and `serial`.
    pub fn retry(&mut self, generation: u64, serial: u64) {
        if self.phase == Phase::Failed && (self.generation, self.serial) == (generation, serial) {
            self.converse();
            self.refresh();
        }
    }
    /// Ask the agent for a conversation with the selected account.
    fn converse(&mut self) {
        Runtime::command(self.generation, self.serial, 2, self.selected, None);
        self.serial += 1;
        self.phase = Phase::Waiting;
    }
    /// Authenticate as another of the permitted accounts.
    pub fn select(&mut self, index: usize) {
        if self.details
            || index == self.selected
            || index >= self.uids.len()
            || !self.waits_for_person()
        {
            return;
        }
        self.selected = index;
        self.ui.set_focus(None);
        self.ui.mask_response();
        self.ui.secret.clear();
        // The field stays for the password, as when the dialog opens. What the
        // other account was asked, such as a PIN, says nothing about this one.
        self.first_prompt = None;
        self.prompt = Some(self.first_question());
        self.carry = true;
        self.said = Default::default();
        self.answered = false;
        self.submit_on_prompt = false;
        self.notice.clear();
        self.ui.failed = false;
        // After a failure the pending retry starts it.
        if self.phase != Phase::Failed {
            self.converse();
        }
        self.refresh();
    }
    pub fn waits_for_person(&self) -> bool {
        // Also while PAM waits for a fingerprint, until something is answered.
        let waits = self.phase == Phase::Waiting && !self.answered && !self.submit_on_prompt;
        matches!(self.phase, Phase::Prompt | Phase::Failed) || waits
    }
    pub fn cancel(&mut self) {
        if !self.active() || self.phase == Phase::Cancelling {
            return;
        }
        self.ui.secret.clear();
        self.prompt = None;
        self.details = false;
        self.carry = false;
        self.submit_on_prompt = false;
        self.phase = Phase::Cancelling;
        self.notice = fl!("polkit-cancelling");
        Runtime::command(self.generation, self.serial, 1, 0, None);
        self.refresh();
    }
    pub fn details(&mut self) {
        if !self.active() || self.phase == Phase::Cancelling || self.details {
            return;
        }
        self.ui.secret.clear();
        self.ui.mask_response();
        self.submit_on_prompt = false;
        self.focus = self.ui.focused();
        self.ui.set_focus(Some(2));
        self.details = true;
        self.refresh();
    }
    fn close_details(&mut self) {
        self.details = false;
        self.ui.set_focus(self.focus.take());
        self.refresh();
    }
    /// Escape leaves the details, then the request.
    pub fn escape(&mut self) {
        if self.details {
            self.close_details();
        } else {
            self.cancel();
        }
    }
    pub fn showing_details(&self) -> bool {
        self.details
    }
    /// Show the program that asked, for the current request only.
    pub fn subject(&mut self, generation: u64, subject: Subject) {
        if generation == self.generation && self.active() {
            self.subject = Some(subject);
            self.refresh();
        }
    }
    /// Name the package of the program that asked.
    pub fn package(&mut self, generation: u64, package: String) {
        if generation == self.generation
            && let Some(subject) = &mut self.subject
        {
            subject.package = Some(package);
            self.refresh();
        }
    }

    pub fn preview(settings: &Settings) -> anyhow::Result<Self> {
        let mut c = Self::new(settings)?;
        c.event(Event::Begin {
            generation: 1,
            action: "org.freedesktop.NetworkManager.settings.modify.system".into(),
            message: fl!("polkit-preview-message"),
            subject_pid: Some(2481),
            uids: vec![unsafe { libc::getuid() }],
            selected: 0,
        });
        c.event(Event::Prompt {
            generation: 1,
            serial: 1,
            text: fl!("polkit-preview-prompt"),
            echo: false,
        });
        c.event(Event::PolicyPublisher {
            generation: 1,
            name: "NetworkManager".into(),
        });
        let uid = unsafe { libc::getuid() };
        let alex = crate::identity::Identity {
            uid,
            username: "alex".into(),
            name: "Alex Morgan".into(),
            rgba: None,
        };
        c.identity(uid, Some(alex));
        c.subject(1, Subject::preview());
        Ok(c)
    }
}

/// Whether this is the account of the person at the computer.
fn own(uid: u32) -> bool {
    uid == unsafe { libc::getuid() }
}

/// The program that asked for authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// From the file an installed program runs, else what the program calls itself.
    name: String,
    program: Program,
    /// The package of an installed program, once it is known.
    package: Option<String>,
}

impl Subject {
    /// An installed program, for previews.
    pub fn preview() -> Self {
        Self {
            name: "Advanced Network Configuration".into(),
            program: Program::Installed("/usr/bin/nm-connection-editor".into()),
            package: Some("network-manager-applet".into()),
        }
    }

    /// Look at process `pid`. Read once per request.
    pub fn read(pid: u32) -> Self {
        let program = process::program(pid);
        let own = match &program {
            Program::Installed(path) | Program::Replaced(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Program::Other(_) | Program::Unknown => None,
        };
        let name = own
            .or_else(|| process::program_name(pid))
            .unwrap_or_default();
        let applications = canopa_apps::discover_choice_metadata().unwrap_or_default();
        Self {
            name: application_name(&applications, &name).unwrap_or(name),
            program,
            package: None,
        }
    }

    /// The file to look up in the package database.
    pub fn installed(&self) -> Option<&std::path::Path> {
        match &self.program {
            Program::Installed(path) => Some(path),
            _ => None,
        }
    }

    fn requester(&self) -> Requester {
        let path = match &self.program {
            Program::Installed(path) | Program::Replaced(path) | Program::Other(path) => {
                // A path cannot draw outside its line.
                Some(path.to_string_lossy().replace(char::is_control, " "))
            }
            Program::Unknown => None,
        };
        let claim = || {
            if self.name.is_empty() {
                fl!("polkit-program-unexplained")
            } else {
                fl!("polkit-program-claims", name = self.name.as_str())
            }
        };
        match &self.program {
            Program::Installed(file) => Requester {
                title: self.name.clone(),
                note: if process::runs_scripts(file) {
                    fl!("polkit-program-scripts")
                } else if let Some(package) = &self.package {
                    fl!("polkit-program-package", package = package.as_str())
                } else {
                    fl!("polkit-program-installed")
                },
                path,
                warning: false,
            },
            Program::Replaced(_) => Requester {
                title: self.name.clone(),
                note: fl!("polkit-program-replaced"),
                path,
                warning: false,
            },
            Program::Other(_) => Requester {
                title: fl!("polkit-program-other"),
                note: claim(),
                path,
                warning: true,
            },
            Program::Unknown => Requester {
                title: fl!("polkit-program-unknown"),
                note: claim(),
                path,
                warning: true,
            },
        }
    }

    /// Everything the card shows, for the details and for screen readers.
    fn lines(&self) -> String {
        let requester = self.requester();
        [
            Some(requester.title),
            requester.path,
            Some(requester.note).filter(|note| !note.is_empty()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
    }
}

/// The display name of the desktop entry whose program is `program`.
pub fn application_name(
    applications: &[canopa_apps::DesktopApplication],
    program: &str,
) -> Option<String> {
    applications
        .iter()
        .find(|app| {
            app.exec_program.as_deref() == Some(program)
                || app.startup_wm_class.as_deref() == Some(program)
        })
        .map(|app| {
            app.name
                .chars()
                .filter(|c| !c.is_control())
                .take(48)
                .collect()
        })
        .filter(|name: &String| !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn controller() -> Controller {
        let (settings, _) = crate::config::load(&canopa_config::Request::Defaults).unwrap();
        let mut controller = Controller::preview(&settings).unwrap();
        controller.accounts.clear();
        // What polkit asks does not follow the language another test selects.
        controller.first_prompt.as_mut().unwrap().text = "Password:".into();
        controller.refresh();
        controller
    }

    /// Changes the process-wide selection; restores English even on panic.
    struct French(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for French {
        fn drop(&mut self) {
            canopa_i18n::select(canopa_i18n::Selection::default());
        }
    }
    /// Held by tests that depend on the language.
    fn language() -> std::sync::MutexGuard<'static, ()> {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        SERIAL.lock().unwrap_or_else(|poison| poison.into_inner())
    }
    fn french() -> French {
        let guard = language();
        let fr: canopa_i18n::LanguageIdentifier = "fr".parse().unwrap();
        canopa_i18n::select(canopa_i18n::Selection {
            languages: canopa_i18n::negotiate(std::slice::from_ref(&fr)),
            time: fr.clone(),
            numbers: fr,
            pseudo: false,
        });
        French(guard)
    }

    #[test]
    fn dialog_labels_are_translated_and_the_account_is_data() {
        let _french = french();
        let (settings, _) = crate::config::load(&canopa_config::Request::Defaults).unwrap();
        let c = Controller::preview(&settings).unwrap();
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(panel.heading, c.description);
        assert_eq!(panel.account.as_deref(), Some("Alex Morgan"));
        assert_eq!(c.ui.custom["account"], "Compte\u{a0}: Alex Morgan");
        let labels: Vec<_> = c.ui.controls.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["Détails de la demande", "Annuler", "Autoriser"]);
    }
    #[test]
    fn a_request_too_long_for_a_heading_is_whole_in_the_details() {
        let mut c = controller();
        c.description = "Authentication is needed to change this. ".repeat(6);
        c.refresh();
        let heading = |c: &Controller| c.ui.authentication_panel.as_ref().unwrap().heading.clone();
        assert_ne!(heading(&c), c.description.trim());
        c.details();
        let facts = &c.ui.authentication_panel.as_ref().unwrap().facts;
        assert_eq!(facts[0].1, c.description);
    }
    #[test]
    fn metadata_never_adds_an_identity_or_changes_its_uid() {
        let mut c = controller();
        let uid = c.selected_uid().unwrap();
        let data = |uid, name: &str| crate::identity::Identity {
            uid,
            username: "alice".into(),
            name: name.into(),
            rgba: None,
        };
        let foreign = uid.wrapping_add(1);
        c.identity(foreign, Some(data(foreign, "Foreign")));
        assert_eq!(c.unknown_uid(), Some(uid));
        c.identity(uid, Some(data(uid, "Alice Example")));
        assert_eq!(c.unknown_uid(), None);
        assert!(c.ui.username.contains("Alice Example"));
        assert_eq!(c.selected_uid(), Some(uid));
        c.event(Event::Closed {
            generation: c.generation,
        });
        c.identity(uid, Some(data(uid, "Stale")));
        assert!(c.ui.username.is_empty());
    }
    #[test]
    fn fresh_prompts_clear_input_and_closed_or_cancelled_requests_cannot_be_resurrected() {
        let mut c = controller();
        c.input("private password");
        c.event(Event::Prompt {
            generation: 1,
            serial: 2,
            text: "One-time code".into(),
            echo: true,
        });
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.prompt.as_ref().unwrap().echo);
        c.input("123456");
        c.event(Event::Prompt {
            generation: 1,
            serial: 3,
            text: "Password:".into(),
            echo: false,
        });
        c.ui.toggle_reveal();
        assert!(c.ui.revealed());
        c.cancel();
        assert!(c.ui.secret.is_empty());
        c.event(Event::Prompt {
            generation: 1,
            serial: 4,
            text: "stale".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Cancelling);
        c.event(Event::Closed { generation: 1 });
        assert_eq!(c.phase, Phase::Idle);
        c.event(Event::Prompt {
            generation: 1,
            serial: 5,
            text: "stale".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Idle);
        c.event(Event::Begin {
            generation: 2,
            action: "org.test.second".into(),
            message: "Second request".into(),
            subject_pid: None,
            uids: vec![0, 1000],
            selected: 0,
        });
        c.event(Event::Closed { generation: 1 });
        assert!(c.active());
        // The same number as the prompt that was revealed.
        c.event(Event::Prompt {
            generation: 2,
            serial: 3,
            text: "Password:".into(),
            echo: false,
        });
        c.input("new");
        assert!(!c.ui.revealed());
        c.event(Event::Prompt {
            generation: 1,
            serial: 100,
            text: "stale".into(),
            echo: true,
        });
        assert_eq!(c.ui.secret.text(), "new");
    }
    #[test]
    fn switching_identity_erases_input_and_rejects_old_prompt_serials() {
        let mut c = controller();
        c.uids = vec![0, 1000];
        c.input("must be erased");
        c.select(1);
        assert!(c.ui.secret.is_empty());
        assert_eq!(c.phase, Phase::Waiting);
        c.event(Event::Prompt {
            generation: 1,
            serial: 1,
            text: "old".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Waiting);
        c.event(Event::Prompt {
            generation: 1,
            serial: 3,
            text: "new".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Prompt);
        // Nor is it asked what this one was.
        c.select(0);
        assert!(c.prompt.as_ref().unwrap().is_password());
        c.select(1);
        // Another account does not wait for this one's fingerprint.
        c.converse();
        c.prompt = None;
        c.first_prompt = None;
        c.event(Event::Info {
            generation: 1,
            text: "Place your finger on the reader".into(),
            error: false,
        });
        c.select(0);
        assert_eq!(c.selected, 0);
        // Nor was a finger a wrong password.
        c.event(Event::Failed { generation: 1 });
        assert_ne!(c.notice, fl!("polkit-failed"));
    }
    #[test]
    fn request_details_are_listed_without_secret_content_or_authentication_submission() {
        let mut c = controller();
        c.description = "a".repeat(512);
        c.action = "org.test.action".into();
        c.prompt.as_mut().unwrap().text = "b".repeat(2048);
        c.input("private password");
        c.details();
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.prompt.is_none());
        assert!(
            c.ui.custom
                .values()
                .all(|v| !v.contains("private password"))
        );
        let facts = &c.ui.authentication_panel.as_ref().unwrap().facts;
        assert!(facts.iter().any(|(_, value)| value == "org.test.action"));
        assert!(
            facts
                .iter()
                .all(|(_, value)| !value.contains("private password") && !value.contains("bbbb"))
        );
        c.input("cannot enter a password in details");
        assert!(c.ui.secret.is_empty());
        c.submit();
        assert_eq!(c.phase, Phase::Prompt);
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.prompt.is_some());
    }
    #[test]
    fn a_failure_keeps_the_field_and_sends_the_next_response_when_asked_again() {
        let mut c = controller();
        let (generation, serial) = (c.generation, c.serial);
        c.event(Event::Failed { generation });
        assert!(c.ui.failed && !c.ui.busy);
        assert!(
            c.ui.prompt.is_some(),
            "the field stays for the next attempt"
        );
        c.submit();
        assert!(c.ui.failed, "an empty response is not an attempt");
        // The next response can be typed and submitted at once.
        c.input("second attempt");
        assert!(!c.ui.failed, "typing starts a new attempt");
        c.submit();
        assert!(c.ui.busy);
        c.input("!");
        assert_eq!(c.ui.secret.text(), "second attempt");
        c.retry(generation, serial);
        assert_eq!(c.phase, Phase::Waiting);
        c.event(Event::Waiting {
            generation,
            serial: serial + 1,
            selected: 0,
        });
        assert_eq!(c.ui.secret.text(), "second attempt");
        c.event(Event::Prompt {
            generation,
            serial: serial + 2,
            text: "Password:".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Waiting, "the kept response was sent");
        // Only a same-length mask placeholder remains while polkit checks.
        assert_eq!(c.ui.secret.text(), "x".repeat("second attempt".len()));
    }
    #[test]
    fn a_response_being_typed_survives_the_next_prompt() {
        let mut c = controller();
        let (generation, serial) = (c.generation, c.serial);
        c.event(Event::Failed { generation });
        c.input("half");
        c.refresh();
        assert!(c.ui.toggle_reveal());
        c.retry(generation, serial);
        c.retry(generation, serial);
        assert_eq!(c.serial, serial + 1, "a failure is retried once");
        c.input("way");
        c.event(Event::Prompt {
            generation,
            serial: serial + 2,
            text: "Password:".into(),
            echo: false,
        });
        assert_eq!(c.phase, Phase::Prompt);
        assert_eq!(c.ui.secret.text(), "halfway");
        c.refresh();
        assert!(
            c.ui.revealed(),
            "the question it is typed for changes nothing"
        );
        // It never answers a question that would show it.
        c.event(Event::Failed { generation });
        c.input("secret");
        c.submit();
        c.event(Event::Prompt {
            generation,
            serial: c.serial + 1,
            text: "Username:".into(),
            echo: true,
        });
        assert_eq!(c.phase, Phase::Prompt);
        assert!(c.ui.secret.is_empty());
    }
    #[test]
    fn requesters_are_named_by_their_desktop_entry_or_program() {
        let _language = language();
        let editor = canopa_apps::DesktopApplication {
            id: "nm-connection-editor".into(),
            name: "Advanced Network Configuration".into(),
            exec_program: Some("nm-connection-editor".into()),
            ..Default::default()
        };
        let apps = [editor];
        assert_eq!(
            application_name(&apps, "nm-connection-editor").as_deref(),
            Some("Advanced Network Configuration")
        );
        assert_eq!(application_name(&apps, "pkexec"), None);
        let mut c = controller();
        let subject = |name: &str, program| Subject {
            name: name.into(),
            program,
            package: None,
        };
        let shown = |c: &Controller| {
            let panel = c.ui.authentication_panel.as_ref().unwrap();
            panel.requester.clone().unwrap()
        };
        let editor = Program::Installed("/usr/bin/nm-connection-editor".into());
        c.subject(
            c.generation,
            subject("Advanced Network Configuration", editor),
        );
        c.refresh();
        assert!(!shown(&c).warning && shown(&c).note == fl!("polkit-program-installed"));
        c.package(c.generation, "network-manager-applet".into());
        assert!(shown(&c).note.contains("network-manager-applet"));
        // A later request starts without the previous requester.
        c.package(c.generation + 1, "stale".into());
        assert!(!shown(&c).note.contains("stale"));

        // A script's interpreter is installed, which says nothing about the script.
        let python = Program::Installed("/usr/bin/python3.14".into());
        c.subject(c.generation, subject("python3.14", python));
        c.package(c.generation, "python".into());
        assert_eq!(shown(&c).note, fl!("polkit-program-scripts"));

        let copy = Program::Other("/home/alex/net-fix".into());
        c.subject(
            c.generation,
            subject("Advanced Network Configuration", copy),
        );
        c.refresh();
        assert!(shown(&c).warning);
        assert_eq!(shown(&c).title, fl!("polkit-program-other"));
        assert!(shown(&c).note.contains("Advanced Network Configuration"));
    }
}
