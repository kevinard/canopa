use crate::protocol::{Kind, Request, Response};
use anyhow::Result;
use canopa_session_ui::{
    secret::Secret,
    settings::Settings,
    view::{
        AuthenticationPanel, Control, ControlKind, Emblem, Prompt, SessionView, request_lines,
        request_summary,
    },
};

const ACCEPT: usize = 2;
pub const CANCEL: usize = 3;
pub const DETAILS: usize = 4;
/// From the repeated entry to the first one.
const BACK: usize = 5;
const NOT_OK: usize = 6;
pub const GENERATE: usize = 7;

pub struct Controller {
    pub ui: SessionView,
    pub request: Request,
    pub response: Option<Response>,
    heading: String,
    first: Option<Secret>,
    details: bool,
    /// The keyboard focus to return to from the details.
    focus: Option<usize>,
    pub revision: u64,
    pub pending: Option<crate::agent::Query>,
    checking: bool,
    quality: Option<i16>,
    /// The last rating shown, kept while the next answer is pending so the
    /// meter does not flicker between keystrokes.
    shown_quality: Option<i16>,
    generated: bool,
    generated_seen: bool,
    checked: Option<(Secret, bool)>,
}
/// A label from the agent as it is shown. What GnuPG says when it has no
/// translation is said in Canopa's own words, in the person's language.
fn label(value: &str) -> String {
    match value {
        "Passphrase:" => return fl!("pinentry-default-prompt"),
        "Repeat:" => return fl!("pinentry-repeat-passphrase"),
        "Suggest" => return fl!("pinentry-generate"),
        "Delete key" => return fl!("pinentry-delete"),
        "_Cancel" | "Cancel" => return fl!("pinentry-default-cancel"),
        _ => {}
    }
    let mut result = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '_' {
            if let Some(next) = chars.next() {
                result.push(next);
            }
        } else if !c.is_control() {
            result.push(c);
        }
    }
    result
}
/// Whether a confirmation asks to destroy something. GnuPG sends its own
/// (translated) text, so this recognises the verbs of its translations.
fn destructive(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "delete",
        "remove",
        "erase",
        "destroy",
        "supprim",
        "effac",
        "lösch",
        "entfern",
        "elimin",
        "borrar",
        "cancella",
        "rimuov",
        "excluir",
        "удал",
        "حذف",
        "إزالة",
        "مسح",
        "smaza",
        "slett",
        "verwijder",
        "usuń",
        "usuną",
        "apagar",
        "silmek",
        "вилуч",
        "削除",
        "删除",
        "刪除",
    ]
    .iter()
    .any(|verb| text.contains(verb))
}
/// GnuPG's generic rejection, "Bad Passphrase (try 2 of 3)", reads as the other
/// surfaces do, with the attempts left. Anything else it says is kept.
fn incorrect_passphrase(error: &str) -> Option<String> {
    let lower = error.trim().to_lowercase();
    let (pin, rest) = match lower.strip_prefix("bad pin") {
        Some(rest) => (true, rest.trim()),
        None => (false, lower.strip_prefix("bad passphrase")?.trim()),
    };
    if rest.is_empty() {
        return Some(if pin {
            fl!("pinentry-incorrect-pin")
        } else {
            fl!("pinentry-incorrect-passphrase")
        });
    }
    let numbers: Vec<u32> = rest
        .trim_matches(|c| c == '(' || c == ')')
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    match numbers.as_slice() {
        [attempt, total] if attempt <= total => {
            let left = i64::from(total - attempt + 1);
            Some(if pin {
                fl!("pinentry-incorrect-pin-left", count = left)
            } else {
                fl!("pinentry-incorrect-passphrase-left", count = left)
            })
        }
        _ => None,
    }
}

/// Pair straight double quotes as typographic ones for display.
fn typographic_quotes(text: &str) -> String {
    let mut open = true;
    text.chars()
        .map(|c| {
            if c == '"' {
                let quote = if open { '“' } else { '”' };
                open = !open;
                quote
            } else {
                c
            }
        })
        .collect()
}
/// What the field shows at once; a longer passphrase scrolls in it.
const FIELD_CHARACTERS: usize = 44;
/// The lines of a description, without the blank ones between them.
fn paragraphs(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect()
}
fn excerpt(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}
/// Whether GnuPG asks to unlock a key, in the languages Canopa and GnuPG share.
/// It words importing, exporting and changing one the same way otherwise.
fn unlocks(instruction: &str) -> bool {
    ["to unlock", "pour déverrouiller"]
        .iter()
        .any(|words| instruction.contains(words))
}
/// The secret key a GnuPG request is about.
struct Key {
    /// What GnuPG asks about it, as a heading.
    instruction: String,
    /// "Alex Morgan · alex@example.org · 255-bit EDDSA key".
    subject: String,
    /// In groups of four digits.
    id: String,
}
/// Every language GnuPG speaks names a key the same way under its instruction:
/// the quoted user ID, then "255-bit EDDSA key, ID 0123456789ABCDEF,".
fn openpgp_key(description: &str) -> Option<Key> {
    let lines = paragraphs(description);
    let [instruction, user, key, ..] = lines.as_slice() else {
        return None;
    };
    let user = user.strip_prefix('"')?.strip_suffix('"')?;
    let id = key
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|word| word.strip_prefix("0x").unwrap_or(word))
        .find(|word| word.len() == 16 && word.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
    let id: Vec<char> = id.chars().collect();
    let id: Vec<String> = id.chunks(4).map(|group| group.iter().collect()).collect();
    // Its algorithm is in the details, with all that GnuPG says.
    let subject = match user.rsplit_once(" <") {
        Some((name, mail)) => format!("{name} · {}", mail.trim_end_matches('>')),
        None => user.to_owned(),
    };
    // Some translations keep the console's "(y/N)" after the question.
    let instruction = match instruction.rsplit_once(" (") {
        Some((question, answers)) if answers.contains('/') => question,
        _ => instruction,
    };
    let instruction = instruction.trim_end_matches([' ', '\u{a0}', ':', '：']);
    // GnuPG writes a question's mark on a line of its own, after the key.
    let asks = lines.last().is_some_and(|line| line.trim() == "?") && !instruction.ends_with('?');
    let mark = if asks { "?" } else { "" };
    Some(Key {
        instruction: format!("{}{mark}", excerpt(instruction, 160)),
        subject,
        id: id.join(" "),
    })
}
impl Controller {
    pub fn new(settings: &Settings, request: Request) -> Result<Self> {
        Self::new_named(settings, request, String::new())
    }

    pub(crate) fn new_named(
        settings: &Settings,
        request: Request,
        heading: String,
    ) -> Result<Self> {
        let mut ui = SessionView::new(settings, String::new())?;
        ui.authentication_panel = Some(AuthenticationPanel {
            height_reserve: 0.,
            heading: fl!("pinentry-passphrase-required"),
            subtitle: String::new(),
            emblem: Emblem::Key,
            dialog: true,
            choices: &[(GENERATE, Emblem::Key)],
            utilities: &[DETAILS, BACK],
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
        ui.secret = Secret::with_capacity(8193);
        // GnuPG's generic rejection reads as the other surfaces do.
        ui.message =
            incorrect_passphrase(&request.error).unwrap_or_else(|| excerpt(&request.error, 240));
        ui.failed = !request.error.is_empty();
        // Without a field the keyboard starts on a button: the safe one when
        // the question is about a key or destroying something, or when the
        // agent names both answers ("Take this one anyway" or "Enter new
        // passphrase").
        ui.set_focus(match request.kind {
            Kind::Pin => None,
            Kind::Confirm
                if request.focus_cancel
                    || destructive(&request.description)
                    || openpgp_key(&request.description).is_some() =>
            {
                Some(CANCEL)
            }
            Kind::Confirm if !request.notok.is_empty() => Some(NOT_OK),
            Kind::Confirm if request.own_cancel => Some(CANCEL),
            _ => Some(ACCEPT),
        });
        let mut this = Self {
            ui,
            request,
            response: None,
            heading,
            first: None,
            details: false,
            focus: None,
            revision: 0,
            pending: None,
            checking: false,
            quality: None,
            shown_quality: None,
            generated: false,
            generated_seen: false,
            checked: None,
        };
        this.refresh();
        Ok(this)
    }
    pub fn refresh(&mut self) {
        self.ui.interaction_epoch = (self.revision, u64::from(self.checking));
        self.ui.busy = self.checking;
        // A passphrase is checked where it was submitted, and generated where
        // it was asked for.
        self.ui.working = (self.checking && self.checked.is_none()).then_some(GENERATE);
        self.ui.custom.clear();
        let key = openpgp_key(&self.request.description);
        let openpgp = key.is_some();
        let repeats_entry = self.request.repeat.is_some();
        let unlocks = !repeats_entry && key.as_ref().is_some_and(|key| unlocks(&key.instruction));
        // Of a key's request only the instruction: an address can say "remove".
        let asked = (key.as_ref()).map_or(&self.request.description, |key| &key.instruction);
        let destructive = self.request.kind == Kind::Confirm && destructive(asked);
        let description = self.request.description.to_lowercase();
        let names_key = description.contains("secret key") || description.contains("openpgp");
        let creating =
            self.request.kind == Kind::Pin && self.request.repeat.is_some() && !self.details;
        // GnuPG's generic line only repeats the heading and its subtitle.
        let repeats = creating
            && matches!(
                &*description.split_whitespace().collect::<Vec<_>>().join(" "),
                "please enter the passphrase to protect your new key"
                    | "veuillez entrer la phrase secrète pour protéger la nouvelle clef"
            );
        let panel = self.ui.authentication_panel.as_mut().expect("dialog panel");
        panel.emblem = if destructive {
            Emblem::Alert
        } else {
            Emblem::Key
        };
        // A card's or token's; every language GnuPG speaks writes it so.
        let pin = self
            .request
            .prompt
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == "PIN");
        panel.heading = match (self.details, self.request.kind, self.first.is_some()) {
            (true, _, _) => fl!("pinentry-request-details"),
            (false, Kind::Pin, true) => fl!("pinentry-confirm-passphrase"),
            (false, Kind::Pin, false) if unlocks => fl!("pinentry-unlock-openpgp-key"),
            (false, Kind::Confirm, _) if destructive && names_key => fl!("pinentry-delete-key"),
            // The card says which key; the heading, what GnuPG asks about it.
            (false, _, false) if let Some(key) = &key => key.instruction.clone(),
            (false, Kind::Pin, false) if repeats_entry => fl!("pinentry-create-passphrase"),
            (false, Kind::Pin, false) if pin => fl!("pinentry-pin-required"),
            (false, Kind::Pin, false) => fl!("pinentry-passphrase-required"),
            (false, Kind::Confirm, _) if destructive => fl!("pinentry-confirm-deletion"),
            (false, Kind::Confirm, _) => fl!("pinentry-confirmation-required"),
            (false, Kind::Message, _) => fl!("pinentry-message"),
        };
        // Who asked, when known; else an instruction or the dialog's name.
        let requester = self.request.requester.as_deref();
        panel.subtitle = match (self.details, self.request.kind, self.first.is_some()) {
            (true, _, _) => String::new(),
            (false, Kind::Pin, true) if self.first.as_ref().is_some_and(Secret::is_empty) => {
                fl!("pinentry-subtitle-repeat-empty")
            }
            (false, Kind::Pin, true) if requester.is_none() => fl!("pinentry-subtitle-repeat"),
            (false, Kind::Confirm, _) if destructive => fl!("pinentry-subtitle-permanent"),
            (false, _, _) if requester.is_some() => {
                fl!(
                    "pinentry-requested-by",
                    name = requester.unwrap_or_default()
                )
            }
            (false, Kind::Pin, false) if openpgp && !repeats_entry => {
                fl!("pinentry-subtitle-unlock")
            }
            (false, Kind::Pin, false) if repeats_entry => {
                if description.contains("key") {
                    fl!("pinentry-subtitle-new")
                } else {
                    fl!("pinentry-subtitle-forgotten")
                }
            }
            (false, Kind::Confirm, _) => fl!("pinentry-subtitle-confirm"),
            // A named frontend (the keyring) says who is asking.
            _ => self.heading.clone(),
        };
        let lines = request_lines(&self.request.description).len();
        // The card with a title holds two lines; a description alone, more.
        let has_more = lines > if self.request.title.is_empty() { 5 } else { 2 }
            || !self.request.title.is_empty()
            || openpgp
            || !self.request.quality_hint.is_empty()
            || !self.request.constraints_hint.is_empty()
            || !self.request.constraints_hint_short.is_empty()
            || !self.request.generate_hint.is_empty();
        panel.disclosure = (!self.details && has_more).then_some(4);
        panel.facts.clear();
        if self.details {
            panel.facts = [
                (fl!("pinentry-fact-key"), self.request.title.clone()),
                (
                    fl!("pinentry-fact-request"),
                    self.request.description.clone(),
                ),
                (
                    fl!("pinentry-fact-requested-by"),
                    self.request.requester.clone().unwrap_or_default(),
                ),
                (
                    fl!("pinentry-fact-requirements"),
                    [
                        if self.request.constraints_hint.is_empty() {
                            self.request.constraints_hint_short.as_str()
                        } else {
                            self.request.constraints_hint.as_str()
                        },
                        self.request.quality_hint.as_str(),
                        self.request.generate_hint.as_str(),
                    ]
                    .iter()
                    .filter(|s| !s.trim().is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join("\n"),
                ),
            ]
            .into_iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .collect();
        }
        let subject = key.as_ref().map_or(&self.request.title, |key| &key.subject);
        if !self.details && !subject.is_empty() {
            self.ui
                .custom
                .insert("subject".into(), excerpt(subject, 96));
        }
        self.ui.controls.clear();
        // Rules the agent enforces come before it refuses a passphrase.
        let rules = Some(excerpt(self.request.constraints_hint_short.trim(), 96))
            .filter(|rules| !rules.is_empty() && self.first.is_none());
        let rated = self.request.quality.is_some()
            && self.request.kind == Kind::Pin
            && self.first.is_none()
            && !self.details
            && !self.generated;
        if self.request.kind == Kind::Pin
            && !self.details
            && let Some(rules) = &rules
        {
            self.ui.custom.insert("field-hint".into(), rules.clone());
        }
        let description: Vec<_> = if self.details || repeats {
            Vec::new()
        } else if let Some(key) = &key {
            vec![fl!("pinentry-key-id"), key.id.clone()]
        } else if self.request.kind == Kind::Confirm {
            // A question is read whole; it is the dialog's content.
            paragraphs(&typographic_quotes(&self.request.description))
        } else if !self.request.title.is_empty() {
            request_summary(&self.request.description)
        } else {
            paragraphs(&self.request.description)
        };
        for (index, chunk) in description.chunks(4).enumerate() {
            self.ui
                .custom
                .insert(format!("message-{index}"), chunk.join("\n"));
        }
        self.ui.hide_input = self.details || self.request.kind != Kind::Pin;
        self.ui.primary_control =
            (!self.details && self.request.kind != Kind::Confirm).then_some(2);
        // An unprotected key is the agent's to refuse.
        self.ui.accepts_empty = repeats_entry && self.first.as_ref().is_none_or(Secret::is_empty);
        self.ui.prompt = if self.ui.hide_input {
            None
        } else {
            let text = if self.first.is_some() {
                self.request
                    .repeat
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fl!("pinentry-repeat-passphrase"))
            } else {
                self.request.prompt.clone()
            };
            Some(Prompt {
                // The repeated entry is a question of its own, masked again.
                id: 1 + u64::from(self.first.is_some()),
                text: excerpt(&label(&text), 96),
                echo: false,
            })
        };
        if self.details {
            self.ui
                .controls
                .push(Control::new(2, fl!("pinentry-details-back")).with_kind(ControlKind::Back));
            self.ui
                .controls
                .push(Control::new(3, label(&self.request.cancel)));
            panel_disclosure(&mut self.ui, Some(2));
        } else {
            // In the order they are drawn: the disclosure at the start of the
            // footer, then Cancel, and the default action at the trailing edge.
            if self.first.is_some() {
                self.ui
                    .controls
                    .push(Control::new(BACK, fl!("pinentry-back")).with_kind(ControlKind::Back));
                panel_disclosure(&mut self.ui, Some(BACK));
            } else if has_more {
                self.ui.controls.push(Control::new(
                    DETAILS,
                    if openpgp {
                        fl!("pinentry-key-details")
                    } else {
                        fl!("pinentry-request-details")
                    },
                ));
            }
            if self.request.kind != Kind::Message {
                self.ui
                    .controls
                    .push(Control::new(3, label(&self.request.cancel)));
            }
            if self.request.kind == Kind::Confirm && !self.request.notok.is_empty() {
                self.ui
                    .controls
                    .push(Control::new(NOT_OK, label(&self.request.notok)));
            }
            let ok = label(&self.request.ok);
            let generic = ok.trim().eq_ignore_ascii_case("ok");
            let ok = match self.request.kind {
                Kind::Pin if generic && unlocks => fl!("pinentry-unlock"),
                Kind::Pin if generic => fl!("pinentry-default-ok"),
                _ => ok,
            };
            let mut accept = Control::new(2, ok);
            if destructive {
                accept = accept.with_kind(ControlKind::Destructive);
            }
            self.ui.controls.push(accept);
        }
        // Above the field, so Tab reaches it after going around the footer.
        if !self.details
            && self.request.kind == Kind::Pin
            && self.first.is_none()
            && let Some(generate) = &self.request.generate
        {
            let generate = excerpt(&label(generate), 96);
            self.ui.controls.push(Control::new(GENERATE, generate));
        }
        for control in &mut self.ui.controls {
            if matches!(control.id, ACCEPT | GENERATE | BACK | DETAILS) {
                control.enabled = !self.checking;
            }
        }
        if self.ui.secret.is_empty() {
            self.shown_quality = None;
        }
        if !rated {
            return;
        }
        // The meter and its line are there before typing, and stay during a
        // check and after a refusal, so nothing moves.
        let quality = self.quality.or(self.shown_quality);
        let speaks = !self.ui.failed && !self.checking;
        if quality.is_none() {
            self.ui.custom.insert("strength".into(), "0".into());
            // An emptied field has no verdict.
            if speaks
                && (self.ui.secret.is_empty()
                    || self.ui.message != fl!("pinentry-quality-unavailable"))
            {
                self.ui.message = fl!("pinentry-strength-hint");
            }
        }
        if let Some(quality) = quality {
            if speaks {
                self.ui.message = match quality {
                    ..0 => fl!("pinentry-strength-rejected"),
                    0..30 => fl!("pinentry-strength-weak"),
                    30..60 => fl!("pinentry-strength-fair"),
                    60..85 => fl!("pinentry-strength-good"),
                    _ => fl!("pinentry-strength-strong"),
                };
            }
            self.ui.custom.insert(
                "strength".into(),
                // Zero stands for "not rated"; the weakest shows one segment.
                match quality {
                    0 => "0.01".into(),
                    _ => format!("{}", (f32::from(quality) / 100.).clamp(-1., 1.)),
                },
            );
        }
    }
    /// Enter outside a button: the default action.
    pub fn activate(&mut self) {
        self.action(ACCEPT);
    }
    /// Escape leaves the details, returns from the repeated entry to the first
    /// one, then leaves the request.
    pub fn escape(&mut self) {
        if self.details {
            self.close_details();
            self.refresh();
        } else if self.first.is_some() {
            self.action(BACK);
        } else {
            self.dismiss();
        }
    }
    /// Leave without answering, as closing the window does. A message has no
    /// Cancel button, and can be left all the same.
    pub fn dismiss(&mut self) {
        if self.request.kind == Kind::Message && self.response.is_none() {
            self.finish(Response::Canceled);
        } else {
            self.action(CANCEL);
        }
    }
    pub fn showing_details(&self) -> bool {
        self.details
    }
    fn close_details(&mut self) {
        self.details = false;
        self.ui.set_focus(self.focus.take());
    }
    /// Show or mask what the field holds. A generated passphrase counts as
    /// written down once it has been shown.
    pub fn reveal(&mut self) {
        if self.ui.toggle_reveal() {
            if self.generated {
                self.generated_seen = true;
                self.ui.failed = false;
                self.ui.message = fl!("pinentry-record-revealed");
            }
            let count = self.ui.secret.grapheme_count();
            if self.generated && self.ui.revealed() && count > FIELD_CHARACTERS {
                self.ui.message = fl!("pinentry-generated-long", count = (count as i64));
            }
        }
    }
    pub fn action(&mut self, id: usize) {
        if self.response.is_some() {
            return;
        }
        // The keyboard and screen readers reach no more than the pointer does.
        self.refresh();
        if !self
            .ui
            .controls
            .iter()
            .any(|control| control.id == id && control.enabled)
        {
            return;
        }
        match id {
            GENERATE
                if !self.checking
                    && !self.details
                    && self.first.is_none()
                    && self.request.generate.is_some() =>
            {
                self.changed();
                self.forget_generation();
                self.ui.secret.clear();
                self.checking = true;
                self.pending = Some(crate::agent::Query {
                    revision: self.revision,
                    kind: crate::agent::Kind::Generate,
                });
                self.ui.failed = false;
                self.ui.message = fl!("pinentry-requesting-generated");
            }
            ACCEPT => self.accept(),
            CANCEL => self.finish(Response::Canceled),
            6 if self.request.kind == Kind::Confirm => self.finish(Response::NotConfirmed),
            BACK => {
                self.first = None;
                self.clear_input();
                self.ui.message.clear();
                self.ui.failed = false;
                self.ui.set_focus(None);
            }
            DETAILS => {
                self.clear_input();
                self.focus = self.ui.focused();
                self.details = true;
                self.ui.set_focus(Some(ACCEPT));
            }
            _ => {}
        }
        self.refresh();
    }
    fn accept(&mut self) {
        if self.details {
            self.close_details();
            return;
        }
        if self.request.kind != Kind::Pin {
            self.finish(Response::Accepted);
            return;
        }
        if self.generated && !self.generated_seen {
            self.ui.message = fl!("pinentry-record-generated-first");
            self.ui.failed = true;
            return;
        }
        if self.request.repeat.is_some() {
            if self.first.as_ref().is_some_and(|first| !first.is_empty())
                && self.ui.secret.is_empty()
            {
                // Nothing repeated yet: a second Enter keeps the first entry.
            } else if let Some(first) = self.first.take() {
                let mut difference = first.as_bytes().len() ^ self.ui.secret.as_bytes().len();
                for index in 0..first.as_bytes().len().max(self.ui.secret.as_bytes().len()) {
                    difference |= usize::from(
                        first.as_bytes().get(index).copied().unwrap_or(0)
                            ^ self.ui.secret.as_bytes().get(index).copied().unwrap_or(0),
                    );
                }
                if difference != 0 {
                    self.clear_input();
                    self.ui.message = excerpt(&self.request.repeat_error, 96);
                    self.ui.failed = true;
                    return;
                }
                // The agent accepted it before it was repeated.
                self.finish(Response::Pin {
                    secret: first,
                    repeated: true,
                });
            } else {
                // No passphrase is a choice, which GnuPG asks to confirm:
                // there is nothing to repeat. Others have it repeated.
                let repeated = self.ui.secret.is_empty() && self.request.confirms_empty;
                let secret = std::mem::replace(&mut self.ui.secret, Secret::with_capacity(8193));
                self.complete_pin(secret, repeated);
            }
        } else if self.ui.secret.is_empty() {
            // As on every other surface, an empty field is not an attempt.
        } else {
            let secret = std::mem::replace(&mut self.ui.secret, Secret::with_capacity(8193));
            self.complete_pin(secret, false);
        }
    }
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.quality = None;
        self.pending = None;
    }
    /// What the field holds is the person's own again: emptied, replaced, or
    /// changed once it had been shown.
    fn forget_generation(&mut self) {
        if self.generated {
            self.ui.failed = false;
            self.ui.message.clear();
        }
        self.generated = false;
        self.generated_seen = false;
    }
    fn copy(secret: &Secret) -> Secret {
        let mut copy = Secret::with_capacity(8193);
        copy.push(secret.text());
        copy
    }
    /// The current input revision, which agent answers must match.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn quality_query(&mut self) {
        if self.request.quality.is_some()
            && !self.checking
            && !self.details
            && self.first.is_none()
            && !self.ui.secret.is_empty()
            && !self.generated
        {
            self.pending = Some(crate::agent::Query {
                revision: self.revision,
                kind: crate::agent::Kind::Quality(Self::copy(&self.ui.secret)),
            });
        }
    }
    /// Take an entry the agent has no rule against: a new passphrase is asked
    /// for again, anything else is the answer.
    fn accepted(&mut self, secret: Secret, repeated: bool) {
        self.ui.secret.clear();
        if self.request.repeat.is_none() || repeated {
            self.finish(Response::Pin { secret, repeated });
            return;
        }
        self.first = Some(secret);
        self.ui.mask_response();
        self.ui.set_focus(None);
        self.changed();
        self.ui.message.clear();
        self.ui.failed = false;
    }
    /// A refused passphrase stays in the field, to be changed or typed over.
    fn put_back(&mut self, secret: Secret) {
        self.ui.secret = secret;
        self.ui
            .secret
            .edit(canopa_session_ui::secret::Edit::SelectAll);
    }
    fn complete_pin(&mut self, secret: Secret, repeated: bool) {
        self.forget_generation();
        if self.request.constraints {
            self.changed();
            self.checking = true;
            if secret.as_bytes().len() > 300 {
                self.checking = false;
                self.put_back(secret);
                self.ui.failed = true;
                self.ui.message = fl!("pinentry-constraint-limit", limit = 300);
                return;
            }
            self.pending = Some(crate::agent::Query {
                revision: self.revision,
                kind: crate::agent::Kind::Check(Self::copy(&secret)),
            });
            // The field keeps as many characters while the agent checks, so the
            // passphrase does not seem to vanish.
            let count = secret.grapheme_count().min(64);
            self.ui.secret.push(&"x".repeat(count));
            self.checked = Some((secret, repeated));
            self.ui.failed = false;
            self.ui.message = fl!("pinentry-checking-requirements");
        } else {
            self.accepted(secret, repeated);
        }
    }
    pub fn inquiry_result(&mut self, revision: u64, answer: crate::agent::Answer) {
        if revision != self.revision || self.response.is_some() {
            return;
        }
        match answer {
            crate::agent::Answer::Quality(quality) => {
                self.quality = quality;
                self.shown_quality = quality;
                if quality.is_none() {
                    self.ui.message = fl!("pinentry-quality-unavailable");
                }
            }
            crate::agent::Answer::Check(result) => {
                self.checking = false;
                if matches!(result, Ok(None)) {
                    if let Some((secret, repeated)) = self.checked.take() {
                        self.accepted(secret, repeated);
                    }
                } else {
                    if let Some((secret, _)) = self.checked.take() {
                        self.put_back(secret);
                    }
                    self.ui.failed = true;
                    self.ui.message = match result {
                        Ok(Some(reason)) => excerpt(&reason, 160),
                        _ => fl!("pinentry-check-failed"),
                    };
                }
            }
            crate::agent::Answer::Generated(secret) => {
                self.checking = false;
                self.ui.secret.clear();
                if let Some(secret) = secret {
                    self.ui.secret = secret;
                    self.generated = true;
                    self.ui.mask_response();
                    // Enter goes on with it rather than making another.
                    self.ui.set_focus(None);
                    self.ui.failed = false;
                    self.ui.message = fl!("pinentry-record-generated");
                } else {
                    self.ui.failed = true;
                    self.ui.message = fl!("pinentry-generate-failed");
                }
            }
        }
        self.refresh();
    }
    pub fn finish(&mut self, response: Response) {
        self.checking = false;
        self.clear_input();
        self.first = None;
        self.checked = None;
        self.pending = None;
        self.checking = false;
        self.response = Some(response);
    }
    pub fn clear_input(&mut self) {
        if self.checking {
            return;
        }
        self.ui.mask_response();
        self.changed();
        self.forget_generation();
        self.ui.secret.clear();
    }
    pub fn backspace(&mut self) {
        self.edit(canopa_session_ui::secret::Edit::Backspace);
    }
    pub fn select_input(&mut self, anchor: usize, cursor: usize) {
        if self.request.kind == Kind::Pin
            && !self.details
            && self.response.is_none()
            && !self.checking
        {
            self.ui.secret.set_selection(anchor, cursor);
        }
    }
    pub fn edit(&mut self, edit: canopa_session_ui::secret::Edit) {
        if self.request.kind == Kind::Pin
            && !self.details
            && self.response.is_none()
            && !self.checking
        {
            let length = self.ui.secret.as_bytes().len();
            self.ui.secret.edit(edit);
            if self.ui.secret.as_bytes().len() != length {
                self.retrying();
                self.changed();
                if self.ui.secret.is_empty() || self.generated_seen {
                    self.forget_generation();
                }
            }
        }
    }
    /// A new entry replaces what was said about the last one.
    fn retrying(&mut self) {
        if std::mem::take(&mut self.ui.failed) {
            self.ui.message.clear();
        }
    }
    pub fn input(&mut self, text: &str) {
        if self.request.kind != Kind::Pin
            || self.details
            || self.response.is_some()
            || self.checking
            || text.is_empty()
            || text.chars().any(char::is_control)
        {
            return;
        }
        if self.ui.secret.count()
            - self.ui.secret.text()[self.ui.secret.selection()]
                .chars()
                .count()
            + text.chars().count()
            > 2048
        {
            self.ui.message = fl!("pinentry-length-limit", limit = 2048);
            self.ui.failed = true;
        } else {
            let replaces_all = self.ui.secret.selection() == (0..self.ui.secret.as_bytes().len());
            self.ui.secret.push(text);
            self.retrying();
            self.changed();
            if replaces_all || self.generated_seen {
                self.forget_generation();
                self.shown_quality = None;
            }
        }
    }
}

fn panel_disclosure(ui: &mut SessionView, control: Option<usize>) {
    if let Some(panel) = ui.authentication_panel.as_mut() {
        panel.disclosure = control;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn controller(request: Request) -> Controller {
        let (settings, _) = crate::config::load(&canopa_config::Request::Defaults).unwrap();
        Controller::new(&settings, request).unwrap()
    }

    /// Changes the process-wide selection; restores English even on panic.
    struct French(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
    impl Drop for French {
        fn drop(&mut self) {
            canopa_i18n::select(canopa_i18n::Selection::default());
        }
    }
    /// English, serialized with the French tests that change the selection.
    fn english_guard() -> French {
        let guard = french();
        canopa_i18n::select(canopa_i18n::Selection::default());
        guard
    }
    fn french() -> French {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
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
    fn stock_labels_are_translated_and_other_agent_text_is_shown_as_sent() {
        let _french = french();
        let c = controller(Request::default());
        assert_eq!(c.ui.prompt.as_ref().unwrap().text, "Phrase secrète\u{a0}:");
        let labels: Vec<_> = c.ui.controls.iter().map(|c| c.label.as_str()).collect();
        // Cancel, then the default action at the trailing edge. A bare request
        // has no further details to offer.
        assert_eq!(labels, ["Annuler", "Continuer"]);
        let c = controller(Request {
            prompt: "Passphrase:".into(),
            ..Request::default()
        });
        assert_eq!(c.ui.prompt.as_ref().unwrap().text, "Phrase secrète\u{a0}:");
        let c = controller(Request {
            prompt: "Reset code:".into(),
            ok: "_Unlock".into(),
            ..Request::default()
        });
        assert_eq!(c.ui.prompt.as_ref().unwrap().text, "Reset code:");
        assert_eq!(
            c.ui.controls.iter().find(|c| c.id == 2).unwrap().label,
            "Unlock"
        );
        assert_eq!(
            c.ui.authentication_panel.as_ref().unwrap().heading,
            "Phrase secrète requise"
        );
    }
    #[test]
    fn generated_values_require_reveal_after_caret_changes_and_partial_edits() {
        use canopa_session_ui::secret::Edit;
        let mut c = controller(Request {
            generate: Some("Generate".into()),
            ..Default::default()
        });
        let generate = |c: &mut Controller| {
            c.action(7);
            let query = c.pending.take().unwrap();
            let mut secret = Secret::default();
            secret.push("unseen generated value");
            c.inquiry_result(
                query.revision,
                crate::agent::Answer::Generated(Some(secret)),
            );
        };
        generate(&mut c);
        c.edit(Edit::Left(false));
        c.edit(Edit::SelectAll);
        c.input("");
        c.action(2);
        assert!(
            c.response.is_none(),
            "caret/selection/empty input bypassed reveal"
        );
        c.edit(Edit::End(false));
        c.edit(Edit::Backspace);
        c.input("replacement suffix");
        c.action(2);
        assert!(c.response.is_none(), "partial edits bypassed reveal");
        c.refresh();
        c.reveal();
        c.reveal();
        c.action(2);
        assert!(matches!(c.response.take(), Some(Response::Pin { .. })));
        generate(&mut c);
        c.edit(Edit::SelectAll);
        c.input("entirely typed by the user");
        c.action(2);
        assert!(
            matches!(c.response.take(), Some(Response::Pin { secret, .. }) if secret.text()=="entirely typed by the user")
        );
        generate(&mut c);
        c.clear_input();
        c.input("fresh typed value");
        c.action(2);
        assert!(
            matches!(c.response.take(), Some(Response::Pin { secret, .. }) if secret.text()=="fresh typed value")
        );
        // Once it has been shown, a change makes it the person's own.
        generate(&mut c);
        c.refresh();
        c.reveal();
        c.edit(Edit::Backspace);
        assert!(!c.generated && c.ui.message.is_empty());
        c.action(2);
        assert!(matches!(c.response.take(), Some(Response::Pin { .. })));
    }
    #[test]
    fn agent_feedback_is_revision_scoped_and_generation_and_constraints_require_explicit_steps() {
        let mut c = controller(Request {
            quality: Some("Quality".into()),
            generate: Some("Generate".into()),
            constraints: true,
            ..Default::default()
        });
        c.input("old draft");
        c.quality_query();
        let old = c.pending.take().unwrap().revision;
        c.input(" edited");
        c.inquiry_result(old, crate::agent::Answer::Quality(Some(99)));
        assert!(c.quality.is_none());
        // A verdict stays while typing goes on, not for another passphrase.
        c.inquiry_result(c.revision, crate::agent::Answer::Quality(Some(99)));
        c.input("!");
        assert_eq!(c.shown_quality, Some(99));
        c.ui.secret.edit(canopa_session_ui::secret::Edit::SelectAll);
        c.input("n");
        assert!(c.shown_quality.is_none());
        c.ui.set_focus(Some(GENERATE));
        c.action(7);
        let generated = c.pending.take().unwrap().revision;
        c.inquiry_result(
            generated,
            crate::agent::Answer::Generated(Some(Controller::copy(&{
                let mut s = Secret::default();
                s.push("generated phrase");
                s
            }))),
        );
        assert_eq!(c.ui.focused(), None, "Enter goes on with it");
        c.action(2);
        assert!(c.response.is_none() && c.pending.is_none());
        c.reveal();
        assert!(c.ui.revealed());
        // Shown on screen only: assistive technology still gets a masked field.
        assert!(!c.ui.prompt.as_ref().unwrap().echo);
        c.reveal();
        assert!(!c.ui.revealed());
        c.action(2);
        let check = c.pending.take().unwrap();
        assert!(
            matches!(check.kind, crate::agent::Kind::Check(secret) if secret.text()=="generated phrase")
        );
        c.inquiry_result(
            check.revision,
            crate::agent::Answer::Check(Ok(Some("Agent refused this passphrase".into()))),
        );
        assert!(c.response.is_none() && c.ui.failed && c.checked.is_none());
        c.input("acceptable phrase");
        c.action(2);
        let check = c.pending.take().unwrap();
        assert!(c.response.is_none());
        c.inquiry_result(check.revision, crate::agent::Answer::Check(Ok(None)));
        assert!(
            matches!(c.response.take(), Some(Response::Pin {secret,..}) if secret.text()=="acceptable phrase")
        );
        c.inquiry_result(old, crate::agent::Answer::Generated(None));
        assert!(!c.generated);
        // A new passphrase is checked before it is repeated, and only then.
        let mut c = controller(Request {
            repeat: Some("Again:".into()),
            constraints: true,
            ..Default::default()
        });
        c.input("phrase");
        c.action(2);
        assert!(c.first.is_none());
        let check = c.pending.take().unwrap();
        let refused = crate::agent::Answer::Check(Ok(Some("Too short".into())));
        c.inquiry_result(check.revision, refused);
        assert!(c.ui.failed && c.ui.secret.text() == "phrase");
        c.action(2);
        let check = c.pending.take().unwrap();
        c.inquiry_result(check.revision, crate::agent::Answer::Check(Ok(None)));
        assert!(c.first.is_some() && c.response.is_none());
        c.input("phrase");
        c.action(2);
        assert!(matches!(
            c.response,
            Some(Response::Pin { repeated: true, .. })
        ));
    }
    #[test]
    fn a_new_passphrase_may_be_empty_and_says_what_is_asked() {
        let ask = |description: &str| {
            controller(Request {
                repeat: Some("Again:".into()),
                description: description.into(),
                ..Request::default()
            })
        };
        let mut c = ask("Please enter the passphrase to\nprotect your new key");
        assert!(!c.ui.custom.contains_key("message-0"));
        c.activate();
        assert!(matches!(
            c.response,
            Some(Response::Pin { ref secret, repeated: true }) if secret.is_empty()
        ));
        // Enter alone does not accept one the agent then warns about.
        let confirm = controller(Request {
            kind: Kind::Confirm,
            ok: "Take this one anyway".into(),
            cancel: "Enter new passphrase".into(),
            own_cancel: true,
            ..Request::default()
        });
        assert_eq!(confirm.ui.focused(), Some(CANCEL));
        // Who does not ask again has it repeated.
        let mut c = controller(Request {
            repeat: Some("Again:".into()),
            confirms_empty: false,
            ..Request::default()
        });
        c.activate();
        assert!(c.response.is_none() && c.first.is_some());
        c.activate();
        assert!(matches!(c.response, Some(Response::Pin { ref secret, .. }) if secret.is_empty()));
        // Any other request is shown, however short.
        let c = ask("Choose a passphrase for the backup");
        assert_eq!(
            c.ui.custom["message-0"],
            "Choose a passphrase for the backup"
        );
    }
    #[test]
    fn a_gnupg_key_is_recognized_in_every_language() {
        let _english = english_guard();
        let key = "\"Alex Morgan (work) <alex@example.org>\"\n255-bit EDDSA key, ID C6C41BA52B00921E,\ncreated 2024-03-02 (main key ID 45F4C6C41BA52B00).\n";
        let c = controller(Request {
            description: format!(
                "Please enter the passphrase to unlock the OpenPGP secret key:\n{key}"
            ),
            ok: "OK".into(),
            ..Request::default()
        });
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(panel.heading, "Unlock OpenPGP key");
        assert_eq!(
            c.ui.custom["subject"],
            "Alex Morgan (work) · alex@example.org"
        );
        assert_eq!(c.ui.custom["message-0"], "Key ID\nC6C4 1BA5 2B00 921E");
        let unlock = c.ui.controls.iter().find(|c| c.id == ACCEPT).unwrap();
        assert_eq!(unlock.label, "Unlock");
        // Deleting one is a warning, and anything else is said as GnuPG says it.
        let c = controller(Request {
            kind: Kind::Confirm,
            description: format!("選択したOpenPGP秘密鍵を本当に永久に削除しますか? (y/N) \n{key}"),
            ..Request::default()
        });
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(panel.heading, "Delete secret key?");
        assert!(matches!(panel.emblem, Emblem::Alert));
        assert_eq!(c.ui.focused(), Some(CANCEL));
        let c = controller(Request {
            kind: Kind::Confirm,
            description: "Trust this key?\n\"Bo <remove@example.org>\"\n255-bit EDDSA key, ID C6C41BA52B00921E,".into(),
            ..Request::default()
        });
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(panel.heading, "Trust this key?");
        assert!(matches!(panel.emblem, Emblem::Key));
        let c = controller(Request {
            description: format!(
                "Please enter the passphrase to import the OpenPGP secret key:\n{key}"
            ),
            ok: "OK".into(),
            ..Request::default()
        });
        let panel = c.ui.authentication_panel.as_ref().unwrap();
        assert_eq!(
            panel.heading,
            "Please enter the passphrase to import the OpenPGP secret key"
        );
        assert_eq!(c.ui.controls.last().unwrap().label, "Continue");
        let french = "Veuillez entrer la phrase secrète :\n\"Alex\"\n3072-bit RSA clef, ID 0xC6C41BA52B00921E,\ncréée 2024-03-02.";
        assert_eq!(openpgp_key(french).unwrap().subject, "Alex");
        assert!(openpgp_key("Unlock the card\nNumber: 0006\nHolder: Alex").is_none());
    }
    #[test]
    fn repeat_mismatch_restarts_and_only_matching_pair_returns_a_secret() {
        let mut c = controller(Request {
            repeat: Some("Again:".into()),
            ..Request::default()
        });
        c.input("first");
        c.reveal();
        c.action(2);
        assert!(c.ui.secret.is_empty());
        assert!(!c.ui.revealed(), "the repeated entry starts masked");
        c.activate();
        assert!(c.first.is_some(), "a second Enter keeps the first entry");
        c.escape();
        assert!(c.first.is_none() && c.response.is_none());
        c.input("first");
        c.action(2);
        c.input("wrong");
        c.action(2);
        assert!(c.response.is_none());
        assert!(c.ui.failed);
        assert!(c.first.is_none());
        c.input("second");
        assert!(!c.ui.failed, "typing again replaces the error");
        c.action(2);
        c.input("second");
        c.action(2);
        assert!(c.ui.secret.is_empty());
        assert!(
            matches!(c.response,Some(Response::Pin {ref secret,repeated:true}) if secret.text()=="second")
        );
    }
    #[test]
    fn long_unicode_input_is_bounded_and_cancellation_erases_both_entries() {
        let mut c = controller(Request {
            repeat: Some(String::new()),
            ..Request::default()
        });
        c.input(&"🔒".repeat(2048));
        assert_eq!(c.ui.secret.as_bytes().len(), 8192);
        c.input("x");
        assert_eq!(c.ui.secret.count(), 2048);
        assert!(c.ui.failed);
        c.action(2);
        c.input("other");
        c.action(3);
        assert!(c.first.is_none());
        assert!(c.ui.secret.is_empty());
    }
    #[test]
    fn rejections_read_as_incorrect_with_the_attempts_left() {
        let _english = english_guard();
        assert_eq!(
            incorrect_passphrase("Bad Passphrase (try 2 of 3)").as_deref(),
            Some("Incorrect passphrase. 2 attempts left.")
        );
        assert_eq!(
            incorrect_passphrase("Bad Passphrase").as_deref(),
            Some("Incorrect passphrase. Try again.")
        );
        assert_eq!(
            incorrect_passphrase("Bad PIN (try 3 of 3)").as_deref(),
            Some("Incorrect PIN. 1 attempt left.")
        );
        assert_eq!(incorrect_passphrase("Bad PIN; card blocked"), None);
        assert_eq!(incorrect_passphrase("No secret key"), None);
    }
    #[test]
    fn confirmation_default_focus_and_details_cannot_submit_hidden_input() {
        let mut c = controller(Request {
            kind: Kind::Confirm,
            focus_cancel: true,
            description: "context ".repeat(150),
            ..Request::default()
        });
        c.input("discarded");
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.hide_input);
        // Reading the details does not move the keyboard off the safe answer.
        c.action(DETAILS);
        c.action(ACCEPT);
        assert!(c.response.is_none());
        assert_eq!(c.ui.focused(), Some(CANCEL));
        let mut c = controller(Request {
            description: "context ".repeat(150),
            ..Request::default()
        });
        c.input("discarded");
        c.action(4);
        assert!(c.ui.secret.is_empty());
        c.input("ignored");
        c.action(2);
        assert!(c.response.is_none());
        assert!(c.ui.secret.is_empty());
        assert!(!c.ui.hide_input);
    }
    #[test]
    fn details_preserve_context_with_more_lines_than_the_visible_widgets() {
        let context: Vec<_> = (0..36).map(|i| format!("Context line {i:03}")).collect();
        let mut c = controller(Request {
            description: context.join("\n"),
            ..Request::default()
        });
        c.action(4);
        let mut visible = String::new();
        for (_, text) in &c.ui.authentication_panel.as_ref().unwrap().facts {
            visible.push_str(text);
            visible.push('\n');
        }
        for line in context {
            assert!(visible.contains(&line), "lost a request context line");
        }
    }
}
