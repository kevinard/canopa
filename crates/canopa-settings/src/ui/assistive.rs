//! The parts of the Accessibility page that apply at once: sticky, slow and
//! bounce keys, zoom, the on-screen keyboard and the screen reader.
use super::{Message, State, adjust, described_toggle, kit, pick, settings_group, task};
use crate::{
    assistive::{Assistant, Status},
    input::{Input, KEY_DELAY, ZOOMS},
    storage::Snapshot,
};
use iced::{Element, Task, widget::space};

#[derive(Debug, Default)]
pub(super) struct Assistive {
    /// Whether the input settings are being saved. Changes made meanwhile are
    /// saved next, so that dragging a slider does not queue up saves.
    pub(super) saving: bool,
    /// Unknown until the page has asked for them.
    assistants: Option<[Status; 2]>,
}

/// A change to the managed input settings, applied at once.
#[derive(Clone, Copy, Debug)]
pub(super) enum Change {
    StickyKeys(bool),
    SlowKeys(Option<u16>),
    BounceKeys(Option<u16>),
    Zoom(u16),
}

#[derive(Clone, Debug)]
pub(super) enum Action {
    Change(Change),
    Stored(Result<Snapshot, String>),
    Assistants([Status; 2]),
    Enable(Assistant, bool),
    Enabled(Result<[Status; 2], String>),
}

impl Change {
    fn apply(self, input: &mut Input) {
        match self {
            Self::StickyKeys(enabled) => input.sticky_keys = enabled,
            Self::SlowKeys(delay) => input.slow_keys = delay,
            Self::BounceKeys(delay) => input.bounce_keys = delay,
            Self::Zoom(percent) => input.zoom = percent,
        }
    }
}

fn change(change: Change) -> Message {
    Message::Assistive(Action::Change(change))
}

fn statuses() -> [Status; 2] {
    Assistant::ALL.map(Assistant::status)
}

impl State {
    /// Asks which assistive programs are installed and running.
    pub(super) fn load_assistants(&self) -> Task<Message> {
        task(
            || Ok(statuses()),
            |statuses| match statuses {
                Ok(statuses) => Message::Assistive(Action::Assistants(statuses)),
                Err(_) => Message::Noop,
            },
        )
    }

    pub(super) fn assistive_update(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Change(change) => {
                if !self.paths.active() || self.input.source().is_none() {
                    return Task::none();
                }
                if !self.assistive.saving && self.input.dirty() {
                    self.notice = fl!("settings-a11y-unsaved-input");
                    return Task::none();
                }
                self.notice.clear();
                change.apply(&mut self.input.value);
                if !self.assistive.saving && self.input.dirty() {
                    return self.save_assistive();
                }
            }
            Action::Stored(Ok(saved)) => {
                self.assistive.saving = false;
                let wanted = self.input.value.clone();
                self.input.saved(saved);
                if self.input.value != wanted {
                    self.input.value = wanted;
                    return self.save_assistive();
                }
            }
            Action::Stored(Err(error)) => {
                self.assistive.saving = false;
                self.input.reload(&self.paths);
                self.notice = error;
            }
            Action::Assistants(statuses) => self.assistive.assistants = Some(statuses),
            Action::Enable(assistant, enabled) => {
                self.busy = true;
                self.notice.clear();
                return task(
                    move || {
                        assistant.enable(enabled)?;
                        Ok(statuses())
                    },
                    |result| Message::Assistive(Action::Enabled(result)),
                );
            }
            Action::Enabled(result) => {
                self.busy = false;
                match result {
                    Ok(statuses) => self.assistive.assistants = Some(statuses),
                    Err(error) => self.notice = error,
                }
            }
        }
        Task::none()
    }

    fn save_assistive(&mut self) -> Task<Message> {
        self.assistive.saving = true;
        task(self.input.save_job(&self.paths), |result| {
            Message::Assistive(Action::Stored(result))
        })
    }

    /// The Typing section: how keys register, and typing without a keyboard.
    pub(super) fn typing_section(&self) -> Element<'_, Message> {
        let mut rows = Vec::new();
        if let Some(problem) = self.input_problem() {
            rows.push(kit::caption(problem.to_owned()));
        } else if !self.paths.active() {
            rows.push(kit::caption(fl!("settings-a11y-typing-needs-session")));
        } else {
            let input = &self.input.value;
            rows.push(described_toggle(
                "settings-sticky-keys",
                fl!("settings-a11y-sticky-keys"),
                Some(fl!("settings-a11y-sticky-keys-hint")),
                input.sticky_keys,
                change(Change::StickyKeys(!input.sticky_keys)),
            ));
            rows.push(described_toggle(
                "settings-slow-keys",
                fl!("settings-a11y-slow-keys"),
                Some(fl!("settings-a11y-slow-keys-hint")),
                input.slow_keys.is_some(),
                change(Change::SlowKeys(match input.slow_keys {
                    Some(_) => None,
                    None => Some(KEY_DELAY),
                })),
            ));
            if let Some(delay) = input.slow_keys {
                rows.push(kit::slider_row(
                    fl!("settings-a11y-slow-keys-delay"),
                    fl!("settings-input-repeat-delay-value", delay = delay),
                    adjust(
                        "settings-slow-keys-delay",
                        100.0..=1000.,
                        f64::from(delay),
                        50.,
                        |delay| change(Change::SlowKeys(Some(delay as u16))),
                    ),
                ));
            }
            rows.push(described_toggle(
                "settings-bounce-keys",
                fl!("settings-a11y-bounce-keys"),
                Some(fl!("settings-a11y-bounce-keys-hint")),
                input.bounce_keys.is_some(),
                change(Change::BounceKeys(match input.bounce_keys {
                    Some(_) => None,
                    None => Some(KEY_DELAY),
                })),
            ));
        }
        rows.push(self.assistant_row(
            Assistant::ScreenKeyboard,
            fl!("settings-a11y-screen-keyboard"),
            fl!("settings-a11y-screen-keyboard-hint"),
        ));
        settings_group(fl!("settings-a11y-typing"), kit::rows(rows))
    }

    pub(super) fn screen_reader_section(&self) -> Element<'_, Message> {
        settings_group(
            fl!("settings-a11y-screen-reader"),
            self.assistant_row(
                Assistant::ScreenReader,
                fl!("settings-a11y-orca-label"),
                fl!("settings-a11y-orca-hint"),
            ),
        )
    }

    fn assistant_row(
        &self,
        assistant: Assistant,
        label: String,
        hint: String,
    ) -> Element<'_, Message> {
        let status = self.assistive.assistants.map(|statuses| {
            let index = Assistant::ALL.iter().position(|other| *other == assistant);
            statuses[index.expect("every assistant is listed")]
        });
        match status {
            Some(Status::Installed { enabled }) => described_toggle(
                format!("settings-{}", assistant.program()),
                label,
                Some(hint),
                enabled,
                Message::Assistive(Action::Enable(assistant, !enabled)),
            ),
            Some(Status::NotInstalled) => kit::row(
                label,
                Some(fl!(
                    "settings-a11y-assistant-missing",
                    package = assistant.program()
                )),
                space(),
            ),
            Some(Status::NoService) => kit::row(
                label,
                Some(fl!("settings-a11y-assistant-no-service")),
                space(),
            ),
            None => kit::row(label, Some(hint), space()),
        }
    }

    /// The Zoom row, for the Seeing section.
    pub(super) fn zoom_row(&self) -> Element<'_, Message> {
        let label = fl!("settings-a11y-zoom");
        if !self.paths.active() || self.input_problem().is_some() {
            return kit::row(
                label,
                Some(fl!("settings-a11y-zoom-needs-session")),
                space(),
            );
        }
        let zoom = self.input.value.zoom;
        let mut levels = ZOOMS.to_vec();
        // A level set in the file stays listed.
        if !levels.contains(&zoom) {
            levels.push(zoom);
            levels.sort_unstable();
        }
        let levels = levels
            .into_iter()
            .map(|level| {
                let label = if level == 100 {
                    fl!("settings-a11y-zoom-off")
                } else {
                    canopa_i18n::format::percent(f64::from(level))
                };
                (level, label)
            })
            .collect();
        kit::row(
            label,
            Some(fl!("settings-a11y-zoom-hint")),
            pick("settings-zoom", levels, Some(zoom), |level| {
                change(Change::Zoom(level))
            }),
        )
    }
}
