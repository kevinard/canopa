//! Rich content as the Shell shows it, and its generation-scoped interactions.
//! The owner's domain keys remain opaque to Canopa Shell.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelAction, PanelContent, PanelInput, PanelItem,
};

use super::canopa_images::{PreparedAssets, References};
use canopa_panel_protocol::ProtocolError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanopaSnapshot {
    pub content: PanelContent,
    generation: u64,
    images: HashMap<String, iced::widget::image::Handle>,
    icons: HashMap<canopa_panel_protocol::PanelIcon, iced::widget::image::Handle>,
    affordances: Vec<(String, String)>,
    focused: Option<usize>,
    drafts: Drafts,
    /// Secret inputs shown in clear, by item id and input key.
    revealed: std::collections::HashSet<(String, String)>,
    /// Inputs typed into since this content arrived: their error is about
    /// earlier text, so it no longer shows.
    edited: std::collections::HashSet<(String, String)>,
    submission_error: Option<SubmissionFeedback>,
    /// The inputs opened after the content shown before, by item and key, even
    /// when that content had them too: they were closed in between.
    pub reopened: std::collections::HashSet<(String, String)>,
    /// Counts the host's own changes (typing, reveal), which redraw and
    /// re-describe the content without a new generation.
    local_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SubmissionFeedback {
    item: String,
    key: String,
    label: String,
    unavailable: bool,
}

/// What a keyboard affordance id names: a provider action, or an item input
/// (which the host owns until it is submitted).
enum Affordance {
    Action(InteractionEvent),
    /// An input, or (`reveal`) the button that shows a secret input's text.
    Field {
        item: String,
        key: String,
        reveal: bool,
    },
}

impl Affordance {
    fn parse(id: &str) -> Option<Self> {
        if let Ok((_, event)) = serde_json::from_str::<(u64, InteractionEvent)>(id) {
            return Some(Self::Action(event));
        }
        let (tag, _, item, key): (String, u64, String, String) = serde_json::from_str(id).ok()?;
        let reveal = match tag.as_str() {
            INPUT_TAG => false,
            REVEAL_TAG => true,
            _ => return None,
        };
        Some(Self::Field { item, key, reveal })
    }
}

const INPUT_TAG: &str = "input";
const REVEAL_TAG: &str = "reveal";

/// What is typed into each item input, by item id and input key. The host
/// keeps it and sends it only on submission; it never reaches a log.
#[derive(Clone, Default, PartialEq, Eq)]
struct Drafts(HashMap<(String, String), String>);

impl std::fmt::Debug for Drafts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set()
            .entries(self.0.keys().map(|(item, key)| (item, key, "[redacted]")))
            .finish()
    }
}

impl CanopaSnapshot {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn focus_action(&mut self, id: &str) -> bool {
        if self.action_inert(id) {
            return false;
        }
        let Some(index) = self
            .affordances
            .iter()
            .position(|(candidate, _)| candidate == id)
        else {
            return false;
        };
        self.focused = Some(index);
        true
    }

    /// Move keyboard focus, past inert actions.
    pub fn move_focus(&mut self, forward: bool) {
        let count = self.affordances.len();
        let mut index = self.focused;
        for _ in 0..count {
            let next = match (index, forward) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(index), true) => (index + 1) % count,
                (Some(index), false) => (index + count - 1) % count,
            };
            index = Some(next);
            if !self.action_inert(&self.affordances[next].0) {
                self.focused = index;
                return;
            }
        }
        self.focused = None;
    }

    /// Whether a row with a field is busy trying what was typed.
    pub fn input_busy(&self) -> bool {
        self.inputs().any(|(item, _)| item.busy)
    }

    /// Whether an operation on a row is in progress (a network joining): the
    /// panel is held until it ends, so every action is inert.
    pub fn held(&self) -> bool {
        self.content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .any(|item| item.busy)
    }

    /// Whether `id` is an action that does nothing now, drawn disabled,
    /// skipped by the keyboard and disabled for assistive technology: every
    /// action while the panel is [held](Self::held), and a submit action
    /// whose text cannot be submitted yet. Fields and the eye stay focusable.
    pub fn action_inert(&self, id: &str) -> bool {
        matches!(Affordance::parse(id), Some(Affordance::Action(_)))
            && (self.held() || self.input_for(id).is_some() && self.submission(id).is_none())
    }
    pub fn focused_action_id(&self) -> Option<&str> {
        self.focused
            .and_then(|index| self.affordances.get(index))
            .map(|(id, _)| id.as_str())
    }
    pub fn focused_label(&self) -> Option<&str> {
        self.focused
            .and_then(|index| self.affordances.get(index))
            .map(|(_, label)| label.as_str())
    }
    /// Keep keyboard focus on the same declared action after a live update,
    /// while retaining the new generation's protection against stale events.
    /// When the focused action is gone (a row collapsed), focus falls back
    /// to its row's main action, so Escape in a field returns to the row.
    pub fn preserve_focus_from(&mut self, previous: &Self) {
        let Some(previous) = previous.focused_action_id() else {
            return;
        };
        let (target, item) = match Affordance::parse(previous) {
            Some(Affordance::Field { item, key, reveal }) => {
                let same = self
                    .inputs()
                    .find(|(candidate, input)| candidate.id == item && input.key == key)
                    .map(|(candidate, input)| {
                        if reveal {
                            self.reveal_focus_id(&candidate.id, input)
                        } else {
                            self.input_focus_id(&candidate.id, input)
                        }
                    });
                if let Some(id) = same {
                    self.focus_action(&id);
                    return;
                }
                (None, Some(item))
            }
            Some(Affordance::Action(event)) => {
                let item = match &event {
                    InteractionEvent::Invoke {
                        target: InteractionTarget::Item { id },
                        ..
                    } => Some(id.clone()),
                    _ => None,
                };
                (Some(event), item)
            }
            None => return,
        };
        self.focused = target.and_then(|target| {
            self.affordances.iter().position(|(id, _)| {
                matches!(Affordance::parse(id), Some(Affordance::Action(event)) if event == target)
            })
        });
        if self.focused.is_none()
            && let Some(item) = item
            && let Some(primary) = self
                .content
                .sections
                .iter()
                .flat_map(|section| &section.items)
                .find(|candidate| candidate.id == item)
                .and_then(|row| row.actions.iter().find(|action| action.primary))
        {
            let id = self.action_id(InteractionTarget::Item { id: item }, primary);
            self.focus_action(&id);
        }
    }
    pub fn image(&self, path: &str) -> Option<&iced::widget::image::Handle> {
        self.images.get(path)
    }
    pub fn icon(
        &self,
        icon: &canopa_panel_protocol::PanelIcon,
    ) -> Option<&iced::widget::image::Handle> {
        self.icons.get(icon)
    }
    pub fn action_id(&self, target: InteractionTarget, action: &PanelAction) -> String {
        serde_json::to_string(&(
            self.generation,
            InteractionEvent::Invoke {
                target,
                action_key: action.key.clone(),
                value: action.value.clone(),
            },
        ))
        .expect("protocol values are JSON serializable")
    }

    /// Whether `id` is an action that closes the panel once it is sent
    /// ([`PanelAction::dismiss`]).
    pub fn dismisses(&self, id: &str) -> bool {
        let content = self
            .content
            .actions
            .iter()
            .map(|action| (InteractionTarget::Content, action));
        let items = self.content.sections.iter().flat_map(|section| {
            section.items.iter().flat_map(|item| {
                item.actions.iter().map(|action| {
                    (
                        InteractionTarget::Item {
                            id: item.id.clone(),
                        },
                        action,
                    )
                })
            })
        });
        content
            .chain(items)
            .any(|(target, action)| action.dismiss && self.action_id(target, action) == id)
    }

    pub fn slider_id(&self, item: &str, slider: &canopa_panel_protocol::PanelSlider) -> String {
        self.action_id(
            InteractionTarget::Item { id: item.into() },
            &PanelAction {
                request_activation_token: false,
                destructive: false,
                pressed: None,
                secondary: false,
                primary: false,
                symbol: None,
                dismiss: false,
                detail: None,
                key: slider.key.clone(),
                label: slider.label.clone(),
                value: None,
            },
        )
    }

    pub fn slider(&self, id: &str) -> Option<&canopa_panel_protocol::PanelSlider> {
        let (
            generation,
            InteractionEvent::Invoke {
                target: InteractionTarget::Item { id },
                action_key,
                value,
            },
        ): (u64, InteractionEvent) = serde_json::from_str(id).ok()?
        else {
            return None;
        };
        if generation != self.generation || value.is_some() {
            return None;
        }
        self.content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .find(|item| item.id == id)?
            .slider
            .as_ref()
            .filter(|slider| slider.key == action_key)
    }
}

impl CanopaSnapshot {
    /// The items that carry an input, with it.
    fn inputs(&self) -> impl Iterator<Item = (&PanelItem, &PanelInput)> {
        self.content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| item.input.as_ref().map(|input| (item, input)))
    }

    /// The id that submits an item's input: the same as an item action with
    /// the input's key and no value, so Enter and that button agree.
    pub fn input_id(&self, item: &str, input: &PanelInput) -> String {
        self.action_id(
            InteractionTarget::Item { id: item.into() },
            &PanelAction::new(input.key.clone(), input.label.clone()),
        )
    }

    /// The keyboard affordance of an item's input, distinct from its submit
    /// action.
    pub fn input_focus_id(&self, item: &str, input: &PanelInput) -> String {
        serde_json::to_string(&(INPUT_TAG, self.generation, item, &input.key))
            .expect("strings serialize")
    }

    /// The item and key of the input keyboard focus is on.
    pub fn focused_input(&self) -> Option<(String, String)> {
        match Affordance::parse(self.focused_action_id()?)? {
            Affordance::Field {
                item,
                key,
                reveal: false,
            } => Some((item, key)),
            _ => None,
        }
    }

    /// The item the focused affordance belongs to, if any.
    pub fn focused_item(&self) -> Option<String> {
        match Affordance::parse(self.focused_action_id()?)? {
            Affordance::Field { item, .. } => Some(item),
            Affordance::Action(InteractionEvent::Invoke {
                target: InteractionTarget::Item { id },
                ..
            }) => Some(id),
            Affordance::Action(_) => None,
        }
    }

    /// The keyboard affordance of a secret input's reveal button.
    pub fn reveal_focus_id(&self, item: &str, input: &PanelInput) -> String {
        serde_json::to_string(&(REVEAL_TAG, self.generation, item, &input.key))
            .expect("strings serialize")
    }

    /// The input whose reveal button `id` names, as its input id.
    pub fn reveal_input(&self, id: &str) -> Option<String> {
        match Affordance::parse(id)? {
            Affordance::Field {
                item,
                key,
                reveal: true,
            } => self
                .inputs()
                .find(|(candidate, input)| candidate.id == item && input.key == key)
                .map(|(candidate, input)| self.input_id(&candidate.id, input)),
            _ => None,
        }
    }

    /// Whether the text typed into an input can be submitted yet. While a
    /// closed field is held, no other can be: its text has to be dismissed.
    pub fn can_submit(&self, item: &str, key: &str) -> bool {
        self.submission_error
            .as_ref()
            .is_none_or(|feedback| !feedback.unavailable)
            && self
                .inputs()
                .find(|(candidate, input)| candidate.id == item && input.key == key)
                .is_some_and(|(_, input)| input.accepts(self.draft(item, key)))
    }

    /// The field's feedback and whether it describes a rejected submission.
    pub fn input_feedback<'a>(
        &'a self,
        item: &str,
        input: &'a PanelInput,
    ) -> Option<(&'a str, bool)> {
        if let Some(feedback) = self.submission_feedback(item, &input.key) {
            return Some((&feedback.label, true));
        }
        if let Some(error) = input.error.as_deref()
            && self.shows_error(item, &input.key)
        {
            return Some((error, true));
        }
        let draft = self.draft(item, &input.key);
        if !draft.is_empty() && draft.len() < usize::from(input.min_bytes) {
            return input.too_short.as_deref().map(|message| (message, false));
        }
        None
    }

    fn submission_feedback(&self, item: &str, key: &str) -> Option<&SubmissionFeedback> {
        self.submission_error
            .as_ref()
            .filter(|feedback| feedback.item == item && feedback.key == key)
    }

    /// Whether an input takes no typing: unavailable, or its row busy trying
    /// what was typed (the eye still works).
    pub fn input_read_only(&self, item: &str, key: &str) -> bool {
        self.input_unavailable(item, key)
            || self.inputs().any(|(candidate, input)| {
                candidate.id == item && input.key == key && candidate.busy
            })
    }

    pub fn input_unavailable(&self, item: &str, key: &str) -> bool {
        self.submission_feedback(item, key)
            .is_some_and(|feedback| feedback.unavailable)
    }

    pub fn rejected_input(&self) -> Option<(&str, &str)> {
        self.submission_error
            .as_ref()
            .map(|feedback| (feedback.item.as_str(), feedback.key.as_str()))
    }

    pub fn contains_input(&self, item: &str, key: &str) -> bool {
        self.inputs()
            .any(|(candidate, input)| candidate.id == item && input.key == key)
    }

    pub fn set_submission_error(
        &mut self,
        item: &str,
        key: &str,
        label: String,
        unavailable: bool,
    ) {
        self.submission_error = Some(SubmissionFeedback {
            item: item.to_owned(),
            key: key.to_owned(),
            label,
            unavailable,
        });
        self.local_revision += 1;
    }

    /// Forget a field kept by
    /// [`retain_unavailable_input`](Self::retain_unavailable_input), with its
    /// text: the next content may have a field of the same name.
    pub fn dismiss_unavailable_input(&mut self) {
        if let Some(feedback) = self.submission_error.take() {
            let input = (feedback.item, feedback.key);
            self.drafts.0.remove(&input);
            self.revealed.remove(&input);
        }
    }

    /// A replacement retired a field while it was being submitted. Keep its
    /// row with a read-only draft and a host-owned dismissal.
    pub fn retain_unavailable_input(
        &mut self,
        previous: &Self,
        item: &str,
        key: &str,
        cancel_label: String,
    ) {
        let Some((row, input)) = previous
            .inputs()
            .find(|(candidate, input)| candidate.id == item && input.key == key)
        else {
            return;
        };
        let mut input = input.clone();
        // This action is only present in the host's copy of the document.
        let cancel = if key == "dismiss" {
            "cancel"
        } else {
            "dismiss"
        };
        input.cancel = Some(cancel.into());
        let held = PanelItem {
            id: row.id.clone(),
            title: row.title.clone(),
            symbol: row.symbol.clone(),
            badge: row.badge.clone(),
            input: Some(input),
            actions: vec![PanelAction::new(cancel, cancel_label)],
            ..Default::default()
        };
        if let Some(row) = self
            .content
            .sections
            .iter_mut()
            .flat_map(|section| &mut section.items)
            .find(|row| row.id == item)
        {
            *row = held;
        } else if let Some(section) = self.content.sections.first_mut() {
            section.items.push(held);
        } else {
            self.content
                .sections
                .push(canopa_panel_protocol::PanelSection {
                    id: "unavailable-input".into(),
                    title: String::new(),
                    icon: None,
                    items: vec![held],
                    controls: Vec::new(),
                });
        }
        let mut reopened = std::mem::take(&mut self.reopened);
        reopened.remove(&(item.to_owned(), key.to_owned()));
        *self = Self::assemble(
            std::mem::take(&mut self.content),
            self.generation,
            std::mem::take(&mut self.images),
            std::mem::take(&mut self.icons),
        );
        self.reopened = reopened;
    }

    pub fn unavailable_input_cancel_id(&self) -> Option<String> {
        let feedback = self
            .submission_error
            .as_ref()
            .filter(|feedback| feedback.unavailable)?;
        let (item, input) = self.inputs().find(|(candidate, input)| {
            candidate.id == feedback.item && input.key == feedback.key
        })?;
        let action = item
            .actions
            .iter()
            .find(|action| Some(&action.key) == input.cancel.as_ref())?;
        Some(self.action_id(
            InteractionTarget::Item {
                id: item.id.clone(),
            },
            action,
        ))
    }

    /// Whether an input's error still describes what the field holds.
    fn shows_error(&self, item: &str, key: &str) -> bool {
        !self.edited.contains(&(item.to_owned(), key.to_owned()))
    }

    /// Changes the host made to this content since it arrived.
    pub fn local_revision(&self) -> u64 {
        self.local_revision
    }

    /// Give keyboard focus to an item's input, as when it opens or is typed in.
    pub fn focus_input(&mut self, item: &str, key: &str) {
        let id = self
            .inputs()
            .find(|(candidate, input)| candidate.id == item && input.key == key)
            .map(|(candidate, input)| self.input_focus_id(&candidate.id, input));
        if let Some(id) = id {
            self.focus_action(&id);
        }
    }

    /// Whether a secret input shows its text.
    pub fn revealed(&self, item: &str, key: &str) -> bool {
        self.revealed.contains(&(item.to_owned(), key.to_owned()))
    }

    /// Show or hide the text of the input `id` names.
    pub fn toggle_reveal(&mut self, id: &str) -> bool {
        let Some((item, input)) = self.input_for(id) else {
            return false;
        };
        let key = (item.id.clone(), input.key.clone());
        if !self.revealed.remove(&key) {
            self.revealed.insert(key);
        }
        self.local_revision += 1;
        true
    }

    /// What is typed into an item's input.
    pub fn draft(&self, item: &str, key: &str) -> &str {
        self.drafts
            .0
            .get(&(item.to_owned(), key.to_owned()))
            .map_or("", String::as_str)
    }

    /// Keep what is typed into the input `id` names, when it fits the input.
    pub fn set_draft(&mut self, id: &str, text: String) -> bool {
        let Some((item, input)) = self.input_for(id) else {
            return false;
        };
        // Short text is kept while typed; only a submission needs `min_bytes`.
        if self.input_read_only(&item.id, &input.key)
            || text.len() > usize::from(input.max_bytes)
            || text.contains('\0')
        {
            return false;
        }
        let (item, key) = (item.id.clone(), input.key.clone());
        self.focus_input(&item, &key);
        self.edited.insert((item.clone(), key.clone()));
        if self.submission_feedback(&item, &key).is_some() {
            self.submission_error = None;
        }
        self.drafts.0.insert((item, key), text);
        self.local_revision += 1;
        true
    }

    pub fn input_identity(&self, id: &str) -> Option<(String, String)> {
        self.input_for(id)
            .map(|(item, input)| (item.id.clone(), input.key.clone()))
    }

    /// The item and input an input id (or its submit action) names.
    fn input_for(&self, id: &str) -> Option<(&PanelItem, &PanelInput)> {
        if let Some(Affordance::Field { item, key, .. }) = Affordance::parse(id) {
            return self
                .inputs()
                .find(|(candidate, input)| candidate.id == item && input.key == key);
        }
        let (
            generation,
            InteractionEvent::Invoke {
                target: InteractionTarget::Item { id: item },
                action_key,
                value: None,
            },
        ): (u64, InteractionEvent) = serde_json::from_str(id).ok()?
        else {
            return None;
        };
        if generation != self.generation {
            return None;
        }
        self.inputs()
            .find(|(candidate, input)| candidate.id == item && input.key == action_key)
    }

    /// The submission an input id (or its submit action) stands for: the
    /// same id carrying the typed text. `None` for any other action.
    pub fn submission(&self, id: &str) -> Option<String> {
        let (item, input) = self.input_for(id)?;
        if !self.can_submit(&item.id, &input.key) {
            return None;
        }
        let submit = self.input_id(&item.id, input);
        let (generation, mut event): (u64, InteractionEvent) =
            serde_json::from_str(&submit).ok()?;
        let InteractionEvent::Invoke { value, .. } = &mut event;
        *value = Some(self.draft(&item.id, &input.key).to_owned());
        serde_json::to_string(&(generation, event)).ok()
    }

    /// The action Escape invokes: the cancel of the first input naming one.
    pub fn cancel_action_id(&self) -> Option<String> {
        let (item, cancel) = self
            .inputs()
            .find_map(|(item, input)| input.cancel.as_ref().map(|cancel| (item, cancel)))?;
        let action = item
            .actions
            .iter()
            .find(|action| action.key == *cancel && action.value.is_none())?;
        Some(self.action_id(
            InteractionTarget::Item {
                id: item.id.clone(),
            },
            action,
        ))
    }

    /// Whether an input was open in the content before this one, and in all
    /// the content skipped since.
    pub fn continues_input(&self, item: &str, key: &str) -> bool {
        self.contains_input(item, key)
            && !self.reopened.contains(&(item.to_owned(), key.to_owned()))
    }

    /// Keep drafts whose item and input remain after a replacement.
    pub fn preserve_drafts_from(&mut self, previous: &Self) {
        let kept: HashMap<_, _> = previous
            .drafts
            .0
            .iter()
            .filter(|((item, key), _)| self.continues_input(item, key))
            .map(|(key, text)| (key.clone(), text.clone()))
            .collect();
        self.drafts = Drafts(kept);
        if let Some(feedback) = &previous.submission_error
            && self.submission_error.is_none()
            && !feedback.unavailable
            && self.continues_input(&feedback.item, &feedback.key)
            && !self.can_submit(&feedback.item, &feedback.key)
        {
            self.submission_error = Some(feedback.clone());
        }
        // A field that went away hides its text again when it comes back.
        let revealed = previous
            .revealed
            .iter()
            .filter(|(item, key)| self.continues_input(item, key))
            .cloned()
            .collect();
        self.revealed = revealed;
    }

    /// The input that should take keyboard focus after `previous`: one that
    /// just appeared, or whose error changed. Returns its item id and key.
    pub fn input_to_focus(&self, previous: Option<&Self>) -> Option<(String, String)> {
        self.inputs()
            .find(|(item, input)| {
                previous.is_none_or(|previous| {
                    !self.continues_input(&item.id, &input.key)
                        || !previous.inputs().any(|(before, earlier)| {
                            before.id == item.id
                                && earlier.key == input.key
                                && earlier.error == input.error
                                && previous.input_unavailable(&item.id, &input.key)
                                    == self.input_unavailable(&item.id, &input.key)
                        })
                })
            })
            .map(|(item, input)| (item.id.clone(), input.key.clone()))
    }
}

/// Add a numeric value to a captured control identity without rebasing its generation.
pub fn slider_value_action(id: &str, value: u16) -> Option<String> {
    let (generation, mut event): (u64, InteractionEvent) = serde_json::from_str(id).ok()?;
    let InteractionEvent::Invoke { value: current, .. } = &mut event;
    if current.is_some() {
        return None;
    }
    *current = Some(value.to_string());
    serde_json::to_string(&(generation, event)).ok()
}

impl CanopaSnapshot {
    /// The generation Shell-made content uses; provider sessions start at 1,
    /// so its action ids never reach a provider.
    pub const LOCAL_GENERATION: u64 = 0;

    /// Content the Shell itself shows in a provider panel (a failure), with the
    /// same focus, accessibility and action ids as a provider's.
    pub fn local(content: PanelContent) -> Self {
        Self::assemble(
            content,
            Self::LOCAL_GENERATION,
            HashMap::new(),
            HashMap::new(),
        )
    }

    fn assemble(
        content: PanelContent,
        generation: u64,
        images: HashMap<String, iced::widget::image::Handle>,
        icons: HashMap<canopa_panel_protocol::PanelIcon, iced::widget::image::Handle>,
    ) -> Self {
        let mut snapshot = CanopaSnapshot {
            content,
            generation,
            images,
            icons,
            affordances: Vec::new(),
            focused: None,
            drafts: Drafts::default(),
            revealed: Default::default(),
            edited: Default::default(),
            submission_error: None,
            reopened: Default::default(),
            local_revision: 0,
        };
        let mut affordances = Vec::new();
        // A list panel is read top to bottom: heading actions, rows, then its
        // footer links. Other panels keep every content action first.
        let list = snapshot
            .content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .any(|item| item.symbol.is_some());
        let content_action = |action: &PanelAction| {
            (
                snapshot.action_id(InteractionTarget::Content, action),
                action.label.clone(),
            )
        };
        let (leading, footer): (Vec<_>, Vec<_>) = snapshot
            .content
            .actions
            .iter()
            .partition(|action| !list || action.secondary);
        affordances.extend(leading.into_iter().map(content_action));
        for section in &snapshot.content.sections {
            for control in &section.controls {
                for option in &control.options {
                    affordances.push((
                        snapshot.action_id(
                            InteractionTarget::Section {
                                id: section.id.clone(),
                            },
                            &PanelAction {
                                request_activation_token: false,
                                destructive: false,
                                pressed: None,
                                secondary: false,
                                primary: false,
                                symbol: None,
                                dismiss: false,
                                detail: None,
                                key: control.key.clone(),
                                label: option.label.clone(),
                                value: Some(option.value.clone()),
                            },
                        ),
                        format!("{}: {} · {}", control.label, option.label, section.title),
                    ));
                }
            }
            for item in &section.items {
                if let Some(slider) = &item.slider {
                    affordances.push((
                        snapshot.slider_id(&item.id, slider),
                        format!("{} · {}", slider.label, item.title),
                    ));
                }
                let links = item
                    .rich_body
                    .iter()
                    .flat_map(|body| &body.segments)
                    .filter_map(|segment| match segment {
                        canopa_panel_protocol::RichBodySegment::Link { action, .. } => Some(action),
                        _ => None,
                    });
                // The row's input follows its main action, before the
                // buttons under it: one order for arrows, Tab and AT-SPI.
                // A secret field's reveal button follows the field.
                let mut input = item
                    .input
                    .iter()
                    .flat_map(|input| {
                        let field = (
                            snapshot.input_focus_id(&item.id, input),
                            format!("{} · {}", input.label, item.title),
                        );
                        let reveal = input.secret.then(|| {
                            (
                                snapshot.reveal_focus_id(&item.id, input),
                                format!("{} · {}", input.label, item.title),
                            )
                        });
                        std::iter::once(field).chain(reveal)
                    })
                    .collect::<Vec<_>>()
                    .into_iter();
                if !item.actions.iter().any(|action| action.primary) {
                    affordances.extend(input.by_ref());
                }
                for action in links.chain(&item.actions) {
                    if !action.primary {
                        affordances.extend(input.by_ref());
                    }
                    affordances.push((
                        snapshot.action_id(
                            InteractionTarget::Item {
                                id: item.id.clone(),
                            },
                            action,
                        ),
                        format!(
                            "{} · {} · {}",
                            action.label,
                            item.attribution
                                .as_ref()
                                .map_or(section.title.as_str(), |source| source.label.as_str()),
                            item.title
                        ),
                    ));
                }
                affordances.extend(input);
            }
        }
        affordances.extend(footer.into_iter().map(content_action));
        snapshot.affordances = affordances;
        snapshot
    }

    /// The action key a [`Self::local`] action id invokes, if it is one.
    pub fn local_action_key(action_id: &str) -> Option<String> {
        match serde_json::from_str::<(u64, InteractionEvent)>(action_id).ok()? {
            (Self::LOCAL_GENERATION, InteractionEvent::Invoke { action_key, .. }) => {
                Some(action_key)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
struct SessionState {
    actions: HashSet<String>,
    generation: u64,
    sliders: HashMap<(String, String), canopa_panel_protocol::PanelSlider>,
    inputs: HashMap<(String, String), PanelInput>,
    /// The generation since which each input has stayed open, without a
    /// replacement that closed it in between.
    open_since: HashMap<(String, String), u64>,
}

#[derive(Clone, Default)]
pub struct CanopaSession {
    state: Arc<Mutex<SessionState>>,
}

impl CanopaSession {
    /// Decode the pictures of `content` and show it at once.
    pub async fn prepare(&self, content: PanelContent) -> Result<CanopaSnapshot, ProtocolError> {
        content
            .validate()
            .map_err(|_| ProtocolError::InvalidContent("invalid Canopa content".into()))?;
        let assets = References::of(&content).decode().await;
        let snapshot = Self::snapshot(content, assets)?;
        self.observe(&snapshot);
        Ok(snapshot)
    }

    /// Valid `content` with its pictures, as a new generation.
    pub fn snapshot(
        content: PanelContent,
        assets: PreparedAssets,
    ) -> Result<CanopaSnapshot, ProtocolError> {
        // Unique across sessions as well as replacements: late clicks from a closed panel stay stale.
        static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
        let generation = NEXT_GENERATION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| ProtocolError::UnexpectedMessage)?;
        Ok(CanopaSnapshot::assemble(
            content,
            generation,
            assets.images,
            assets.icons,
        ))
    }

    pub fn observe(&self, snapshot: &CanopaSnapshot) {
        let mut state = self.state.lock().unwrap();
        state.actions = snapshot
            .affordances
            .iter()
            .map(|(id, _)| id.clone())
            .collect();
        state.generation = snapshot.generation;
        state.inputs = snapshot
            .inputs()
            .map(|(item, input)| ((item.id.clone(), input.key.clone()), input.clone()))
            .collect();
        let generation = snapshot.generation;
        let open_since = state
            .inputs
            .keys()
            .map(|key| {
                let since = state
                    .open_since
                    .get(key)
                    .copied()
                    .filter(|_| !snapshot.reopened.contains(key))
                    .unwrap_or(generation);
                (key.clone(), since)
            })
            .collect();
        state.open_since = open_since;
        state.sliders = snapshot
            .content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter_map(|item| {
                item.slider
                    .as_ref()
                    .map(|slider| ((item.id.clone(), slider.key.clone()), slider.clone()))
            })
            .collect();
    }

    /// Check that a host-owned submission still addresses the same input,
    /// open without a break since the content it was typed into.
    pub fn current_input_submission(&self, action_id: &str) -> Option<InteractionEvent> {
        let (typed_in, event): (u64, InteractionEvent) = serde_json::from_str(action_id).ok()?;
        let InteractionEvent::Invoke {
            target: InteractionTarget::Item { id },
            action_key,
            value: Some(text),
        } = &event
        else {
            return None;
        };
        let state = self.state.lock().unwrap();
        let key = (id.clone(), action_key.clone());
        (state.open_since.get(&key)? <= &typed_in && state.inputs.get(&key)?.accepts(text))
            .then_some(event)
    }

    /// The event behind an action of the current content; `None` for a stale or
    /// unknown one.
    pub fn interaction(&self, action_id: &str) -> Option<InteractionEvent> {
        let (generation, event): (u64, InteractionEvent) = serde_json::from_str(action_id).ok()?;
        let state = self.state.lock().unwrap();
        if generation != state.generation {
            return None;
        }
        if let InteractionEvent::Invoke {
            target: InteractionTarget::Item { id },
            action_key,
            value,
        } = &event
            && let Some(slider) = state.sliders.get(&(id.clone(), action_key.clone()))
        {
            slider.parse_value(value.as_deref())?;
            return Some(event);
        }
        // A submission carries the typed text the input accepts.
        if let InteractionEvent::Invoke {
            target: InteractionTarget::Item { id },
            action_key,
            value: Some(text),
        } = &event
            && let Some(input) = state.inputs.get(&(id.clone(), action_key.clone()))
        {
            return input.accepts(text).then_some(event);
        }
        state.actions.contains(action_id).then_some(event)
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use canopa_panel_protocol::{MAX_INPUT_BYTES, PanelSection};

    /// A list row with a password field, as the Wi-Fi panel shows it.
    fn content(error: Option<&str>) -> PanelContent {
        let mut content = PanelContent::new("Wi-Fi");
        content.sections.push(PanelSection {
            id: "nearby".into(),
            title: String::new(),
            icon: None,
            items: vec![PanelItem {
                id: "home".into(),
                title: "Home".into(),
                symbol: Some("network-wireless-signal-good-symbolic".into()),
                input: Some(PanelInput {
                    key: "password".into(),
                    label: "Password for Home".into(),
                    secret: true,
                    error: error.map(Into::into),
                    max_bytes: 8,
                    cancel: Some("cancel".into()),
                    ..Default::default()
                }),
                actions: vec![
                    PanelAction::new("password", "Connect"),
                    PanelAction::new("cancel", "Cancel"),
                ],
                ..Default::default()
            }],
            controls: Vec::new(),
        });
        content
    }

    fn input_id(snapshot: &CanopaSnapshot) -> String {
        let item = &snapshot.content.sections[0].items[0];
        snapshot.input_id(&item.id, item.input.as_ref().unwrap())
    }

    #[tokio::test]
    async fn typed_text_stays_local_until_submitted_and_never_shows_in_debug() {
        let session = CanopaSession::default();
        let mut snapshot = session.prepare(content(None)).await.unwrap();
        let id = input_id(&snapshot);
        assert!(
            !snapshot.set_draft(&id, "too long!".into()),
            "over max_bytes"
        );
        assert!(snapshot.set_draft(&id, "hunter2".into()));
        assert!(!format!("{snapshot:?}").contains("hunter2"));

        // Enter and the Connect button share the id; the submission carries the text.
        let submission = snapshot.submission(&id).unwrap();
        let Some(InteractionEvent::Invoke { value, .. }) = session.interaction(&submission) else {
            panic!("the session accepts the submission")
        };
        assert_eq!(value.as_deref(), Some("hunter2"));
        let cancel = snapshot.cancel_action_id().unwrap();
        assert!(snapshot.submission(&cancel).is_none());
        assert!(session.interaction(&cancel).is_some());

        // Text the input would refuse never reaches the provider.
        let mut forged: (u64, InteractionEvent) = serde_json::from_str(&id).unwrap();
        let InteractionEvent::Invoke { value, .. } = &mut forged.1;
        *value = Some("x".repeat(usize::from(MAX_INPUT_BYTES)));
        assert!(
            session
                .interaction(&serde_json::to_string(&forged).unwrap())
                .is_none()
        );
    }

    #[tokio::test]
    async fn short_text_stays_local_and_typing_hides_an_old_error() {
        let mut content = content(Some("Wrong password"));
        let input = content.sections[0].items[0].input.as_mut().unwrap();
        input.min_bytes = 4;
        input.too_short = Some("Password too short".into());
        let session = CanopaSession::default();
        let mut snapshot = session.prepare(content).await.unwrap();
        let input = snapshot.content.sections[0].items[0].input.clone().unwrap();
        let id = input_id(&snapshot);
        assert_eq!(
            snapshot.input_feedback("home", &input),
            Some(("Wrong password", true))
        );
        assert!(snapshot.set_draft(&id, "abc".into()), "short text is kept");
        assert_eq!(
            snapshot.input_feedback("home", &input),
            Some(("Password too short", false))
        );
        assert!(!snapshot.can_submit("home", "password"));
        assert!(snapshot.submission(&id).is_none(), "Join and Enter wait");
        assert!(snapshot.set_draft(&id, "abcd".into()));
        assert_eq!(snapshot.input_feedback("home", &input), None);
        assert!(snapshot.can_submit("home", "password"));
        assert!(
            session
                .interaction(&snapshot.submission(&id).unwrap())
                .is_some()
        );
    }

    #[tokio::test]
    async fn a_submission_crosses_revisions_only_while_its_field_stayed_open() {
        let session = CanopaSession::default();
        let mut typed = session.prepare(content(None)).await.unwrap();
        let id = input_id(&typed);
        typed.set_draft(&id, "hunter2".into());
        let submission = typed.submission(&id).unwrap();
        session.prepare(content(None)).await.unwrap();
        assert!(
            session.current_input_submission(&submission).is_some(),
            "the field stayed open"
        );
        session.prepare(PanelContent::new("Wi-Fi")).await.unwrap();
        session.prepare(content(None)).await.unwrap();
        assert!(
            session.current_input_submission(&submission).is_none(),
            "the field closed and opened again"
        );
    }

    #[tokio::test]
    async fn an_inert_join_is_out_of_the_keyboard_order() {
        let mut content = content(None);
        content.sections[0].items[0]
            .input
            .as_mut()
            .unwrap()
            .min_bytes = 4;
        let mut snapshot = CanopaSession::default().prepare(content).await.unwrap();
        let join = input_id(&snapshot);
        let order = |snapshot: &mut CanopaSnapshot| {
            snapshot.focused = None;
            (0..4)
                .map(|_| {
                    snapshot.move_focus(true);
                    snapshot.focused_action_id().unwrap().to_owned()
                })
                .collect::<Vec<_>>()
        };
        assert!(snapshot.action_inert(&join));
        assert!(!order(&mut snapshot).contains(&join), "field, eye, Cancel");
        assert!(!snapshot.focus_action(&join));
        snapshot.set_draft(&join, "abcd".into());
        assert!(!snapshot.action_inert(&join));
        assert!(order(&mut snapshot).contains(&join));
    }

    #[tokio::test]
    async fn a_busy_row_keeps_its_field_read_only_and_join_inert() {
        let session = CanopaSession::default();
        let mut typed = session.prepare(content(None)).await.unwrap();
        typed.set_draft(&input_id(&typed), "hunter22".into());
        let mut busy = content(None);
        busy.sections[0].items[0].busy = true;
        let mut snapshot = session.prepare(busy).await.unwrap();
        snapshot.preserve_drafts_from(&typed);
        let join = input_id(&snapshot);
        assert_eq!(snapshot.draft("home", "password"), "hunter22");
        assert!(snapshot.input_read_only("home", "password"));
        assert!(!snapshot.set_draft(&join, "changed1".into()), "no typing");
        assert!(snapshot.input_busy());
        assert!(
            snapshot.action_inert(&join),
            "tried already: nothing to send"
        );
        assert!(snapshot.toggle_reveal(&join), "the eye still works");
        let cancel = snapshot.cancel_action_id();
        // Cancel (whose key the busy field no longer names) is inert too.
        let cancel = cancel.unwrap_or_else(|| {
            let row = &snapshot.content.sections[0].items[0];
            snapshot.action_id(
                InteractionTarget::Item { id: row.id.clone() },
                &row.actions[1],
            )
        });
        assert!(snapshot.action_inert(&cancel));
    }

    #[tokio::test]
    async fn a_joining_row_holds_every_action_but_keeps_the_field_reachable() {
        let mut busy = content(None);
        busy.actions
            .push(PanelAction::new("radio", "Wi-Fi").pressed(true).secondary());
        busy.actions
            .push(PanelAction::new("settings", "Network settings"));
        busy.sections[0].items.push(PanelItem {
            id: "cafe".into(),
            title: "Cafe".into(),
            actions: vec![PanelAction::new("connect", "Connect").primary()],
            ..Default::default()
        });
        let idle = CanopaSession::default()
            .prepare(busy.clone())
            .await
            .unwrap();
        busy.sections[0].items[0].busy = true;
        let mut snapshot = CanopaSession::default().prepare(busy).await.unwrap();
        let actions: Vec<_> = snapshot
            .affordances
            .iter()
            .map(|(id, _)| id.clone())
            .filter(|id| matches!(Affordance::parse(id), Some(Affordance::Action(_))))
            .collect();
        assert_eq!(
            actions.len(),
            5,
            "Join, Cancel, Connect, the switch, Settings"
        );
        assert!(actions.iter().all(|id| snapshot.action_inert(id)));
        assert!(!idle.action_inert(&actions[2]) && !idle.action_inert(&actions[3]));
        // Tab reaches only the read-only field and its eye.
        let order: std::collections::HashSet<_> = (0..6)
            .map(|_| {
                snapshot.move_focus(true);
                snapshot.focused_action_id().unwrap().to_owned()
            })
            .collect();
        assert_eq!(order.len(), 2);
        assert!(order.iter().all(|id| !actions.contains(id)));
    }

    #[tokio::test]
    async fn a_held_field_keeps_every_other_from_being_submitted() {
        let mut two = content(None);
        let mut other = two.sections[0].items[0].clone();
        other.id = "work".into();
        two.sections[0].items.push(other);
        let mut snapshot = CanopaSession::default().prepare(two).await.unwrap();
        assert!(snapshot.can_submit("work", "password"));
        snapshot.set_submission_error("home", "password", "It closed".into(), true);
        assert!(!snapshot.can_submit("work", "password"));
        snapshot.dismiss_unavailable_input();
        assert!(snapshot.can_submit("work", "password"));
    }

    #[tokio::test]
    async fn replacements_keep_the_text_and_focus_a_new_error() {
        let session = CanopaSession::default();
        let mut previous = session.prepare(content(None)).await.unwrap();
        assert_eq!(
            previous.input_to_focus(None),
            Some(("home".into(), "password".into()))
        );
        previous.set_draft(&input_id(&previous), "hunter2".into());

        let mut same = session.prepare(content(None)).await.unwrap();
        same.preserve_drafts_from(&previous);
        assert_eq!(same.draft("home", "password"), "hunter2");
        assert_eq!(same.input_to_focus(Some(&previous)), None);

        let wrong = session
            .prepare(content(Some("Wrong password")))
            .await
            .unwrap();
        assert!(wrong.input_to_focus(Some(&same)).is_some());

        let mut collapsed = session.prepare(PanelContent::new("Wi-Fi")).await.unwrap();
        collapsed.preserve_drafts_from(&same);
        assert_eq!(collapsed.draft("home", "password"), "");
    }
}
