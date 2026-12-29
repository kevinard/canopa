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

pub struct Controller {
    pub ui: SessionView,
    pub request: Request,
    pub response: Option<Response>,
    heading: String,
    first: Option<Secret>,
    details: Option<usize>,
    selected: usize,
    pub revision: u64,
    pub pending: Option<crate::agent::Query>,
    checking: bool,
    quality: Option<i16>,
    /// The last rating shown, kept while the next answer is pending so the
    /// meter does not flicker between keystrokes.
    shown_quality: Option<i16>,
    generated: bool,
    revealed: bool,
    generated_seen: bool,
    checked: Option<(Secret, bool)>,
}
fn label(value: &str) -> String {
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
/// (translated) text, so this recognises the common verbs.
fn destructive(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "delete",
        "remove",
        "erase",
        "destroy",
        "permanently",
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
    ]
    .iter()
    .any(|verb| text.contains(verb))
}
/// GnuPG's generic rejection, "Bad Passphrase (try 2 of 3)", reads as the other
/// surfaces do, with the attempts left.
fn incorrect_passphrase(error: &str) -> Option<String> {
    let lower = error.trim().to_lowercase();
    let rest = lower
        .strip_prefix("bad passphrase")
        .or_else(|| lower.strip_prefix("bad pin"))?
        .trim();
    if rest.is_empty() {
        return Some(fl!("pinentry-incorrect-passphrase"));
    }
    let numbers: Vec<u32> = rest
        .trim_matches(|c| c == '(' || c == ')')
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    match numbers.as_slice() {
        [attempt, total] if attempt <= total => {
            let left = i64::from(total - attempt + 1);
            Some(fl!("pinentry-incorrect-passphrase-left", count = left))
        }
        _ => Some(fl!("pinentry-incorrect-passphrase")),
    }
}

/// GnuPG's English "Do you really want to permanently delete the X?" reads as a
/// statement under the "Delete secret key?" heading.
fn plain_deletion(text: &str) -> String {
    let trimmed = text.trim();
    let prefix = "Do you really want to permanently delete the ";
    match trimmed
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix('?'))
    {
        Some(target) if !target.contains('\n') => {
            format!("The {target} will be removed from this computer.")
        }
        _ => text.to_owned(),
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
fn excerpt(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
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
            choices: &[(7, Emblem::Key), (8, Emblem::Cycle)],
            utilities: &[4, 5],
            disclosure: Some(4),
            list_actions: false,
            checked_control: None,
            choice_details: Default::default(),
            requester: None,
            account: None,
            confirm_identity: false,
            facts: Vec::new(),
        });
        ui.secret = Secret::with_capacity(8193);
        // GnuPG's generic rejection reads as the other surfaces do.
        ui.message =
            incorrect_passphrase(&request.error).unwrap_or_else(|| excerpt(&request.error, 96));
        ui.failed = !request.error.is_empty();
        let selected = if request.kind == Kind::Confirm
            && (request.focus_cancel || destructive(&request.description))
        {
            3
        } else {
            2
        };
        let mut this = Self {
            ui,
            request,
            response: None,
            heading,
            first: None,
            details: None,
            selected,
            revision: 0,
            pending: None,
            checking: false,
            quality: None,
            shown_quality: None,
            generated: false,
            revealed: false,
            generated_seen: false,
            checked: None,
        };
        this.refresh();
        Ok(this)
    }
    pub fn refresh(&mut self) {
        self.ui.interaction_epoch = (self.revision, u64::from(self.checking));
        self.ui.busy = self.checking;
        self.ui.custom.clear();
        let fingerprint = self.request.description.lines().any(|line| {
            line.trim()
                .trim_end_matches(':')
                .eq_ignore_ascii_case("fingerprint")
        });
        let openpgp = fingerprint && self.request.title.to_ascii_lowercase().contains("openpgp");
        let destructive =
            self.request.kind == Kind::Confirm && destructive(&self.request.description);
        let description = self.request.description.to_lowercase();
        let names_key = description.contains("secret key") || description.contains("openpgp");
        let creating = self.request.kind == Kind::Pin
            && self.request.repeat.is_some()
            && self.first.is_none()
            && self.details.is_none();
        // A short request line becomes the subtitle instead of repeating the heading.
        let brief = creating
            && !self.request.description.contains('\n')
            && self.request.description.chars().count() <= 64;
        let panel = self.ui.authentication_panel.as_mut().expect("dialog panel");
        panel.emblem = if destructive {
            Emblem::Alert
        } else {
            Emblem::Key
        };
        panel.heading = match (
            self.details.is_some(),
            self.request.kind,
            self.first.is_some(),
        ) {
            (true, _, _) => fl!("pinentry-request-details"),
            (false, Kind::Pin, true) => fl!("pinentry-confirm-passphrase"),
            (false, Kind::Pin, false) if openpgp => fl!("pinentry-unlock-openpgp-key"),
            (false, Kind::Pin, false) if self.request.repeat.is_some() => {
                fl!("pinentry-create-passphrase")
            }
            (false, Kind::Pin, false) => fl!("pinentry-passphrase-required"),
            (false, Kind::Confirm, _) if destructive && names_key => fl!("pinentry-delete-key"),
            (false, Kind::Confirm, _) if destructive => fl!("pinentry-confirm-deletion"),
            (false, Kind::Confirm, _) => fl!("pinentry-confirmation-required"),
            (false, Kind::Message, _) => fl!("pinentry-message"),
        };
        // Who asked, when known; else an instruction or the dialog's name.
        let requester = self.request.requester.as_deref();
        panel.subtitle = match (
            self.details.is_some(),
            self.request.kind,
            self.first.is_some(),
        ) {
            (true, _, _) => String::new(),
            (false, Kind::Pin, true) => fl!("pinentry-subtitle-repeat"),
            (false, Kind::Confirm, _) if destructive => fl!("pinentry-subtitle-permanent"),
            (false, _, false) if requester.is_some() => {
                fl!(
                    "pinentry-requested-by",
                    name = requester.unwrap_or_default()
                )
            }
            (false, Kind::Pin, false) if openpgp => fl!("pinentry-subtitle-unlock"),
            (false, Kind::Pin, false) if self.request.repeat.is_some() => {
                fl!("pinentry-subtitle-new")
            }
            (false, Kind::Confirm, _) => fl!("pinentry-subtitle-confirm"),
            // A named frontend (the keyring) says who is asking.
            _ => self.heading.clone(),
        };
        // The fingerprint card already shows the key; details add only hints.
        let has_more = request_lines(&self.request.description).len() > 2
            || !self.request.title.is_empty() && !fingerprint
            || !self.request.quality_hint.is_empty()
            || !self.request.constraints_hint.is_empty()
            || !self.request.generate_hint.is_empty();
        panel.disclosure = (self.details.is_none() && has_more).then_some(4);
        panel.facts.clear();
        if self.details.is_some() {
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
                        self.request.constraints_hint.as_str(),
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
        if self.details.is_none() && !self.request.title.is_empty() {
            self.ui
                .custom
                .insert("subject".into(), excerpt(&self.request.title, 96));
        }
        self.ui.controls.clear();
        // As polkit does, the line under an unlock field says where the secret goes.
        if self.request.kind == Kind::Pin && self.request.repeat.is_none() && self.details.is_none()
        {
            self.ui
                .custom
                .insert("field-hint".into(), fl!("pinentry-field-hint"));
        }
        let description: Vec<_> = if self.details.is_some() || brief {
            Vec::new()
        } else if self.request.kind == Kind::Confirm {
            // A question is read whole; it is the dialog's content.
            request_lines(&typographic_quotes(&plain_deletion(
                &self.request.description,
            )))
            .into_iter()
            .take(8)
            .collect()
        } else {
            request_summary(&self.request.description)
        };
        for (index, chunk) in description.chunks(4).enumerate() {
            self.ui
                .custom
                .insert(format!("message-{index}"), chunk.join("\n"));
        }
        self.ui.hide_input = self.details.is_some() || self.request.kind != Kind::Pin;
        self.ui.primary_control =
            (self.details.is_none() && self.request.kind != Kind::Confirm).then_some(2);
        self.ui.prompt = if self.ui.hide_input {
            None
        } else {
            // GnuPG's own prompts are shown as sent; Canopa's fallback is translated.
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
                id: 1,
                text: excerpt(&label(&text), 96),
                echo: self.generated && self.revealed,
            })
        };
        if self.details.is_some() {
            self.ui
                .controls
                .push(Control::new(2, fl!("pinentry-details-back")).with_kind(ControlKind::Back));
            self.ui
                .controls
                .push(Control::new(3, label(&self.request.cancel)));
            panel_disclosure(&mut self.ui, Some(2));
        } else {
            // The default action sits last, at the trailing edge; Cancel before it.
            if self.request.kind != Kind::Message {
                self.ui
                    .controls
                    .push(Control::new(3, label(&self.request.cancel)));
            }
            if self.request.kind == Kind::Confirm && !self.request.notok.is_empty() {
                self.ui
                    .controls
                    .push(Control::new(6, label(&self.request.notok)));
            }
            let ok = label(&self.request.ok);
            let generic = ok.trim().eq_ignore_ascii_case("ok");
            let ok = match self.request.kind {
                Kind::Pin if generic && openpgp => fl!("pinentry-unlock"),
                Kind::Pin if generic => fl!("pinentry-default-ok"),
                _ => ok,
            };
            let mut accept = Control::new(2, ok);
            if destructive {
                accept = accept.with_kind(ControlKind::Destructive);
            }
            self.ui.controls.push(accept);
            if has_more {
                self.ui.controls.push(Control::new(
                    4,
                    if fingerprint {
                        fl!("pinentry-key-details")
                    } else {
                        fl!("pinentry-request-details")
                    },
                ));
            }
        }
        if self.details.is_none() && self.request.kind == Kind::Pin && self.first.is_none() {
            if let Some(label) = &self.request.generate {
                self.ui.controls.push(Control::new(7, label.clone()));
            }
            if self.generated {
                self.ui.controls.push(Control::new(
                    8,
                    if self.revealed {
                        fl!("pinentry-hide-generated")
                    } else {
                        fl!("pinentry-reveal-generated")
                    },
                ));
            }
        }
        for control in &mut self.ui.controls {
            if control.id == 2 || control.id == 7 || control.id == 8 {
                control.enabled = !self.checking;
            }
            // A new passphrase cannot be empty.
            if control.id == 2
                && self.request.kind == Kind::Pin
                && self.request.repeat.is_some()
                && self.details.is_none()
                && self.ui.secret.is_empty()
                && !self.generated
            {
                control.enabled = false;
            }
        }
        if self.ui.secret.is_empty() {
            self.shown_quality = None;
        }
        let rated = self.quality.or(self.shown_quality);
        let rating = self.request.quality.is_some()
            && self.request.kind == Kind::Pin
            && self.first.is_none()
            && self.details.is_none()
            && !self.ui.failed
            && !self.checking
            && !self.generated;
        if rating && rated.is_none() {
            // Reserve the meter and its line before typing, so nothing moves.
            self.ui.custom.insert("strength".into(), "0".into());
            if self.ui.message.is_empty() || self.ui.message == fl!("pinentry-strength-hint") {
                self.ui.message = fl!("pinentry-strength-hint");
            }
        }
        if let Some(quality) = rated.filter(|_| rating) {
            let name = self
                .request
                .quality
                .clone()
                .unwrap_or_else(|| fl!("pinentry-quality-name"));
            let _ = name;
            self.ui.message = match quality {
                ..0 => fl!("pinentry-strength-rejected"),
                0..30 => fl!("pinentry-strength-weak"),
                30..60 => fl!("pinentry-strength-fair"),
                60..85 => fl!("pinentry-strength-good"),
                _ => fl!("pinentry-strength-strong"),
            };
            self.ui.custom.insert(
                "strength".into(),
                format!("{}", (f32::from(quality) / 100.).clamp(-1., 1.)),
            );
        }
        for control in &mut self.ui.controls {
            if control.id == self.selected {
                control.selected = true;
            }
        }
    }
    pub fn cycle(&mut self) {
        let index = self
            .ui
            .controls
            .iter()
            .position(|c| c.id == self.selected)
            .unwrap_or(0);
        self.selected = self.ui.controls[(index + 1) % self.ui.controls.len()].id;
    }
    pub fn activate(&mut self) {
        self.action(self.selected);
    }
    pub fn action(&mut self, id: usize) {
        if self.response.is_some() {
            return;
        }
        if self.checking && id != 3 {
            return;
        }
        match id {
            7 if !self.checking
                && self.details.is_none()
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
                self.ui.message = fl!("pinentry-requesting-generated");
            }
            8 if self.generated => {
                self.revealed = !self.revealed;
                self.generated_seen = true;
            }
            2 if !self.checking => self.accept(),
            3 => self.finish(Response::Canceled),
            6 if self.request.kind == Kind::Confirm => self.finish(Response::NotConfirmed),
            4 => {
                self.clear_input();
                self.first = None;
                self.details = Some(0);
                self.selected = 2;
            }
            5 => {
                if let Some(page) = self.details {
                    self.details = Some(page);
                }
            }
            _ => {}
        }
        self.refresh();
    }
    fn accept(&mut self) {
        if self.details.take().is_some() {
            self.selected = 2;
            return;
        }
        if self.request.kind != Kind::Pin {
            self.finish(Response::Accepted);
            return;
        }
        if self.generated && !self.generated_seen {
            self.ui.message = fl!("pinentry-record-generated-first");
            return;
        }
        if self.request.repeat.is_some() {
            if let Some(first) = self.first.take() {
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
                self.ui.secret.clear();
                self.complete_pin(first, true);
            } else {
                self.first = Some(std::mem::replace(
                    &mut self.ui.secret,
                    Secret::with_capacity(8193),
                ));
                self.generated = false;
                self.revealed = false;
                self.generated_seen = false;
                self.changed();
                self.ui.message.clear();
                self.ui.failed = false;
            }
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
    fn forget_generation(&mut self) {
        if self.generated && !self.ui.failed {
            self.ui.message.clear();
        }
        self.generated = false;
        self.revealed = false;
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
            && self.details.is_none()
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
    fn complete_pin(&mut self, secret: Secret, repeated: bool) {
        self.forget_generation();
        if self.request.constraints {
            self.changed();
            self.checking = true;
            if secret.as_bytes().len() > 300 {
                self.checking = false;
                self.ui.failed = true;
                self.ui.message = fl!("pinentry-constraint-limit", limit = 300);
                return;
            }
            self.pending = Some(crate::agent::Query {
                revision: self.revision,
                kind: crate::agent::Kind::Check(Self::copy(&secret)),
            });
            self.checked = Some((secret, repeated));
            self.ui.message = fl!("pinentry-checking-requirements");
        } else {
            self.finish(Response::Pin { secret, repeated });
        }
    }
    pub fn inquiry_result(&mut self, revision: u64, answer: crate::agent::Answer) {
        if revision != self.revision || self.response.is_some() {
            return;
        }
        match answer {
            crate::agent::Answer::Quality(quality) => {
                self.quality = quality;
                if quality.is_some() {
                    self.shown_quality = quality;
                }
                if quality.is_none() {
                    self.ui.message = fl!("pinentry-quality-unavailable");
                }
            }
            crate::agent::Answer::Check(result) => {
                self.checking = false;
                if matches!(result, Ok(None)) {
                    if let Some((secret, repeated)) = self.checked.take() {
                        self.finish(Response::Pin { secret, repeated });
                    }
                } else {
                    self.checked = None;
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
                    self.revealed = false;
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
            && self.details.is_none()
            && self.response.is_none()
            && !self.checking
        {
            self.ui.secret.set_selection(anchor, cursor);
        }
    }
    pub fn edit(&mut self, edit: canopa_session_ui::secret::Edit) {
        if self.request.kind == Kind::Pin
            && self.details.is_none()
            && self.response.is_none()
            && !self.checking
        {
            let length = self.ui.secret.as_bytes().len();
            self.ui.secret.edit(edit);
            if self.ui.secret.as_bytes().len() != length {
                self.changed();
                if self.ui.secret.is_empty() {
                    self.forget_generation();
                }
            }
        }
    }
    pub fn input(&mut self, text: &str) {
        if self.request.kind != Kind::Pin
            || self.details.is_some()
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
            self.changed();
            if replaces_all {
                self.forget_generation();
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
    fn canopa_defaults_are_translated_and_agent_text_is_shown_as_sent() {
        let _french = french();
        let c = controller(Request::default());
        assert_eq!(c.ui.prompt.as_ref().unwrap().text, "Phrase secrète\u{a0}:");
        let labels: Vec<_> = c.ui.controls.iter().map(|c| c.label.as_str()).collect();
        // Cancel, then the default action at the trailing edge. A bare request
        // has no further details to offer.
        assert_eq!(labels, ["Annuler", "Continuer"]);
        assert!(c.ui.controls[1].selected);
        let c = controller(Request {
            prompt: "Passphrase:".into(),
            ok: "_Unlock".into(),
            ..Request::default()
        });
        assert_eq!(c.ui.prompt.as_ref().unwrap().text, "Passphrase:");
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
        c.action(8);
        c.action(8);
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
        c.action(2);
        assert!(c.response.is_none() && c.pending.is_none());
        c.action(8);
        assert!(c.ui.prompt.as_ref().unwrap().echo);
        c.action(8);
        assert!(!c.ui.prompt.as_ref().unwrap().echo);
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
    }
    #[test]
    fn repeat_mismatch_restarts_and_only_matching_pair_returns_a_secret() {
        let mut c = controller(Request {
            repeat: Some("Again:".into()),
            ..Request::default()
        });
        c.input("first");
        c.action(2);
        assert!(c.ui.secret.is_empty());
        c.input("wrong");
        c.action(2);
        assert!(c.response.is_none());
        assert!(c.ui.failed);
        assert!(c.first.is_none());
        c.input("second");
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
        assert_eq!(incorrect_passphrase("No secret key"), None);
    }
    #[test]
    fn confirmation_default_focus_and_details_cannot_submit_hidden_input() {
        let mut c = controller(Request {
            kind: Kind::Confirm,
            focus_cancel: true,
            ..Request::default()
        });
        c.input("discarded");
        assert!(c.ui.secret.is_empty());
        assert!(c.ui.hide_input);
        c.activate();
        assert!(matches!(c.response, Some(Response::Canceled)));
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
