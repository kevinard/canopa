//! Small Iced authentication surface shared by metadata and document delivery.
//! Only the private descriptor carries its answer; ordinary output is a bool.
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
use crate::print::{
    Context,
    authentication::{Challenge, Credentials, Field, Kind, Secret, Transport},
};
use canopa_ui::accessibility::Role;
use iced::{
    Element, Event, Length, Size, Subscription, Task, Theme, keyboard,
    widget::{column, container, text, text_input},
    window,
};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub(crate) challenge: Challenge,
    pub(crate) context: Context,
    pub(crate) channel: i32,
}
impl Request {
    fn validate(&self) -> anyhow::Result<()> {
        self.challenge.validate()?;
        anyhow::ensure!(
            self.challenge.interactive,
            "Cached authentication cannot open a dialog"
        );
        anyhow::ensure!(
            self.context.app_id.len() <= 256
                && [
                    &self.context.app_id,
                    &self.context.title,
                    &self.context.parent_window
                ]
                .iter()
                .all(|v| v.len() <= 4096 && !v.contains('\0')),
            "Invalid printer authentication context"
        );
        Ok(())
    }
}
pub fn run(request: Request, appearance: canopa_theme::Appearance) -> anyhow::Result<bool> {
    request.validate()?;
    let mut channel = crate::print::file_target::inherited_channel(request.channel)?;
    channel.set_write_timeout(Some(Duration::from_secs(2)))?;
    let font = canopa_ui::font(&appearance);
    let theme = canopa_ui::theme(appearance);
    let output = Arc::new(Mutex::new(None));
    let result = output.clone();
    let challenge = request.challenge.clone();
    iced::daemon(
        move || {
            let settings = window::Settings {
                size: Size::new(580., 480.),
                min_size: Some(Size::new(420., 340.)),
                exit_on_close_request: false,
                platform_specific: window::settings::PlatformSpecific {
                    application_id: "org.canopa.Portal".into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let parent = request
                .context
                .parent_window
                .strip_prefix("wayland:")
                .unwrap_or_default();
            let (window, opening) =
                window::open_dialog(parent.to_owned(), request.context.modal, settings);
            let mut form = Form::new(request.clone(), theme.clone(), result.clone());
            form.window = Some(window);
            form.accessibility = Some(a11y::Accessibility::new("canopa-print-sign-in", WINDOW_KEY));
            (form, opening.map(|_| Message::Opened))
        },
        Form::update,
        Form::view,
    )
    .title(|_: &Form, _| window_title())
    .theme(|app: &Form, _| app.theme.clone())
    .subscription(Form::subscription)
    .default_font(font)
    .run()
    .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let credentials = output.lock().expect("printer authentication result").take();
    if let Some(credentials) = credentials {
        let frame = Credentials::encode(&challenge, Some(&credentials))?;
        channel.write_all(&(frame.bytes().len() as u32).to_be_bytes())?;
        channel.write_all(frame.bytes())?;
        Ok(true)
    } else {
        Ok(false)
    }
}
/// The AT-SPI window of the sign-in question.
const WINDOW_KEY: &str = "print-sign-in";

fn window_title() -> String {
    fl!(
        "portal-window-title",
        title = fl!("portal-print-auth-title")
    )
}

#[derive(Clone)]
enum Message {
    Opened,
    Value(usize, Arc<Secret>),
    Authenticate,
    Cancel,
    Event(Event),
    Accessibility(canopa_ui::accessibility::Event<Message>),
}

impl canopa_ui::accessibility::Message for Message {
    fn accessibility(event: canopa_ui::accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Keyboard events can contain typed text too. Neither edits nor events
        // expose that text through an Iced message's debugging implementation.
        f.write_str(match self {
            Self::Opened => "Opened",
            Self::Value(..) => "Value(<redacted>)",
            Self::Authenticate => "Authenticate",
            Self::Cancel => "Cancel",
            Self::Event(_) => "Event(<redacted>)",
            Self::Accessibility(_) => "Accessibility(<redacted>)",
        })
    }
}
struct Form {
    requester: String,
    request: Request,
    theme: Theme,
    values: Vec<Secret>,
    output: Arc<Mutex<Option<Credentials>>>,
    completed: bool,
    window: Option<window::Id>,
    accessibility: Option<a11y::Accessibility<Message>>,
}
impl Form {
    fn new(request: Request, theme: Theme, output: Arc<Mutex<Option<Credentials>>>) -> Self {
        let values = request
            .challenge
            .fields()
            .iter()
            .map(|field| {
                Secret::copy(if *field == Field::Username {
                    request.challenge.suggested_user.as_bytes()
                } else {
                    b""
                })
            })
            .collect();
        Self {
            requester: dialog_ui::requester(&request.context.app_id),
            request,
            theme,
            values,
            output,
            completed: false,
            window: None,
            accessibility: None,
        }
    }
    fn subscription(&self) -> Subscription<Message> {
        let input = iced::event::listen().map(Message::Event);
        match &self.accessibility {
            Some(state) => Subscription::batch([input, state.bridge.subscription()]),
            None => input,
        }
    }
    fn exit(&mut self) -> Task<Message> {
        self.completed = true;
        if let Some(state) = &mut self.accessibility {
            state.close();
        }
        iced::exit()
    }
    fn valid(&self) -> bool {
        Credentials::validate_values(&self.values, &self.request.challenge).is_ok()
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
        if self.completed {
            return Task::none();
        }
        match message {
            Message::Opened => {
                if let (Some(state), Some(window)) = (&mut self.accessibility, self.window) {
                    state.opened(&window_title(), window);
                }
                let index = self
                    .request
                    .challenge
                    .fields()
                    .iter()
                    .enumerate()
                    .find(|(i, field)| {
                        **field == Field::Username && self.values[*i].bytes().is_empty()
                    })
                    .map(|(i, _)| i)
                    .or_else(|| {
                        self.request
                            .challenge
                            .fields()
                            .iter()
                            .position(|field| *field == Field::Password)
                    })
                    .unwrap_or(0);
                return iced::widget::operation::focus(format!("print-auth-field-{index}"));
            }
            Message::Value(index, value)
                if index < self.values.len() && value.bytes().len() <= 1023 =>
            {
                self.values[index] =
                    Arc::try_unwrap(value).unwrap_or_else(|value| Secret::copy(value.bytes()));
            }
            Message::Authenticate if self.valid() => {
                *self.output.lock().expect("printer authentication result") = Some(Credentials {
                    values: std::mem::take(&mut self.values),
                });
                return self.exit();
            }
            Message::Cancel | Message::Event(Event::Window(window::Event::CloseRequested)) => {
                self.values.clear();
                return self.exit();
            }
            Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key, modifiers, ..
            })) => {
                if key == keyboard::Key::Named(keyboard::key::Named::Escape) {
                    return self.apply(Message::Cancel);
                }
                if dialog_ui::confirms(&key, modifiers) {
                    return self.apply(Message::Authenticate);
                }
                if key == keyboard::Key::Named(keyboard::key::Named::Tab) {
                    return if modifiers.shift() {
                        iced::widget::operation::focus_previous()
                    } else {
                        iced::widget::operation::focus_next()
                    };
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
            Node::dialog(fl!("portal-print-auth-title"))
                .key("print-auth-dialog")
                .modal(self.request.context.modal)
                .description(fl!(
                    "portal-requested-by",
                    requester = self.requester.as_str()
                )),
            self.content(),
        )
    }
    fn content(&self) -> Element<'_, Message> {
        if self.completed {
            return container(text(fl!("portal-print-auth-closing")))
                .padding(20)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(dialog_ui::surface)
                .into();
        }
        let challenge = &self.request.challenge;
        let mut content = column![
            semantic(
                Node::heading(fl!("portal-print-auth-title"), 1),
                dialog_ui::heading(fl!("portal-print-auth-title"))
            ),
            text(if self.request.context.title.is_empty() {
                fl!("portal-print-document")
            } else {
                self.request.context.title.clone()
            })
            .size(18),
            dialog_ui::detail(fl!(
                "portal-requested-by",
                requester = self.requester.as_str()
            ))
        ]
        .spacing(12)
        .width(Length::Fill);
        let endpoint = format!("{}:{}", challenge.endpoint.server, challenge.endpoint.port);
        let target = match &challenge.kind {
            Kind::Server { realm, .. } if !realm.is_empty() => {
                fl!("portal-print-auth-realm", realm = realm.as_str())
            }
            Kind::Server { .. } => fl!("portal-print-auth-server-label"),
            Kind::Queue { destination, .. } => fl!(
                "portal-print-auth-queue-label",
                printer = format!(
                    "{}{}",
                    destination.queue,
                    destination
                        .instance
                        .as_ref()
                        .map(|i| format!(" / {i}"))
                        .unwrap_or_default()
                )
            ),
        };
        content = content.push(
            container(
                column![
                    dialog_ui::detail(target).size(13),
                    text(endpoint).size(18),
                    dialog_ui::detail(match challenge.endpoint.transport {
                        Transport::Local => fl!("portal-print-auth-local"),
                        Transport::Loopback => fl!("portal-print-auth-loopback"),
                        Transport::Tls => fl!("portal-print-auth-tls"),
                    })
                    .size(13),
                ]
                .spacing(4),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(dialog_ui::card),
        );
        if challenge.attempt > 1 {
            content = content.push(semantic(
                Node::alert(fl!("portal-print-auth-rejected")).key("print-auth-rejected"),
                text(fl!("portal-print-auth-rejected")).size(14),
            ));
        }
        for (index, field) in challenge.fields().iter().enumerate() {
            let label = match field {
                Field::Domain => fl!("portal-print-auth-domain"),
                Field::Username => fl!("portal-print-auth-username"),
                Field::Password => fl!("portal-print-auth-password"),
            };
            let value = std::str::from_utf8(self.values[index].bytes()).expect("Iced UTF-8 input");
            let placeholder = if *field == Field::Password {
                fl!("portal-print-auth-password-placeholder")
            } else {
                String::new()
            };
            let edit = move |value| Message::Value(index, Arc::new(Secret::from_string(value)));
            // The password is never published; a screen reader hears only its role.
            let node = if *field == Field::Password {
                Node::new(Role::PasswordInput).label(label.clone())
            } else {
                Node::text_input(label.clone(), value).on_text(edit)
            }
            .key(format!("print-auth-{index}"));
            content = content.push(
                column![
                    dialog_ui::section(label),
                    semantic(
                        node,
                        text_input(&placeholder, value)
                            .id(format!("print-auth-field-{index}"))
                            .style(dialog_ui::field)
                            .padding([7, 10])
                            .secure(*field == Field::Password)
                            .on_input(edit)
                    )
                ]
                .spacing(4),
            );
        }
        if !self.valid() {
            content = content.push(semantic(
                Node::status(fl!("portal-print-auth-invalid")).key("print-auth-invalid"),
                text(fl!("portal-print-auth-invalid")).size(14),
            ));
        }
        content = content.push(
            text(fl!("portal-print-auth-not-saved"))
                .size(13)
                .style(canopa_ui::muted),
        );
        let actions = dialog_ui::confirm_footer(
            self.valid(),
            [
                dialog_ui::labelled(
                    "print-auth-cancel",
                    fl!("portal-cancel"),
                    Some(Message::Cancel),
                    canopa_ui::Action::Normal,
                ),
                dialog_ui::confirm(
                    "print-auth-authenticate",
                    fl!("portal-print-auth-authenticate"),
                    self.valid().then_some(Message::Authenticate),
                ),
            ],
        );
        dialog_ui::layout(content, actions)
    }
}

#[cfg(test)]
mod tests;
