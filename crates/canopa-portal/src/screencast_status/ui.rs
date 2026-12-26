use super::Input;
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
use iced::{
    Element, Event, Length, Size, Subscription, Task, Theme, keyboard,
    widget::{column, container, scrollable, text},
    window,
};
use std::io::Write;
use std::sync::Mutex;

pub(super) fn run(
    input: Input,
    appearance: canopa_theme::Appearance,
    mut lease: impl std::io::BufRead + Send + 'static,
) -> anyhow::Result<()> {
    let (gone, lost) = futures_channel::oneshot::channel();
    std::thread::Builder::new()
        .name("sharing-control-lease".into())
        .spawn(move || {
            let _ = lease.fill_buf(); // EOF or any unexpected command retires the surface.
            let _ = gone.send(());
        })?;
    let font = canopa_ui::font(&appearance);
    let theme = canopa_ui::theme(appearance);
    let lost = Mutex::new(Some(lost));
    iced::daemon(
        move || {
            let (window, opening) = window::open(window::Settings {
                size: Size::new(
                    500.0,
                    if input.sources.is_empty() {
                        360.0
                    } else {
                        420.0
                    },
                ),
                resizable: false,
                exit_on_close_request: false,
                platform_specific: window::settings::PlatformSpecific {
                    application_id: "org.canopa.Portal".into(),
                    ..Default::default()
                },
                ..Default::default()
            });
            (
                Controls {
                    input: input.clone(),
                    theme: theme.clone(),
                    ready: false,
                    completed: false,
                    window,
                    accessibility: Some(a11y::Accessibility::new("canopa-sharing", WINDOW_KEY)),
                },
                Task::batch([
                    opening.map(|_| Message::Opened),
                    Task::perform(
                        lost.lock()
                            .expect("sharing lease")
                            .take()
                            .expect("sharing lease receiver"),
                        |_| Message::Stop,
                    ),
                ]),
            )
        },
        Controls::update,
        Controls::view,
    )
    .title(|app: &Controls, _| app.window_title())
    .theme(|app: &Controls, _| app.theme.clone())
    .subscription(Controls::subscription)
    .default_font(font)
    .run()
    .map_err(|error| anyhow::anyhow!(error.to_string()))
}

#[derive(Clone, Debug)]
enum Message {
    Opened,
    Stop,
    Event(Event),
    Accessibility(canopa_ui::accessibility::Event<Message>),
}

impl canopa_ui::accessibility::Message for Message {
    fn accessibility(event: canopa_ui::accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}

/// The AT-SPI window of the sharing controls.
const WINDOW_KEY: &str = "sharing";

struct Controls {
    input: Input,
    theme: Theme,
    ready: bool,
    completed: bool,
    window: window::Id,
    accessibility: Option<a11y::Accessibility<Message>>,
}
impl Controls {
    fn window_title(&self) -> String {
        fl!("portal-window-title", title = self.input.title())
    }
    fn subscription(&self) -> Subscription<Message> {
        let input = iced::event::listen().map(Message::Event);
        match &self.accessibility {
            Some(state) => Subscription::batch([input, state.bridge.subscription()]),
            None => input,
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
            Message::Opened if !self.ready => {
                let mut output = std::io::stdout().lock();
                if output
                    .write_all(b"{\"ready\":true}\n")
                    .and_then(|_| output.flush())
                    .is_err()
                {
                    return self.exit();
                }
                self.ready = true;
                let (title, window) = (self.window_title(), self.window);
                if let Some(state) = &mut self.accessibility {
                    state.opened(&title, window);
                }
            }
            Message::Stop
            | Message::Event(Event::Window(window::Event::CloseRequested))
            | Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })) => {
                return self.exit();
            }
            _ => {}
        }
        Task::none()
    }
    fn view(&self, _: window::Id) -> Element<'_, Message> {
        let requester = if self.input.requester.is_empty() {
            fl!("portal-an-application")
        } else {
            self.input.requester.clone()
        };
        let mut details = column![].spacing(10);
        if self.input.devices != 0 || self.input.clipboard {
            let mut access =
                column![dialog_ui::section(fl!("portal-sharing-active-permissions")).size(16)]
                    .spacing(5);
            if self.input.devices != 0 {
                access = access.push(semantic(
                    Node::text(self.input.control_label()).key("sharing-control"),
                    text(self.input.control_label()).size(14),
                ));
            }
            if self.input.clipboard {
                let clipboard = if self.input.capture_input {
                    fl!("portal-sharing-clipboard-capture")
                } else {
                    fl!("portal-sharing-clipboard")
                };
                access = access.push(semantic(
                    Node::text(clipboard.clone()).key("sharing-clipboard"),
                    text(clipboard).size(14),
                ));
            }
            details = details.push(
                container(access)
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(dialog_ui::card),
            );
        }
        if !self.input.sources.is_empty() {
            let mut sources =
                column![dialog_ui::section(fl!("portal-sharing-active-sources")).size(16)]
                    .spacing(5);
            for (index, name) in self.input.sources.iter().enumerate() {
                sources = sources.push(semantic(
                    Node::text(name).key(format!("sharing-source-{index}")),
                    text(name)
                        .size(14)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::None),
                ));
            }
            details = details.push(
                container(sources)
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(dialog_ui::card),
            );
        }
        let recipient = if self.input.capture_input {
            fl!("portal-sharing-input-to", requester = requester)
        } else if self.input.devices != 0 && !self.input.clipboard {
            fl!("portal-sharing-control-to", requester = requester)
        } else {
            fl!("portal-sharing-with", requester = requester)
        };
        let body = column![
            semantic(
                Node::heading(self.input.heading(), 1),
                dialog_ui::heading(self.input.heading())
            ),
            text(recipient.clone())
                .size(14)
                .width(Length::Fill)
                .height(20)
                .wrapping(iced::widget::text::Wrapping::None),
            scrollable(details)
                .style(canopa_ui::scrollbar)
                .spacing(5)
                .height(Length::Fill),
            text(self.input.hint()).size(14),
        ]
        .spacing(12);
        let actions = dialog_ui::footer([semantic(
            Node::button(self.input.stop_label())
                .key("sharing-stop")
                .shortcut("Escape")
                .on_click(Some(Message::Stop)),
            dialog_ui::danger(self.input.stop_label(), Message::Stop),
        )]);
        a11y::dialog_window(
            WINDOW_KEY,
            self.window_title(),
            Node::dialog(self.input.heading())
                .key("sharing-controls")
                .description(format!("{recipient} {}", self.input.hint())),
            dialog_ui::frame(
                container(body)
                    .padding([18, 24])
                    .width(Length::Fill)
                    .height(Length::Fill),
                actions,
            ),
        )
    }
}

#[cfg(all(test, feature = "accessibility-testing"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn native_controls_name_what_is_shared_and_stop_it() {
        if !canopa_ui::accessibility::testing::isolated(
            "screencast_status::ui::tests::native_controls_name_what_is_shared_and_stop_it",
        ) {
            return;
        }
        let controls = Controls {
            input: Input::new("Fixture", vec!["Editor".into()]).unwrap(),
            theme: Theme::Dark,
            ready: true,
            completed: false,
            window: window::Id::unique(),
            accessibility: None,
        };
        let mut native =
            a11y::native::Native::open(WINDOW_KEY, &controls.window_title(), Size::new(500., 420.))
                .await;
        native.publish(controls.view(controls.window)).await;
        native.find("Editor", "label").await;
        let message = native
            .click(&controls.input.stop_label(), "push button")
            .await;
        assert!(matches!(message, Message::Stop));
        native.close().await;
    }
}
