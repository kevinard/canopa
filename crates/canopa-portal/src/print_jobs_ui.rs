//! Display-only Iced child. The backend retains policy, job proofs and secrets.
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
use crate::print::{
    jobs_review::{Command, Configuration, Entry, Response},
    live_jobs::Status,
    worker::Destination,
};
use iced::{
    Element, Event, Length, Size, Subscription, Task, Theme, keyboard,
    widget::{column, container, pick_list, scrollable, text},
    window,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    runtime::Handle,
    sync::Mutex,
};

#[derive(Clone, Debug, PartialEq)]
struct Choice {
    destination: Destination,
    label: String,
}
impl std::fmt::Display for Choice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.label)
    }
}
pub fn run(
    configuration: Configuration,
    appearance: canopa_theme::Appearance,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        configuration.context.parent_window.len() <= 4096
            && !configuration.context.parent_window.contains('\0'),
        "Invalid printer review parent"
    );
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let channel = crate::print::file_target::inherited_channel(configuration.channel)?;
    channel.set_nonblocking(true)?;
    let channel = {
        let _entered = runtime.enter();
        Arc::new(Mutex::new(tokio::net::UnixStream::from_std(channel)?))
    };
    let theme = canopa_ui::theme(appearance.clone());
    let handle = runtime.handle().clone();
    let result = iced::daemon(
        move || {
            let (window, open) = window::open_dialog(
                configuration
                    .context
                    .parent_window
                    .strip_prefix("wayland:")
                    .unwrap_or_default()
                    .to_owned(),
                false,
                window::Settings {
                    size: Size::new(680., 320.),
                    min_size: Some(Size::new(550., 290.)),
                    exit_on_close_request: false,
                    platform_specific: window::settings::PlatformSpecific {
                        application_id: "org.canopa.Portal".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            let mut app = Review {
                theme: theme.clone(),
                runtime: handle.clone(),
                channel: channel.clone(),
                printers: vec![],
                destination: None,
                entries: vec![],
                selected: None,
                busy: false,
                generation: 0,
                notice: None,
                error: None,
                closed: false,
                window,
                accessibility: Some(a11y::Accessibility::new("canopa-print-jobs", WINDOW_KEY)),
            };
            let list = app.request(Command::List { destination: None });
            (app, Task::batch([open.map(|_| Message::Opened), list]))
        },
        Review::update,
        Review::view,
    )
    .title(|_: &Review, _| window_title())
    .theme(|app: &Review, _| app.theme.clone())
    .subscription(Review::subscription)
    .default_font(canopa_ui::font(&appearance))
    .run();
    runtime.shutdown_timeout(Duration::from_secs(1));
    result.map_err(|error| anyhow::anyhow!(error.to_string()))
}

/// The AT-SPI window of the job review.
const WINDOW_KEY: &str = "print-jobs";

fn window_title() -> String {
    fl!("portal-window-title", title = fl!("portal-jobs-title"))
}

struct Review {
    theme: Theme,
    runtime: Handle,
    channel: Arc<Mutex<tokio::net::UnixStream>>,
    printers: Vec<Choice>,
    destination: Option<Destination>,
    entries: Vec<Entry>,
    selected: Option<String>,
    busy: bool,
    generation: u64,
    notice: Option<String>,
    error: Option<String>,
    closed: bool,
    window: window::Id,
    accessibility: Option<a11y::Accessibility<Message>>,
}
#[derive(Clone, Debug)]
enum Message {
    Opened,
    Refresh,
    Destination(Choice),
    Select(String),
    Authenticate,
    OpenPrinterSettings,
    PrinterSettingsClosed,
    PrinterSettingsFailed,
    Replied(u64, Result<Response, String>),
    Close,
    Event(Event),
    Accessibility(canopa_ui::accessibility::Event<Message>),
}

impl canopa_ui::accessibility::Message for Message {
    fn accessibility(event: canopa_ui::accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}
impl Review {
    fn subscription(&self) -> Subscription<Message> {
        let input = iced::event::listen().map(Message::Event);
        match &self.accessibility {
            Some(state) => Subscription::batch([input, state.bridge.subscription()]),
            None => input,
        }
    }
    fn entry(&self) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| Some(&entry.key) == self.selected.as_ref())
    }
    fn request(&mut self, command: Command) -> Task<Message> {
        self.busy = true;
        self.error = None;
        self.generation += 1;
        let generation = self.generation;
        let channel = self.channel.clone();
        let task = self.runtime.spawn(async move {
            let mut channel = channel.lock().await;
            let mut bytes = serde_json::to_vec(&command)?;
            anyhow::ensure!(bytes.len() < 4096, "Printer review command exceeds limits");
            bytes.push(b'\n');
            channel.write_all(&bytes).await?;
            let mut reader = BufReader::new(&mut *channel);
            let mut bytes = Vec::new();
            (&mut reader)
                .take(crate::process::MAX_MESSAGE_BYTES as u64 + 1)
                .read_until(b'\n', &mut bytes)
                .await?;
            anyhow::ensure!(
                bytes.len() <= crate::process::MAX_MESSAGE_BYTES && bytes.last() == Some(&b'\n'),
                "Printer review response unavailable"
            );
            Ok::<_, anyhow::Error>(serde_json::from_slice::<Response>(&bytes)?)
        });
        Task::perform(
            async move {
                task.await
                    .map_err(|_| fl!("portal-jobs-stopped"))?
                    .map_err(|_| fl!("portal-jobs-communication-failed"))
            },
            move |response| Message::Replied(generation, response),
        )
    }
    /// Handle a message, then refresh the accessibility tree if one is read.
    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Accessibility(event) = message {
            return a11y::update(&mut self.accessibility, event);
        }
        let task = self.apply(message);
        a11y::refresh(&mut self.accessibility, task)
    }
    fn apply(&mut self, message: Message) -> Task<Message> {
        if self.closed {
            return Task::none();
        }
        match message {
            Message::Close
            | Message::Event(Event::Window(window::Event::CloseRequested))
            | Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })) => {
                self.closed = true;
                if let Some(state) = &mut self.accessibility {
                    state.close();
                }
                return iced::exit();
            }
            Message::Opened => {
                if let Some(state) = &mut self.accessibility {
                    state.opened(&window_title(), self.window);
                }
            }
            Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key, modifiers, ..
            })) => {
                if dialog_ui::confirms(&key, modifiers) {
                    return self.apply(Message::Authenticate);
                }
                if let Some(index) = dialog_ui::arrow(
                    &key,
                    self.entries
                        .iter()
                        .position(|entry| Some(&entry.key) == self.selected.as_ref()),
                    self.entries.len(),
                ) {
                    return self.apply(Message::Select(self.entries[index].key.clone()));
                }
            }
            Message::OpenPrinterSettings => {
                self.notice = None;
                let launch = self.runtime.spawn(async {
                    let mut command = tokio::process::Command::new("canopa-settings");
                    command.args(["--page", "printers"]);
                    let mut child = command.spawn()?;
                    child.wait().await
                });
                return Task::future(async move {
                    match launch.await {
                        Ok(Ok(status)) if status.success() => Message::PrinterSettingsClosed,
                        _ => Message::PrinterSettingsFailed,
                    }
                });
            }
            Message::PrinterSettingsFailed => {
                self.notice = Some(fl!("portal-jobs-settings-failed"));
            }
            Message::Refresh if !self.busy => {
                self.selected = None;
                self.entries.clear();
                return self.request(Command::List {
                    destination: self.destination.clone(),
                });
            }
            Message::Destination(choice) if !self.busy => {
                self.destination = Some(choice.destination);
                self.entries.clear();
                self.selected = None;
                self.notice = None;
                return self.request(Command::List {
                    destination: self.destination.clone(),
                });
            }
            Message::Select(key)
                if !self.busy && self.entries.iter().any(|entry| entry.key == key) =>
            {
                self.selected = Some(key);
            }
            Message::Authenticate if !self.busy => {
                if let Some(entry) = self.entry().filter(|entry| {
                    entry.status == Status::NeedsAuthentication && entry.authenticate
                }) {
                    let key = entry.key.clone();
                    self.notice = None;
                    return self.request(Command::Authenticate { key });
                }
            }
            Message::Replied(generation, response) if generation == self.generation => {
                self.busy = false;
                match response {
                    Ok(Response::Listing {
                        printers,
                        destination,
                        entries,
                    }) => {
                        self.printers = printers
                            .into_iter()
                            .map(|printer| Choice {
                                label: format!(
                                    "{} — {}",
                                    printer.label,
                                    printer.destination.name()
                                ),
                                destination: printer.destination,
                            })
                            .collect();
                        self.destination = destination;
                        self.selected = self
                            .selected
                            .take()
                            .filter(|key| entries.iter().any(|entry| &entry.key == key));
                        self.entries = entries;
                    }
                    Ok(Response::SignedIn {
                        acknowledged,
                        cancelled,
                    }) => {
                        self.notice = Some(if acknowledged {
                            fl!("portal-jobs-signed-in")
                        } else if cancelled {
                            fl!("portal-jobs-sign-in-cancelled")
                        } else {
                            fl!("portal-jobs-sign-in-unconfirmed")
                        });
                        self.entries.clear();
                        self.selected = None;
                        return self.request(Command::List {
                            destination: self.destination.clone(),
                        });
                    }
                    Ok(Response::Failed { message }) | Err(message) => {
                        self.entries.clear();
                        self.selected = None;
                        self.error = Some(message);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }
    fn view(&self, _: window::Id) -> Element<'_, Message> {
        a11y::dialog_window(
            WINDOW_KEY,
            window_title(),
            Node::dialog(fl!("portal-jobs-title"))
                .key("print-jobs-dialog")
                .busy(self.busy),
            self.content(),
        )
    }
    fn content(&self) -> Element<'_, Message> {
        let mut entries = column![].spacing(8).width(Length::Fill);
        for (index, entry) in self.entries.iter().enumerate() {
            let selected = self.selected.as_ref() == Some(&entry.key);
            let select = (!self.busy).then(|| Message::Select(entry.key.clone()));
            entries = entries.push(semantic(
                Node::option(&entry.title, selected)
                    .key(format!("print-job-{}", entry.key))
                    .description(fl!(
                        "portal-jobs-entry",
                        job = entry.job.to_string(),
                        status = status(entry.status)
                    ))
                    .position(index + 1, self.entries.len())
                    .disabled(self.busy)
                    .focused(selected)
                    .hide_text()
                    .on_click(select.clone()),
                canopa_ui::action(
                    column![
                        text(&entry.title).size(16),
                        text(fl!(
                            "portal-jobs-entry",
                            job = entry.job.to_string(),
                            status = status(entry.status)
                        ))
                        .size(13)
                    ]
                    .spacing(5),
                    select,
                    canopa_ui::Action::Normal,
                    selected,
                )
                .width(Length::Fill),
            ));
        }
        let details: Element<'_, Message> = if let Some(entry) = self.entry() {
            let mut details = column![
                semantic(
                    Node::heading(&entry.title, 2),
                    dialog_ui::heading(&entry.title)
                ),
                text(status(entry.status)),
                text(fl!("portal-jobs-existing-document"))
            ]
            .spacing(16);
            if entry.status == Status::NeedsAuthentication {
                let sign_in = (!self.busy && entry.authenticate).then_some(Message::Authenticate);
                details = details.push(semantic(
                    Node::button(fl!("portal-jobs-sign-in"))
                        .key("print-jobs-sign-in")
                        .shortcut("Ctrl+Enter")
                        .disabled(sign_in.is_none())
                        .on_click(sign_in.clone()),
                    canopa_ui::action(
                        text(fl!("portal-jobs-sign-in")),
                        sign_in,
                        canopa_ui::Action::Normal,
                        true,
                    ),
                ));
                if !entry.authenticate {
                    details = details.push(text(fl!("portal-jobs-identity-unconfirmed")));
                }
            }
            details.into()
        } else {
            let empty_detail = if self.busy
                || self.error.is_some()
                || self.destination.is_none() && !self.printers.is_empty()
            {
                None
            } else if self.printers.is_empty() {
                Some(fl!("portal-jobs-setup-detail"))
            } else if self.entries.is_empty() {
                self.printers
                    .iter()
                    .find(|choice| Some(&choice.destination) == self.destination.as_ref())
                    .map(|choice| fl!("portal-jobs-empty-for", printer = choice.to_string()))
            } else {
                Some(fl!("portal-jobs-held-hint"))
            };
            let summary = if self.busy {
                fl!("portal-recovery-checking")
            } else if self.error.is_some() {
                fl!("portal-jobs-unavailable")
            } else if self.printers.is_empty() {
                fl!("portal-jobs-no-printers")
            } else if self.destination.is_none() {
                fl!("portal-jobs-select-printer")
            } else if self.entries.is_empty() {
                fl!("portal-jobs-empty")
            } else {
                fl!("portal-jobs-select-job")
            };
            let mut summary = column![semantic(
                Node::status(summary.clone()).key("print-jobs-status"),
                dialog_ui::heading(summary).size(18),
            )]
            .spacing(8);
            if let Some(detail) = empty_detail {
                summary = summary.push(dialog_ui::detail(detail));
            }
            if self.printers.is_empty() && !self.busy && self.error.is_none() {
                summary = summary.push(dialog_ui::labelled(
                    "print-jobs-settings",
                    fl!("portal-jobs-open-settings"),
                    Some(Message::OpenPrinterSettings),
                    canopa_ui::Action::Normal,
                ));
            }
            summary.into()
        };
        let selected = self
            .printers
            .iter()
            .position(|choice| Some(&choice.destination) == self.destination.as_ref());
        let details = container(details)
            .padding(16)
            .width(Length::Fill)
            .style(dialog_ui::card);
        let mut content = column![
            canopa_ui::direction::row([
                semantic(
                    Node::heading(fl!("portal-jobs-title"), 1),
                    dialog_ui::heading(fl!("portal-jobs-title")).width(Length::Fill),
                ),
                dialog_ui::labelled(
                    "print-jobs-refresh",
                    fl!("portal-print-refresh"),
                    (!self.busy).then_some(Message::Refresh),
                    canopa_ui::Action::Normal,
                ),
            ])
            .align_y(iced::Center)
            .spacing(10),
        ]
        .spacing(14);
        if !self.printers.is_empty() {
            content = content.push(
                column![
                    dialog_ui::section(fl!("portal-jobs-printer")),
                    a11y::combo_box(
                        "print-jobs-printer",
                        fl!("portal-jobs-printer"),
                        self.printers
                            .iter()
                            .map(|choice| {
                                (choice.label.clone(), Message::Destination(choice.clone()))
                            })
                            .collect(),
                        selected,
                        pick_list(
                            self.printers.clone(),
                            selected.map(|index| self.printers[index].clone()),
                            Message::Destination
                        )
                        .placeholder(fl!("portal-jobs-select-printer"))
                        .width(Length::Fill),
                    ),
                ]
                .spacing(5),
            );
        }
        let details = scrollable(details)
            .style(canopa_ui::scrollbar)
            .height(Length::Fill);
        let body: Element<'_, Message> = if self.entries.is_empty() {
            details.width(Length::Fill).into()
        } else {
            canopa_ui::direction::row([
                semantic(
                    Node::list(fl!("portal-jobs-title")).key("print-jobs-list"),
                    scrollable(entries)
                        .style(canopa_ui::scrollbar)
                        .spacing(6)
                        .width(Length::FillPortion(2)),
                ),
                details.width(Length::FillPortion(3)).into(),
            ])
            .spacing(16)
            .height(Length::Fill)
            .into()
        };
        content = content.push(body);
        if let Some(notice) = &self.notice {
            content = content.push(semantic(
                Node::status(notice).key("print-jobs-notice"),
                text(notice),
            ));
        }
        if let Some(error) = &self.error {
            content = content.push(semantic(
                Node::alert(error).key("print-jobs-error"),
                text(error),
            ));
        }
        let actions = dialog_ui::footer([dialog_ui::labelled(
            "print-jobs-close",
            fl!("portal-close"),
            Some(Message::Close),
            canopa_ui::Action::Normal,
        )]);
        dialog_ui::frame(
            container(content)
                .padding([20, 24])
                .width(Length::Fill)
                .height(Length::Fill),
            actions,
        )
    }
}
fn status(status: Status) -> String {
    match status {
        Status::Receiving => fl!("portal-jobs-status-receiving"),
        Status::Queued => fl!("portal-jobs-status-queued"),
        Status::Held => fl!("portal-jobs-status-held"),
        Status::NeedsAuthentication => fl!("portal-jobs-status-needs-sign-in"),
        Status::Processing => fl!("portal-jobs-status-printing"),
        Status::Stopped => fl!("portal-jobs-status-stopped"),
        Status::Cancelled => fl!("portal-jobs-status-cancelled"),
        Status::Aborted => fl!("portal-jobs-status-aborted"),
        Status::Completed => fl!("portal-jobs-status-completed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, authenticate: bool) -> Entry {
        Entry {
            key: key.into(),
            job: 7,
            title: format!("Report {key}"),
            status: Status::NeedsAuthentication,
            authenticate,
        }
    }
    fn review(runtime: &tokio::runtime::Runtime) -> Review {
        let _entered = runtime.enter();
        let (channel, _) = tokio::net::UnixStream::pair().unwrap();
        let destination = Destination {
            queue: "Office".into(),
            instance: None,
        };
        Review {
            theme: Theme::Dark,
            runtime: runtime.handle().clone(),
            channel: Arc::new(Mutex::new(channel)),
            printers: vec![Choice {
                destination: destination.clone(),
                label: "Office".into(),
            }],
            destination: Some(destination),
            entries: vec![entry("one", false), entry("two", true)],
            selected: None,
            busy: false,
            generation: 0,
            notice: None,
            error: None,
            closed: false,
            window: window::Id::unique(),
            accessibility: None,
        }
    }
    fn pressed(key: keyboard::key::Named, modifiers: keyboard::Modifiers) -> Message {
        Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            modified_key: keyboard::Key::Named(key),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }))
    }

    #[test]
    fn arrows_choose_a_job_and_ctrl_enter_signs_in_where_possible() {
        use keyboard::key::Named;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut review = review(&runtime);
        let plain = keyboard::Modifiers::default();
        let _ = review.update(pressed(Named::ArrowDown, plain));
        assert_eq!(review.selected.as_deref(), Some("one"));
        let _ = review.update(pressed(Named::Enter, keyboard::Modifiers::CTRL));
        assert!(!review.busy);
        let _ = review.update(pressed(Named::ArrowDown, plain));
        assert_eq!(review.selected.as_deref(), Some("two"));
        let _ = review.update(pressed(Named::Enter, plain));
        assert!(!review.busy);
        let _ = review.update(pressed(Named::Enter, keyboard::Modifiers::CTRL));
        assert!(review.busy);
    }

    #[cfg(feature = "accessibility-testing")]
    #[test]
    fn native_jobs_and_sign_in_send_the_input_messages() {
        if !canopa_ui::accessibility::testing::isolated(
            "print_jobs_ui::tests::native_jobs_and_sign_in_send_the_input_messages",
        ) {
            return;
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut review = review(&runtime);
            let mut native =
                a11y::native::Native::open(WINDOW_KEY, &window_title(), Size::new(680., 420.))
                    .await;
            native.publish(review.view(review.window)).await;
            native.find(&fl!("portal-jobs-printer"), "combo box").await;
            let message = native.click("Report two", "list item").await;
            assert!(matches!(&message, Message::Select(key) if key == "two"));
            let _ = review.update(message);
            native.publish(review.view(review.window)).await;
            let message = native
                .click(&fl!("portal-jobs-sign-in"), "push button")
                .await;
            assert!(matches!(message, Message::Authenticate));
            native.close().await;
        });
    }
}
