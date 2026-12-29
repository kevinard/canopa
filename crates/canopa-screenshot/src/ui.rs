//! The overlay on every screen: a [`Board`] with the bar at its bottom.
use crate::{
    board::Board,
    draw,
    edit::{COLORS, Editor, Screen, Tool},
    output::Kept,
};
use canopa_theme::Appearance;
use canopa_ui::accessibility::{self, Bridge, Node, semantic};
use iced::{
    Border, Color, Element, Event, Font, Length, Point, Subscription, Task, Theme, Vector,
    keyboard::{self, Key, key::Named},
    widget::{self, Space, button, container, stack, svg, text, text_input, tooltip},
    window::{self, Id},
};
use iced_exwlshell::{
    actions::{ExWlShellCustomAction, ExWlShellCustomActionWithId},
    reexport::{
        Anchor, BlurOption, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings,
        OutputOption,
    },
    settings::{LayerShellSettings, StartMode},
};
use std::sync::{Arc, Mutex};

const TEXT_FIELD: &str = "text";
const TOOLS: [Tool; 6] = [
    Tool::Arrow,
    Tool::Box,
    Tool::Pen,
    Tool::Marker,
    Tool::Text,
    Tool::Pixelate,
];

#[derive(Clone, Debug)]
pub enum Message {
    Open {
        settings: NewLayerShellSettings,
        id: Id,
    },
    Press(usize, Point),
    Drag(Point),
    Release,
    Tool(Tool),
    Screen,
    /// Show or hide the colors.
    Colors,
    Color(Color),
    Undo,
    Text(String),
    TextDone,
    /// Copy, and also save with `true`.
    Keep(bool),
    Cancel,
    Input(Id, Event),
    Accessibility(accessibility::Event<Message>),
}

impl accessibility::Message for Message {
    fn accessibility(event: accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}

impl TryInto<ExWlShellCustomActionWithId> for Message {
    type Error = Self;
    fn try_into(self) -> Result<ExWlShellCustomActionWithId, Self> {
        match self {
            Self::Open { settings, id } => Ok(ExWlShellCustomActionWithId(
                None,
                ExWlShellCustomAction::NewLayerShell { settings, id },
            )),
            message => Err(message),
        }
    }
}

type Outcome = Arc<Mutex<Option<Kept>>>;

struct App {
    editor: Editor,
    /// One for each screen, in the same order, until it closes.
    windows: Vec<Option<Id>>,
    closing: bool,
    colors: bool,
    font: Font,
    outcome: Outcome,
    accessibility: Bridge<Message>,
}

impl App {
    fn boot(screens: Vec<Screen>, font: Font, outcome: Outcome) -> (Self, Task<Message>) {
        let mut accessibility = Bridge::new("canopa-screenshot");
        let mut windows = Vec::new();
        let mut tasks = Vec::new();
        for screen in &screens {
            let id = Id::unique();
            let title = fl!("screenshot-title");
            accessibility.open(id.to_string(), &title, Some(id));
            tasks.push(Task::done(Message::Open {
                settings: surface(&screen.name),
                id,
            }));
            windows.push(Some(id));
        }
        let app = Self {
            editor: Editor::new(screens),
            windows,
            closing: false,
            colors: false,
            font,
            outcome,
            accessibility,
        };
        (app, Task::batch(tasks))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Accessibility(event) = message {
            return self.accessibility.update(event);
        }
        let task = self.apply(message);
        Task::batch([task, self.accessibility.refresh()])
    }

    fn apply(&mut self, message: Message) -> Task<Message> {
        if self.closing && !matches!(message, Message::Input(..)) {
            return Task::none();
        }
        match message {
            Message::Press(screen, at) => {
                self.colors = false;
                self.editor.pointer = None;
                self.editor.press(screen, at);
                return self.focus_text();
            }
            Message::Drag(at) => self.editor.drag_to(at),
            Message::Release => self.editor.release(),
            Message::Tool(tool) => self.editor.choose(tool),
            Message::Screen => self.editor.select_screen(),
            Message::Colors => self.colors = !self.colors,
            Message::Color(color) => {
                self.editor.color = color;
                self.colors = false;
                return self.focus_text();
            }
            Message::Undo => self.editor.undo(),
            Message::Text(text) => {
                if let Some(typing) = &mut self.editor.typing {
                    typing.text = text;
                }
            }
            Message::TextDone => self.editor.finish_text(),
            Message::Keep(save) => {
                self.editor.finish_text();
                let area = self.editor.area();
                let screen = self.editor.screens.swap_remove(self.editor.active);
                *self.outcome.lock().expect("no panic while held") = Some(Kept {
                    screen,
                    area,
                    save,
                    font: self.font,
                });
                return self.close();
            }
            Message::Cancel => return self.close(),
            Message::Input(window, event) => return self.input(window, event),
            Message::Open { .. } | Message::Accessibility(_) => {}
        }
        Task::none()
    }

    /// Take the screens away, then end. Ending alone would leave them up
    /// for as long as this process lives.
    fn close(&mut self) -> Task<Message> {
        self.closing = true;
        Task::batch(self.windows.iter().flatten().copied().map(window::close))
    }

    fn focus_text(&self) -> Task<Message> {
        if self.editor.typing.is_some() {
            widget::operation::focus(TEXT_FIELD)
        } else {
            Task::none()
        }
    }

    fn input(&mut self, window: Id, event: Event) -> Task<Message> {
        let screen = self.windows.iter().position(|id| *id == Some(window));
        match event {
            Event::Window(window::Event::Closed) => {
                if let Some(screen) = screen {
                    self.windows[screen] = None;
                }
                if self.windows.iter().all(Option::is_none) {
                    return iced::exit();
                }
                Task::none()
            }
            _ if self.closing => Task::none(),
            Event::Window(window::Event::Focused)
            | Event::Mouse(iced::mouse::Event::CursorEntered) => {
                // Only until something is selected: the bar would jump away.
                if let Some(screen) = screen
                    && self.editor.selection().is_none()
                {
                    self.editor.activate(screen);
                }
                Task::none()
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                let latin = key.to_latin(physical_key);
                self.key(&key, latin, modifiers)
            }
            _ => Task::none(),
        }
    }

    fn key(
        &mut self,
        key: &Key,
        latin: Option<char>,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        if let Key::Named(named) = key {
            let step = if modifiers.shift() { 10.0 } else { 1.0 };
            return match named {
                Named::Escape if self.editor.typing.take().is_some() => Task::none(),
                Named::Escape => self.apply(Message::Cancel),
                Named::Enter => self.apply(Message::Keep(false)),
                Named::Space => {
                    self.editor.toggle_press();
                    self.focus_text()
                }
                Named::ArrowLeft => self.nudge(-step, 0.0),
                Named::ArrowRight => self.nudge(step, 0.0),
                Named::ArrowUp => self.nudge(0.0, -step),
                Named::ArrowDown => self.nudge(0.0, step),
                _ => Task::none(),
            };
        }
        let message = match (
            modifiers.command(),
            latin.map(|key| key.to_ascii_lowercase()),
        ) {
            (true, Some('c')) => Message::Keep(false),
            (true, Some('s')) => Message::Keep(true),
            (true, Some('z')) => Message::Undo,
            (false, Some('r')) => Message::Tool(Tool::Region),
            (false, Some('s')) => Message::Screen,
            (false, Some('c')) => {
                self.editor.next_color();
                return Task::none();
            }
            (false, Some(key)) => match TOOLS.into_iter().find(|tool| shortcut(*tool) == key) {
                Some(tool) => Message::Tool(tool),
                None => return Task::none(),
            },
            _ => return Task::none(),
        };
        self.apply(message)
    }

    fn nudge(&mut self, x: f32, y: f32) -> Task<Message> {
        self.editor.nudge(Vector::new(x, y));
        Task::none()
    }

    fn view(&self, window: Id) -> Element<'_, Message> {
        let screen = self.windows.iter().position(|id| *id == Some(window));
        // The screen that was kept is gone while the windows close.
        let Some(screen) = screen.filter(|_| !self.closing) else {
            return Space::new().into();
        };
        let name = &self.editor.screens[screen].name;
        let mut layers = stack![semantic(
            Node::image(fl!("screenshot-canvas", name = name.as_str())),
            Board {
                editor: &self.editor,
                screen,
                font: self.font,
            }
        )];
        if screen == self.editor.active {
            if let Some(typing) = &self.editor.typing {
                layers = layers.push(self.text_field(typing));
            }
            // It would hide what is under it.
            if !self.editor.dragging() {
                layers = layers.push(
                    container(self.bar())
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .align_x(iced::Alignment::Center)
                        .align_y(iced::Alignment::End)
                        .padding(20),
                );
            }
        }
        semantic(
            Node::window(window.to_string(), fl!("screenshot-title")),
            layers,
        )
    }

    fn text_field<'a>(&self, typing: &'a crate::edit::Typing) -> Element<'a, Message> {
        let color = self.editor.color;
        let field = text_input("", &typing.text)
            .id(TEXT_FIELD)
            .on_input(Message::Text)
            .on_submit(Message::TextDone)
            .size(draw::TEXT_SIZE)
            .line_height(draw::LINE_HEIGHT)
            .font(draw::text_font(self.font))
            .padding(0)
            .style(move |theme: &Theme, _| text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: Border::default(),
                icon: color,
                placeholder: color,
                value: color,
                selection: canopa_ui::colors(theme).accent.scale_alpha(0.4),
            });
        widget::pin(semantic(
            Node::text_input(fl!("screenshot-text-field"), &typing.text),
            field,
        ))
        .position(typing.at)
        .into()
    }

    fn bar(&self) -> Element<'_, Message> {
        let editor = &self.editor;
        let mut items = vec![
            named(
                include_bytes!("../icons/region.svg"),
                fl!("screenshot-region"),
                "R",
                editor.tool == Tool::Region,
                Message::Tool(Tool::Region),
            ),
            named(
                include_bytes!("../icons/screen.svg"),
                fl!("screenshot-screen"),
                "S",
                false,
                Message::Screen,
            ),
            rule(),
        ];
        items.extend(TOOLS.map(|tool| {
            let (icon, name) = describe(tool);
            tool_button(
                glyph(icon, editor.tool == tool, true),
                name,
                &shortcut(tool).to_ascii_uppercase().to_string(),
                editor.tool == tool,
                Some(Message::Tool(tool)),
            )
        }));
        items.extend([
            rule(),
            if self.colors {
                // The open row takes the place of the tooltip.
                press(
                    dot(editor.color),
                    fl!("screenshot-color"),
                    "C",
                    true,
                    Some(Message::Colors),
                    36.0.into(),
                )
            } else {
                tool_button(
                    dot(editor.color),
                    fl!("screenshot-color"),
                    "C",
                    false,
                    Some(Message::Colors),
                )
            },
            tool_button(
                glyph(
                    include_bytes!("../icons/undo.svg"),
                    false,
                    editor.can_undo(),
                ),
                fl!("screenshot-undo"),
                "Ctrl+Z",
                false,
                editor.can_undo().then_some(Message::Undo),
            ),
            rule(),
            tool_button(
                glyph(include_bytes!("../icons/save.svg"), false, true),
                fl!("screenshot-save"),
                "Ctrl+S",
                false,
                Some(Message::Keep(true)),
            ),
            named(
                include_bytes!("../icons/copy.svg"),
                fl!("screenshot-copy"),
                "Ctrl+C",
                true,
                Message::Keep(false),
            ),
        ]);
        let bar = panel(items);
        if !self.colors {
            return bar;
        }
        let colors = COLORS.map(|color| {
            tool_button(
                dot(color),
                color_name(color),
                "",
                color == editor.color,
                Some(Message::Color(color)),
            )
        });
        widget::column![panel(colors), bar]
            .spacing(8)
            .align_x(iced::Alignment::Center)
            .into()
    }

    fn subscription(&self) -> Subscription<Message> {
        let input = iced::event::listen_with(|event, status, window| {
            let wanted = match &event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
                    status == iced::event::Status::Ignored || *key == Key::Named(Named::Escape)
                }
                Event::Window(window::Event::Focused | window::Event::Closed)
                | Event::Mouse(iced::mouse::Event::CursorEntered) => true,
                _ => false,
            };
            wanted.then_some(Message::Input(window, event))
        });
        Subscription::batch([input, self.accessibility.subscription()])
    }
}

/// All of an output, over the bar and with the keyboard.
fn surface(output: &str) -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: LayerSize::FILL,
        layer: Layer::Overlay,
        anchor: Anchor::all(),
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        output_option: if output.is_empty() {
            OutputOption::default()
        } else {
            OutputOption::OutputName(output.into())
        },
        events_transparent: false,
        namespace: Some("canopa-screenshot".into()),
        blur_option: BlurOption::None,
    }
}

/// The key that chooses a tool.
fn shortcut(tool: Tool) -> char {
    match tool {
        Tool::Region => 'r',
        Tool::Arrow => 'a',
        Tool::Box => 'b',
        Tool::Pen => 'p',
        Tool::Marker => 'h',
        Tool::Text => 't',
        Tool::Pixelate => 'x',
    }
}

fn describe(tool: Tool) -> (&'static [u8], String) {
    match tool {
        Tool::Region => (
            include_bytes!("../icons/region.svg"),
            fl!("screenshot-region"),
        ),
        Tool::Arrow => (
            include_bytes!("../icons/arrow.svg"),
            fl!("screenshot-arrow"),
        ),
        Tool::Box => (include_bytes!("../icons/box.svg"), fl!("screenshot-box")),
        Tool::Pen => (include_bytes!("../icons/pen.svg"), fl!("screenshot-pen")),
        Tool::Marker => (
            include_bytes!("../icons/marker.svg"),
            fl!("screenshot-marker"),
        ),
        Tool::Text => (include_bytes!("../icons/text.svg"), fl!("screenshot-text")),
        Tool::Pixelate => (
            include_bytes!("../icons/pixelate.svg"),
            fl!("screenshot-pixelate"),
        ),
    }
}

fn color_name(color: Color) -> String {
    match COLORS.iter().position(|known| *known == color) {
        Some(0) => fl!("screenshot-red"),
        Some(1) => fl!("screenshot-yellow"),
        Some(2) => fl!("screenshot-green"),
        Some(3) => fl!("screenshot-blue"),
        Some(4) => fl!("screenshot-white"),
        _ => fl!("screenshot-black"),
    }
}

/// An icon in the color of the text on its button.
fn glyph(source: &'static [u8], on: bool, enabled: bool) -> Element<'static, Message> {
    svg(svg::Handle::from_memory(source))
        .width(20)
        .height(20)
        .style(move |theme: &Theme, _| svg::Style {
            color: Some(ink(theme, on, enabled)),
        })
        .into()
}

/// What a button's content is drawn in.
fn ink(theme: &Theme, on: bool, enabled: bool) -> Color {
    let colors = canopa_ui::colors(theme);
    match (enabled, on) {
        (false, _) => colors.disabled,
        (true, true) => colors.on_accent,
        (true, false) => colors.text,
    }
}

fn dot(color: Color) -> Element<'static, Message> {
    container(Space::new().width(16).height(16))
        .style(move |theme: &Theme| container::Style {
            background: Some(color.into()),
            border: Border::default()
                .rounded(8)
                .width(1)
                .color(canopa_ui::colors(theme).muted),
            ..container::Style::default()
        })
        .into()
}

fn rule() -> Element<'static, Message> {
    container(Space::new().width(1).height(24))
        .style(|theme: &Theme| container::Style {
            background: Some(canopa_ui::colors(theme).border.into()),
            ..container::Style::default()
        })
        .into()
}

fn panel(items: impl IntoIterator<Item = Element<'static, Message>>) -> Element<'static, Message> {
    let row = canopa_ui::direction::row(items)
        .spacing(4)
        .align_y(iced::Alignment::Center);
    // A press on the bar's own surface is not a press on the screen.
    widget::opaque(container(row).padding(6).style(|theme: &Theme| {
        let colors = canopa_ui::colors(theme);
        container::Style {
            background: Some(colors.surface.into()),
            text_color: Some(colors.text),
            border: Border::default().rounded(16).width(1).color(colors.border),
            ..container::Style::default()
        }
    }))
}

fn tool_button(
    content: Element<'static, Message>,
    name: String,
    keys: &str,
    on: bool,
    message: Option<Message>,
) -> Element<'static, Message> {
    let tip = tip(&name, keys);
    tipped(press(content, name, keys, on, message, 36.0.into()), tip)
}

/// A button with its name beside the icon.
fn named(
    icon: &'static [u8],
    name: String,
    keys: &str,
    on: bool,
    message: Message,
) -> Element<'static, Message> {
    let content =
        canopa_ui::direction::row([glyph(icon, on, true), text(name.clone()).size(14).into()])
            .spacing(7)
            .align_y(iced::Alignment::Center);
    let tip = tip(&name, keys);
    let content = container(content).padding([0, 12]).into();
    tipped(
        press(content, name, keys, on, Some(message), Length::Shrink),
        tip,
    )
}

/// A button's name and its key.
fn tip(name: &str, keys: &str) -> String {
    if keys.is_empty() {
        name.into()
    } else {
        fl!("screenshot-tip", name = name, keys = keys)
    }
}

fn tipped(button: Element<'static, Message>, tip: String) -> Element<'static, Message> {
    let tip = container(text(tip).size(13))
        .padding([5, 9])
        .style(canopa_ui::surface);
    tooltip(button, tip, tooltip::Position::Top).gap(10).into()
}

fn press(
    content: Element<'static, Message>,
    name: String,
    keys: &str,
    on: bool,
    message: Option<Message>,
    width: Length,
) -> Element<'static, Message> {
    let mut node = Node::button(name)
        .selected(on)
        .disabled(message.is_none())
        .on_click(message.clone());
    if !keys.is_empty() {
        node = node.shortcut(keys);
    }
    let content = container(content)
        .width(width)
        .height(36)
        .align_x(iced::Alignment::Center)
        .align_y(iced::Alignment::Center);
    let button =
        button(content)
            .padding(0)
            .on_press_maybe(message)
            .style(move |theme: &Theme, status| {
                let colors = canopa_ui::colors(theme);
                let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: match (on, engaged) {
                        (true, _) => Some(colors.accent.into()),
                        (false, true) => Some(colors.raised.into()),
                        (false, false) => None,
                    },
                    text_color: if status == button::Status::Disabled {
                        colors.disabled
                    } else if on {
                        colors.on_accent
                    } else {
                        colors.text
                    },
                    border: Border::default().rounded(10),
                    ..button::Style::default()
                }
            });
    semantic(node, button)
}

/// Show the screens until the person keeps something or cancels.
pub fn run(screens: Vec<Screen>, appearance: Appearance) -> anyhow::Result<Option<Kept>> {
    let font = canopa_ui::font(&appearance);
    let theme = canopa_ui::theme(appearance);
    let outcome = Outcome::default();
    let (screens, result) = (Mutex::new(screens), outcome.clone());
    iced_exwlshell::build_pattern::daemon(
        move || {
            let screens = std::mem::take(&mut *screens.lock().expect("booted once"));
            App::boot(screens, font, outcome.clone())
        },
        "canopa-screenshot",
        App::update,
        App::view,
    )
    .default_font(font)
    // For the drawn lines.
    .antialiasing(true)
    .layer_settings(LayerShellSettings {
        start_mode: StartMode::Background,
        ..LayerShellSettings::default()
    })
    .theme(move |_: &App, _| theme.clone())
    .style(|_: &App, theme: &Theme| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: canopa_ui::colors(theme).text,
    })
    .subscription(App::subscription)
    .run()?;
    let kept = result.lock().expect("no panic while held").take();
    Ok(kept)
}
