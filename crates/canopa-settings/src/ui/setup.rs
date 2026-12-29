//! The first session's setup: the Settings pages a new user needs, one step
//! per screen. A step is the page itself; only what surrounds it differs, so
//! nothing here knows what a page contains.
use super::{Message, State, button, heading, kit};
use crate::Page;
use canopa_ui::{
    accessibility::{Node, semantic},
    direction,
};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, space, text},
};

const STEPS: [Page; 6] = [
    Page::Region,
    Page::Input,
    Page::Network,
    Page::DateTime,
    Page::Privacy,
    Page::Personal,
];
/// Focus id of the button that goes on.
pub(super) const NEXT: &str = "settings-setup-next";

/// The setup's own state; the step shown is the selected page.
#[derive(Debug, Default)]
pub(super) struct Setup {
    /// Go on once the save that is running succeeds.
    advance: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Back,
    /// Go on without this step's unsaved edits.
    Skip,
    /// Save this step's edits, then go on.
    Next,
}

fn name(page: Page) -> String {
    match page {
        Page::Region => fl!("settings-setup-language"),
        Page::Input => fl!("settings-setup-keyboard"),
        Page::Network => fl!("settings-setup-network"),
        Page::DateTime => fl!("settings-setup-time-zone"),
        Page::Privacy => fl!("settings-setup-privacy"),
        Page::Personal => fl!("settings-setup-appearance"),
        other => other.title(),
    }
}

impl State {
    /// Show the setup instead of Settings' own sidebar and footer.
    pub(super) fn start_setup(&mut self) -> Task<Message> {
        self.setup = Some(Setup::default());
        Task::batch([
            self.update(Message::Page(STEPS[0])),
            // Enter alone walks through the steps from the start.
            iced::widget::operation::focus(NEXT),
        ])
    }

    fn step(&self) -> usize {
        STEPS
            .iter()
            .position(|page| *page == self.page)
            .unwrap_or(0)
    }

    /// Whether Next would leave edits behind that cannot be saved.
    fn can_go_on(&self) -> bool {
        !self.busy && (!self.page_dirty() || self.can_save())
    }

    pub(super) fn setup_action(&mut self, action: Action) -> Task<Message> {
        let step = self.step();
        match action {
            _ if self.setup.is_none() || self.busy => Task::none(),
            Action::Back if step > 0 => self.update(Message::Page(STEPS[step - 1])),
            Action::Back => Task::none(),
            Action::Next if self.page_dirty() => {
                if !self.can_save() {
                    return Task::none();
                }
                self.setup = Some(Setup { advance: true });
                self.update(Message::Save)
            }
            Action::Next => self.go_on(),
            Action::Skip => {
                let discard = if self.page_dirty() {
                    self.reload_page()
                } else {
                    Task::none()
                };
                Task::batch([discard, self.go_on()])
            }
        }
    }

    /// A page's save ended: go on if Next asked for it and it succeeded.
    /// An error stays on screen with its step; a program that did not reload
    /// does not matter, because the desktop starts after the setup.
    pub(super) fn setup_saved(&mut self, succeeded: bool) -> Task<Message> {
        let asked = self
            .setup
            .as_mut()
            .is_some_and(|setup| std::mem::take(&mut setup.advance));
        if asked && succeeded {
            self.go_on()
        } else {
            Task::none()
        }
    }

    /// The next step, or the end: a step left with Back can hold edits, and
    /// closing asks about those.
    fn go_on(&mut self) -> Task<Message> {
        self.update(match STEPS.get(self.step() + 1) {
            Some(page) => Message::Page(*page),
            None => Message::CloseRequested,
        })
    }

    pub(super) fn setup_steps(&self) -> Element<'_, Message> {
        let current = self.step();
        let steps = STEPS.iter().enumerate().map(|(index, page)| {
            let title = name(*page);
            let selected = index == current;
            semantic(
                Node::option(title.clone(), selected)
                    .key(format!("settings-setup-step-{}", page.entry().id))
                    .position(index + 1, STEPS.len()),
                container(
                    direction::row([
                        kit::glyph(
                            if index < current {
                                "check"
                            } else {
                                page.entry().id
                            },
                            18.0,
                            if selected {
                                kit::Tint::Accent
                            } else {
                                kit::Tint::Muted
                            },
                        ),
                        text(title)
                            .size(kit::size::BODY)
                            .font(if selected {
                                kit::strong_font(iced::font::Weight::Semibold)
                            } else {
                                kit::font()
                            })
                            .style(move |theme| text::Style {
                                color: selected.then(|| kit::on_selection(theme)),
                            })
                            .width(Length::Fill)
                            .align_x(direction::text_start())
                            .into(),
                    ])
                    .spacing(11)
                    .align_y(Alignment::Center),
                )
                .padding([7, 10]),
            )
        });
        semantic(
            Node::list(fl!("settings-setup-title")).key("settings-setup-steps"),
            container(
                column![
                    container(
                        heading(fl!("settings-setup-title"), 18)
                            .width(Length::Fill)
                            .align_x(direction::text_start())
                    )
                    .padding([0, 10]),
                    column(steps).spacing(2),
                ]
                .spacing(16),
            )
            .width(236)
            .height(Length::Fill)
            .padding(iced::Padding::from([30, 12]))
            .style(|theme| container::Style::default().background(kit::sidebar_background(theme))),
        )
    }

    pub(super) fn setup_footer(&self) -> Element<'_, Message> {
        let step = self.step();
        let last = step + 1 == STEPS.len();
        let normal = |key: &'static str, label, message| {
            button(
                key,
                label,
                (!self.busy).then_some(Message::Setup(message)),
                canopa_ui::Action::Normal,
                Length::Shrink,
                self.busy,
            )
        };
        let mut actions = vec![space().width(Length::Fill).into()];
        if step > 0 {
            actions.push(normal(
                "settings-setup-back",
                fl!("settings-setup-back"),
                Action::Back,
            ));
        }
        // Skipping the last step without edits is finishing.
        if !last || self.page_dirty() {
            actions.push(normal(
                "settings-setup-skip",
                fl!("settings-setup-skip"),
                Action::Skip,
            ));
        }
        actions.push(button(
            NEXT,
            if last {
                fl!("settings-setup-finish")
            } else {
                fl!("settings-setup-next")
            },
            self.can_go_on().then_some(Message::Setup(Action::Next)),
            canopa_ui::Action::Primary,
            Length::Shrink,
            self.busy,
        ));
        semantic(
            Node::toolbar(fl!("settings-setup-title")).key("settings-setup-footer"),
            kit::footer(
                direction::row(actions)
                    .align_y(Alignment::Center)
                    .spacing(10),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_saves_its_edits_before_the_next_and_can_be_skipped() {
        let (_root, mut state) = crate::ui::tests::fresh();
        let _ = state.start_setup();
        assert_eq!(state.page, Page::Region);
        drop(state.view());
        // Ctrl+Page Up does not leave the first step.
        let _ = state.update(Message::StepPage(-1));
        assert_eq!(state.page, Page::Region);
        for expected in &STEPS[1..] {
            let _ = state.update(Message::Setup(Action::Next));
            assert_eq!(state.page, *expected);
            drop(state.view());
        }

        let dark = |state: &State| {
            state.personal.value.values.appearance.color_scheme == canopa_theme::ColorScheme::Dark
        };
        assert!(dark(&state));
        let _ = state.update(Message::Light(true));
        let _ = state.update(Message::Setup(Action::Next));
        assert!(state.busy, "the last step saves before finishing");
        let _ = state.update(Message::Stored(Err("read-only".into())));
        assert_eq!(state.notice, "read-only");
        assert!(state.page_dirty() && !state.closing);
        // The failed save is over: a later one does not move on by itself.
        assert!(!state.setup.as_ref().unwrap().advance);

        let _ = state.update(Message::Setup(Action::Back));
        assert_eq!(state.page, Page::Privacy);
        let _ = state.update(Message::Setup(Action::Next));
        assert!(!dark(&state), "Back keeps the edits");
        let _ = state.update(Message::Setup(Action::Skip));
        assert!(dark(&state));
        assert!(!state.closing, "nothing is left to ask about");
    }
}
