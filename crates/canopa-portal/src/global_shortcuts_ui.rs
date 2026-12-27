//! Explicit per-action consent and editable triggers in the shared Iced theme.
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
use crate::global_shortcuts::{
    self, Binding,
    editor::{Decision, Feedback, Request},
};
use iced::{
    Element, Event, Length, Size, Subscription, Task, Theme, keyboard,
    widget::{checkbox, column, container, scrollable, text, text_input},
    window,
};
use std::io::Write;
use tokio::sync::watch;

/// The AT-SPI window of the shortcut question and its title.
const WINDOW_KEY: &str = "global-shortcuts";
fn window_title() -> String {
    fl!(
        "portal-window-title",
        title = fl!("portal-shortcuts-window")
    )
}

struct Draft {
    id: String,
    description: String,
    enabled: bool,
    trigger: String,
}
struct RecordingDraft {
    row: usize,
    generation: u64,
    handle: window::keyboard_shortcuts::Recording,
    state: window::keyboard_shortcuts::RecordingState,
}
struct Dialog {
    window: Option<window::Id>,
    inhibitor: Option<window::keyboard_shortcuts::Inhibitor>,
    inhibition: Option<window::keyboard_shortcuts::Status>,
    recording: Option<RecordingDraft>,
    record_generation: u64,
    request: Request,
    rows: Vec<Draft>,
    name: Option<String>,
    theme: Theme,
    generation: u64,
    busy: bool,
    error: Option<String>,
    failed: Vec<String>,
    completed: bool,
    accessibility: Option<a11y::Accessibility<Message>>,
}
#[derive(Clone, Debug)]
enum Message {
    Opened,
    Inhibitor(Option<window::keyboard_shortcuts::Inhibitor>),
    Inhibition(window::keyboard_shortcuts::Status),
    Name(Option<String>),
    Feedback(Feedback),
    Enabled(usize, bool),
    Trigger(usize, String),
    Record(usize),
    StopRecording,
    Recorded(u64, window::keyboard_shortcuts::RecordingState),
    Apply,
    Cancel,
    Event(Event),
    Accessibility(canopa_ui::accessibility::Event<Message>),
}

impl canopa_ui::accessibility::Message for Message {
    fn accessibility(event: canopa_ui::accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}

fn label(value: &str) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect()
}
fn normalize(value: &str) -> String {
    let parts: Vec<_> = value.split('+').map(str::trim).collect();
    parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            if i + 1 < parts.len() {
                match part.to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => "CTRL".into(),
                    "alt" => "ALT".into(),
                    "shift" => "SHIFT".into(),
                    "super" | "logo" => "LOGO".into(),
                    "num" => "NUM".into(),
                    _ => part.to_string(),
                }
            } else if part.eq_ignore_ascii_case("enter") {
                "Return".into()
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}
impl Dialog {
    fn subscription(&self) -> Subscription<Message> {
        let input = iced::event::listen_with(|event, status, _| {
            let escape = matches!(
                &event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                })
            );
            (escape || status == iced::event::Status::Ignored).then_some(Message::Event(event))
        });
        match &self.accessibility {
            Some(state) => Subscription::batch([input, state.bridge.subscription()]),
            None => input,
        }
    }
    fn new(request: Request, theme: Theme) -> Self {
        let rows = request
            .actions
            .0
            .iter()
            .map(|action| {
                let current = request.current.iter().find(|b| b.id == action.id);
                let suggested =
                    current.or_else(|| request.defaults.iter().find(|b| b.id == action.id));
                Draft {
                    id: action.id.clone(),
                    description: label(&action.description),
                    enabled: request.configuring && current.is_some(),
                    trigger: suggested.map(|b| b.trigger.clone()).unwrap_or_default(),
                }
            })
            .collect();
        Self {
            window: None,
            inhibitor: None,
            inhibition: None,
            recording: None,
            record_generation: 0,
            generation: request.generation,
            request,
            rows,
            name: None,
            theme,
            busy: false,
            error: None,
            failed: Vec::new(),
            completed: false,
            accessibility: None,
        }
    }
    fn write(&self, decision: &Decision) -> anyhow::Result<()> {
        let mut output = std::io::stdout().lock();
        serde_json::to_writer(&mut output, decision)?;
        output.write_all(b"\n")?;
        output.flush()?;
        Ok(())
    }
    fn selected(&self) -> Vec<Binding> {
        self.rows
            .iter()
            .filter(|r| r.enabled)
            .map(|r| Binding {
                id: r.id.clone(),
                trigger: normalize(&r.trigger),
            })
            .collect()
    }
    fn stop_recording(&mut self) {
        if let Some(recording) = self.recording.take() {
            recording.handle.cancel();
        }
    }
    fn recording_result(
        &mut self,
        generation: u64,
        state: window::keyboard_shortcuts::RecordingState,
    ) {
        use window::keyboard_shortcuts::{RecordingCancelReason as R, RecordingState as S};
        let Some(recording) = self
            .recording
            .as_mut()
            .filter(|recording| recording.generation == generation)
        else {
            return;
        };
        recording.state = state.clone();
        match state {
            S::Recorded(value) => {
                let row = recording.row;
                self.recording = None;
                if value.len() <= 256
                    && let Some(draft) = self.rows.get_mut(row)
                {
                    draft.trigger = value;
                    self.failed.retain(|id| id != &draft.id);
                    self.error = None;
                }
            }
            S::Cancelled(reason) => {
                self.recording = None;
                self.error = match reason {
                    R::User => None,
                    R::Unrepresentable => Some(fl!("portal-shortcuts-unrepresentable")),
                    R::KeymapChanged => Some(fl!("portal-shortcuts-keymap-changed")),
                    _ => Some(fl!("portal-shortcuts-recording-interrupted")),
                };
            }
            S::Closed => {
                self.recording = None;
                self.error = Some(fl!("portal-shortcuts-recording-gone"));
            }
            _ => {}
        }
    }
    /// Handle a message, then refresh the accessibility tree if one is read.
    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Accessibility(event) = message {
            return a11y::update(&mut self.accessibility, event);
        }
        let task = self.apply(message);
        a11y::refresh(&mut self.accessibility, task)
    }
    fn exit(&mut self) -> Task<Message> {
        self.completed = true;
        if let Some(state) = &mut self.accessibility {
            state.close();
        }
        iced::exit()
    }
    fn apply(&mut self, message: Message) -> Task<Message> {
        if self.completed {
            return Task::none();
        }
        match message {
            Message::Opened => {
                if let Some(id) = self.window {
                    if let Some(state) = &mut self.accessibility {
                        state.opened(&window_title(), id);
                    }
                    return window::inhibit_keyboard_shortcuts(id).map(Message::Inhibitor);
                }
            }
            Message::Inhibitor(inhibitor) => {
                self.inhibitor = inhibitor;
                if let Some(inhibitor) = &self.inhibitor {
                    self.inhibition = Some(inhibitor.status());
                    if let Some(changes) = inhibitor.changes() {
                        return Task::run(changes, Message::Inhibition);
                    }
                }
            }
            Message::Inhibition(status) => {
                self.inhibition = Some(status);
                if status != window::keyboard_shortcuts::Status::Active {
                    self.stop_recording();
                }
            }
            Message::Record(index)
                if !self.busy && self.recording.is_none() && index < self.rows.len() =>
            {
                let Some(generation) = self.record_generation.checked_add(1) else {
                    return Task::none();
                };
                let handle = self
                    .inhibitor
                    .as_ref()
                    .and_then(|inhibitor| inhibitor.record());
                let Some(handle) = handle else {
                    self.error = Some(fl!("portal-shortcuts-recording-unavailable"));
                    return Task::none();
                };
                let Some(changes) = handle.changes() else {
                    handle.cancel();
                    return Task::none();
                };
                self.record_generation = generation;
                self.recording = Some(RecordingDraft {
                    row: index,
                    generation,
                    state: handle.state(),
                    handle,
                });
                self.error = None;
                return Task::run(changes, move |state| Message::Recorded(generation, state));
            }
            Message::StopRecording => self.stop_recording(),
            Message::Recorded(generation, state) => self.recording_result(generation, state),
            Message::Name(name) => self.name = name,
            Message::Feedback(feedback) => {
                if feedback.busy || feedback.generation != self.generation {
                    self.stop_recording();
                }
                self.generation = feedback.generation;
                self.busy = feedback.busy;
                self.error = feedback.error.map(|error| match error.as_str() {
                    "conflict" => fl!("portal-shortcuts-conflict"),
                    "stale_generation" => fl!("portal-shortcuts-stale"),
                    "unresolved" => fl!("portal-shortcuts-unresolved"),
                    _ => fl!("portal-shortcuts-failed"),
                });
                self.failed = feedback.failed;
            }
            Message::Enabled(index, value) if !self.busy && self.recording.is_none() => {
                if let Some(row) = self.rows.get_mut(index) {
                    row.enabled = value;
                }
            }
            Message::Trigger(index, value) if !self.busy && self.recording.is_none() => {
                if value.len() <= 256
                    && let Some(row) = self.rows.get_mut(index)
                {
                    row.trigger = value;
                }
            }
            Message::Apply if !self.busy && self.recording.is_none() => {
                let bindings = self.selected();
                if self.request.actions.definitions(&bindings).is_err() {
                    self.error = Some(fl!("portal-shortcuts-missing-key"));
                    return Task::none();
                }
                if self
                    .write(&Decision::Apply {
                        generation: self.generation,
                        bindings,
                    })
                    .is_err()
                {
                    return self.exit();
                }
                self.busy = true;
                self.error = None;
                self.failed.clear();
            }
            Message::Cancel | Message::Event(Event::Window(window::Event::CloseRequested)) => {
                self.stop_recording();
                let _ = self.write(&Decision::Cancel);
                return self.exit();
            }
            Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })) => {
                return self.apply(if self.recording.is_some() {
                    Message::StopRecording
                } else {
                    Message::Cancel
                });
            }
            Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key, modifiers, ..
            })) if dialog_ui::confirms(&key, modifiers) => return self.apply(Message::Apply),
            _ => {}
        }
        Task::none()
    }
    fn view(&self, _: window::Id) -> Element<'_, Message> {
        let question = if self.request.configuring {
            fl!("portal-shortcuts-configure")
        } else {
            fl!("portal-shortcuts-question")
        };
        let requester = fl!(
            "portal-requested-by",
            requester = self.name.as_deref().unwrap_or(&self.request.app_id)
        );
        let mut body = column![
            semantic(
                Node::heading(question.clone(), 1),
                dialog_ui::heading(question.clone())
            ),
            dialog_ui::detail(requester.clone()),
            text(fl!("portal-shortcuts-explanation")).size(14)
        ]
        .spacing(12);
        let mut actions = column![].spacing(10);
        for (index, draft) in self.rows.iter().enumerate() {
            let mut toggle = checkbox(draft.enabled)
                .label(&draft.description)
                .style(canopa_ui::checkbox_style);
            if !self.busy && self.recording.is_none() {
                toggle = toggle.on_toggle(move |value| Message::Enabled(index, value));
            }
            let active = self
                .recording
                .as_ref()
                .filter(|recording| recording.row == index);
            let editable = !self.busy && self.recording.is_none();
            let key = format!("shortcut-{}", draft.id.escape_default());
            let toggle = a11y::check_box(
                format!("{key}-enabled"),
                &draft.description,
                draft.enabled,
                editable.then_some(Message::Enabled(index, !draft.enabled)),
                toggle,
            );
            let trigger: Element<'_, Message> = if self.recording.is_some() {
                container(text(if draft.trigger.is_empty() {
                    fl!("portal-shortcuts-none-chosen")
                } else {
                    draft.trigger.clone()
                }))
                .padding(6)
                .width(Length::Fill)
                .into()
            } else {
                let mut input = text_input(&fl!("portal-shortcuts-none-chosen"), &draft.trigger)
                    .padding([7, 10])
                    .style(dialog_ui::field);
                if !self.busy {
                    input = input.on_input(move |value| Message::Trigger(index, value));
                }
                semantic(
                    Node::text_input(fl!("portal-shortcuts-keys"), &draft.trigger)
                        .key(format!("{key}-trigger"))
                        .placeholder(fl!("portal-shortcuts-none-chosen"))
                        .invalid(self.failed.contains(&draft.id))
                        .disabled(!editable)
                        .on_text(move |value| Message::Trigger(index, value)),
                    input.width(Length::Fill),
                )
            };
            let can_record = !self.busy
                && self.recording.is_none()
                && self.inhibition == Some(window::keyboard_shortcuts::Status::Active);
            let record_label = if active.is_some() {
                fl!("portal-shortcuts-cancel-recording")
            } else {
                fl!("portal-shortcuts-record")
            };
            let record_message = if active.is_some() {
                Some(Message::StopRecording)
            } else {
                can_record.then_some(Message::Record(index))
            };
            let record = a11y::button(
                format!("{key}-record"),
                &record_label,
                record_message.clone(),
                dialog_ui::action(
                    text(record_label.clone()),
                    record_message,
                    canopa_ui::Action::Normal,
                    false,
                ),
            );
            let mut item = column![
                toggle,
                canopa_ui::direction::row([trigger, record])
                    .align_y(iced::Center)
                    .spacing(8),
            ]
            .spacing(6);
            if let Some(recording) = active {
                use window::keyboard_shortcuts::RecordingState as S;
                let prompt = match recording.state {
                    S::Preparing => fl!("portal-shortcuts-preparing"),
                    S::WaitingForRelease => fl!("portal-shortcuts-release-to-begin"),
                    S::Ready => fl!("portal-shortcuts-press"),
                    S::Collecting => fl!("portal-shortcuts-release-to-finish"),
                    _ => fl!("portal-shortcuts-finishing"),
                };
                item = item.push(semantic(
                    Node::status(&prompt).key(format!("{key}-recording")),
                    text(prompt.clone()).size(13),
                ));
            }
            if self.failed.contains(&draft.id) {
                item = item.push(semantic(
                    Node::alert(fl!("portal-shortcuts-unavailable")).key(format!("{key}-failed")),
                    text(fl!("portal-shortcuts-unavailable")).size(13),
                ));
            }
            actions = actions.push(semantic(
                Node::group(&draft.description).key(key),
                container(item)
                    .padding(12)
                    .width(Length::Fill)
                    .style(move |theme| {
                        let mut card = dialog_ui::card(theme);
                        if draft.enabled {
                            let colors = canopa_ui::colors(theme);
                            card.background = Some(colors.accent.scale_alpha(0.11).into());
                            card.border.color = colors.accent.scale_alpha(0.75);
                        }
                        card
                    }),
            ));
        }
        if self.rows.is_empty() {
            actions = actions.push(text(fl!("portal-shortcuts-none-requested")));
        }
        body = body.push(
            scrollable(actions)
                .style(canopa_ui::scrollbar)
                .height(Length::Fill),
        );
        body = body.push(
            text(fl!("portal-shortcuts-syntax-hint"))
                .size(12)
                .style(canopa_ui::muted),
        );
        if let Some(error) = &self.error {
            body = body.push(semantic(
                Node::alert(label(error)).key("shortcuts-error"),
                text(label(error)).size(14),
            ));
        }
        let enabled = self.rows.iter().filter(|row| row.enabled).count();
        let scope = if self.request.configuring {
            fl!("portal-shortcuts-edit-scope")
        } else if enabled == 0 {
            fl!("portal-shortcuts-no-selection")
        } else {
            fl!("portal-shortcuts-selected-count", count = enabled)
        };
        let cancel = (!self.busy).then_some(Message::Cancel);
        let apply = (!self.busy && self.recording.is_none()).then_some(Message::Apply);
        let apply_label = if self.busy {
            fl!("portal-shortcuts-applying")
        } else if self.request.configuring {
            fl!("portal-shortcuts-save")
        } else if enabled != 0 {
            fl!("portal-shortcuts-allow-count", count = enabled)
        } else {
            fl!("portal-shortcuts-allow-none")
        };
        let actions = canopa_ui::direction::row([
            semantic(
                Node::status(&scope).key("shortcuts-scope"),
                dialog_ui::detail(scope.clone())
                    .size(13)
                    .width(Length::Fill),
            ),
            a11y::button(
                "shortcuts-cancel",
                fl!("portal-cancel"),
                cancel.clone(),
                dialog_ui::action(
                    text(fl!("portal-cancel")),
                    cancel,
                    canopa_ui::Action::Normal,
                    false,
                ),
            ),
            semantic(
                Node::button(&apply_label)
                    .key("shortcuts-apply")
                    .shortcut("Ctrl+Enter")
                    .disabled(apply.is_none())
                    .on_click(apply.clone()),
                dialog_ui::action(
                    text(apply_label.clone()),
                    apply,
                    if self.request.configuring || self.rows.iter().any(|row| row.enabled) {
                        canopa_ui::Action::Primary
                    } else {
                        canopa_ui::Action::Normal
                    },
                    false,
                ),
            ),
        ])
        .align_y(iced::Center)
        .spacing(8);
        a11y::dialog_window(
            WINDOW_KEY,
            window_title(),
            Node::alert_dialog(question)
                .key("shortcuts-dialog")
                .description(requester),
            dialog_ui::frame(
                container(body)
                    .padding([20, 24])
                    .width(Length::Fill)
                    .height(Length::Fill),
                actions,
            ),
        )
    }
}
pub fn run(
    request: Request,
    appearance: canopa_theme::Appearance,
    updates: watch::Receiver<Option<Feedback>>,
) -> anyhow::Result<()> {
    request.actions.definitions(&request.defaults)?;
    request.actions.definitions(&request.current)?;
    anyhow::ensure!(
        request.actions.0.len() <= global_shortcuts::MAX_ACTIONS,
        "Too many shortcut actions"
    );
    let font = canopa_ui::font(&appearance);
    let theme = canopa_ui::theme(appearance);
    iced::daemon(
        move || {
            let settings = window::Settings {
                size: Size::new(680.0, 460.0),
                min_size: Some(Size::new(440.0, 360.0)),
                exit_on_close_request: false,
                platform_specific: window::settings::PlatformSpecific {
                    application_id: "org.canopa.Portal".into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let (id, opening) = window::open_dialog_with_activation(
                request
                    .parent_window
                    .strip_prefix("wayland:")
                    .unwrap_or_default()
                    .to_owned(),
                true,
                request.activation_token.clone(),
                settings,
            );
            let app_id = request.app_id.clone();
            let metadata = Task::perform(
                crate::worker::run(move || {
                    canopa_apps::discover_choice_metadata()
                        .ok()?
                        .into_iter()
                        .find(|a| {
                            a.id == app_id || a.id.strip_suffix(".desktop") == Some(app_id.as_str())
                        })
                        .map(|a| label(&a.name))
                }),
                |result| Message::Name(result.ok().flatten()),
            );
            let controls =
                futures_util::stream::unfold(Some(updates.clone()), |state| async move {
                    let mut receiver = state?;
                    let value = if receiver.changed().await.is_ok() {
                        receiver.borrow_and_update().clone()
                    } else {
                        None
                    };
                    Some(match value {
                        Some(value) => (Message::Feedback(value), Some(receiver)),
                        None => (Message::Cancel, None),
                    })
                });
            let mut dialog = Dialog::new(request.clone(), theme.clone());
            dialog.window = Some(id);
            dialog.accessibility = Some(a11y::Accessibility::new(
                "canopa-global-shortcuts",
                WINDOW_KEY,
            ));
            (
                dialog,
                Task::batch([
                    opening.map(|_| Message::Opened),
                    metadata,
                    Task::run(controls, |message| message),
                ]),
            )
        },
        Dialog::update,
        Dialog::view,
    )
    .title(|_: &Dialog, _| window_title())
    .theme(|dialog: &Dialog, _| dialog.theme.clone())
    .subscription(Dialog::subscription)
    .default_font(font)
    .run()
    .map_err(|e| anyhow::anyhow!(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(configuring: bool) -> Request {
        Request {
            app_id: "example.App".into(),
            parent_window: String::new(),
            activation_token: None,
            configuring,
            actions: global_shortcuts::Actions(vec![global_shortcuts::Action {
                id: "record".into(),
                description: "Record".into(),
                preferred_trigger: Some("CTRL+r".into()),
            }]),
            defaults: vec![Binding {
                id: "record".into(),
                trigger: "F9".into(),
            }],
            current: if configuring {
                vec![Binding {
                    id: "record".into(),
                    trigger: "F10".into(),
                }]
            } else {
                Vec::new()
            },
            generation: 4,
        }
    }
    #[test]
    fn bind_suggestions_start_unchecked_and_configure_uses_only_the_live_set() {
        let theme = canopa_ui::theme(canopa_theme::Appearance::default());
        let bind = Dialog::new(request(false), theme.clone());
        assert!(bind.selected().is_empty());
        assert_eq!(bind.rows[0].trigger, "F9");
        let configuring = Dialog::new(request(true), theme);
        assert_eq!(configuring.selected()[0].trigger, "F10");
    }
    #[test]
    fn conflict_feedback_refreshes_generation_without_erasing_the_users_draft() {
        let theme = canopa_ui::theme(canopa_theme::Appearance::default());
        let mut dialog = Dialog::new(request(true), theme);
        let _ = dialog.update(Message::Trigger(0, "ctrl+alt+a".into()));
        dialog.busy = true;
        let _ = dialog.update(Message::Feedback(Feedback {
            generation: 8,
            current: Vec::new(),
            error: Some("conflict".into()),
            failed: vec!["record".into()],
            busy: false,
        }));
        assert_eq!(dialog.generation, 8);
        assert!(!dialog.busy);
        assert_eq!(dialog.selected()[0].trigger, "CTRL+ALT+a");
        assert_eq!(dialog.failed, vec!["record"]);
    }
    fn recording(
        generation: u64,
    ) -> (
        RecordingDraft,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        use window::keyboard_shortcuts::{Recording, RecordingDriver, RecordingState as S};
        struct Fake(Arc<AtomicBool>);
        impl RecordingDriver for Fake {
            fn state(&self) -> S {
                if self.0.load(Ordering::SeqCst) {
                    S::Cancelled(window::keyboard_shortcuts::RecordingCancelReason::User)
                } else {
                    S::Ready
                }
            }
            fn cancel(&self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let (_, updates) = iced::futures::channel::mpsc::channel(0);
        (
            RecordingDraft {
                row: 0,
                generation,
                handle: Recording::new(Fake(cancelled.clone()), updates),
                state: S::Ready,
            },
            cancelled,
        )
    }
    #[test]
    fn a_recorded_trigger_does_not_enable_an_unchecked_action_or_grant_authority() {
        use window::keyboard_shortcuts::RecordingState as S;
        let mut dialog = Dialog::new(
            request(false),
            canopa_ui::theme(canopa_theme::Appearance::default()),
        );
        dialog.recording = Some(recording(1).0);
        let _ = dialog.update(Message::Trigger(0, "F12".into()));
        let _ = dialog.update(Message::Enabled(0, true));
        let _ = dialog.update(Message::Apply);
        assert!(!dialog.busy);
        assert!(!dialog.rows[0].enabled);
        assert_eq!(dialog.rows[0].trigger, "F9");
        let _ = dialog.update(Message::Recorded(1, S::Recorded("CTRL+a".into())));
        assert!(dialog.recording.is_none());
        assert!(!dialog.completed);
        assert!(!dialog.busy);
        assert_eq!(dialog.rows[0].trigger, "CTRL+a");
        assert!(dialog.selected().is_empty());
    }
    #[test]
    fn cancellation_and_late_results_preserve_the_old_draft_and_checkbox() {
        use window::keyboard_shortcuts::{RecordingCancelReason as R, RecordingState as S};
        let mut dialog = Dialog::new(
            request(true),
            canopa_ui::theme(canopa_theme::Appearance::default()),
        );
        let (draft, cancelled) = recording(1);
        dialog.recording = Some(draft);
        let _ = dialog.update(Message::StopRecording);
        assert!(cancelled.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!dialog.completed);
        dialog.recording = Some(recording(2).0);
        let _ = dialog.update(Message::Recorded(1, S::Recorded("F12".into())));
        assert_eq!(dialog.rows[0].trigger, "F10");
        assert!(dialog.recording.is_some());
        let _ = dialog.update(Message::Recorded(2, S::Cancelled(R::User)));
        assert!(dialog.recording.is_none());
        assert_eq!(dialog.rows[0].trigger, "F10");
        assert!(dialog.rows[0].enabled);
        assert!(!dialog.completed);
        assert!(dialog.error.is_none());
    }

    #[cfg(feature = "accessibility-testing")]
    #[tokio::test]
    async fn native_actions_are_named_and_apply_sends_the_input_message() {
        if !canopa_ui::accessibility::testing::isolated(
            "global_shortcuts_ui::tests::native_actions_are_named_and_apply_sends_the_input_message",
        ) {
            return;
        }
        use canopa_ui::accessibility::testing::atspi;
        let theme = canopa_ui::theme(canopa_theme::Appearance::default());
        let mut dialog = Dialog::new(request(false), theme);
        let mut native =
            a11y::native::Native::open(WINDOW_KEY, &window_title(), Size::new(680., 460.)).await;
        native.publish(dialog.view(window::Id::unique())).await;
        let message = native.click("Record", "check box").await;
        assert!(matches!(message, Message::Enabled(0, true)));
        let _ = dialog.update(message);
        native.publish(dialog.view(window::Id::unique())).await;
        native
            .find("Record", "check box")
            .await
            .wait_for_state(atspi::STATE_CHECKED)
            .await;
        let allow = fl!("portal-shortcuts-allow-count", count = 1);
        let message = native.click(&allow, "push button").await;
        assert!(matches!(message, Message::Apply));
        native.close().await;
    }
}
