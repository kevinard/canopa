//! Selection of an immutable capture; the helper never publishes an image file.
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
pub use crate::screenshot_image::{DialogInput, Selection};
use crate::{
    screenshot::Kind,
    screenshot_image::{Canvas, Rect},
};
use iced::{
    Element, Event, Length, Size, Subscription, Task, Theme, keyboard,
    widget::{Space, column, container, row, text},
    window,
};
use std::{
    fs::File,
    sync::{Arc, Mutex},
};
mod scene;

pub fn run(
    input: DialogInput,
    appearance: canopa_theme::Appearance,
) -> anyhow::Result<Option<Selection>> {
    anyhow::ensure!(
        input.app_id.len() <= 4096 && input.parent_window.len() <= 4096,
        "Invalid screenshot dialog"
    );
    let file = Arc::new(input.source.open()?);
    let images: Vec<_> = input
        .source
        .previews(&file)?
        .into_iter()
        .map(|image| {
            iced::widget::image::Handle::from_rgba(image.width(), image.height(), image.into_raw())
        })
        .collect();
    let canvas = Canvas::new(&input.source.frames)?;
    let theme = canopa_ui::theme(appearance.clone());
    let requester = dialog_ui::requester(&input.app_id);
    let font = canopa_ui::font(&appearance);
    let result = Arc::new(Mutex::new(None));
    let output = result.clone();
    iced::daemon(
        move || {
            let settings = window::Settings {
                size: Size::new(900.0, 680.0),
                min_size: Some(Size::new(520.0, 420.0)),
                exit_on_close_request: false,
                platform_specific: window::settings::PlatformSpecific {
                    application_id: "org.canopa.Portal".into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let parent = input
                .parent_window
                .strip_prefix("wayland:")
                .unwrap_or_default()
                .to_owned();
            let (window, open) = window::open_dialog(parent, input.modal, settings);
            let mut dialog = Dialog {
                input: input.clone(),
                requester: requester.clone(),
                file: file.clone(),
                images: images.clone(),
                canvas: canvas.clone(),
                theme: theme.clone(),
                output: output.clone(),
                mode: input.kind,
                selected: None,
                cursor: None,
                drag: None,
                completed: false,
                window,
                accessibility: Some(a11y::Accessibility::new("canopa-screenshot", WINDOW_KEY)),
            };
            dialog.reset(input.kind);
            (dialog, open.map(|_| Message::Opened))
        },
        Dialog::update,
        Dialog::view,
    )
    .title(|app: &Dialog, _| app.window_title())
    .theme(|app: &Dialog, _| app.theme.clone())
    .subscription(Dialog::subscription)
    .default_font(font)
    .run()
    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let selected = result.lock().expect("screenshot result").clone();
    Ok(selected)
}

/// The AT-SPI window of the review.
const WINDOW_KEY: &str = "screenshot";

struct Dialog {
    input: DialogInput,
    requester: String,
    file: Arc<File>,
    images: Vec<iced::widget::image::Handle>,
    canvas: Canvas,
    theme: Theme,
    output: Arc<Mutex<Option<Selection>>>,
    mode: Kind,
    selected: Option<Selection>,
    cursor: Option<(u32, u32)>,
    drag: Option<(u32, u32)>,
    completed: bool,
    window: window::Id,
    accessibility: Option<a11y::Accessibility<Message>>,
}
#[derive(Clone, Debug)]
enum Message {
    Opened,
    Mode(Kind),
    Hover(Option<(u32, u32)>),
    Press((u32, u32)),
    Release(Option<(u32, u32)>),
    NextDisplay,
    ChooseWindow,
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

impl Dialog {
    fn window_title(&self) -> String {
        let title = if self.mode == Kind::Color {
            fl!("portal-screenshot-color-window")
        } else {
            fl!("portal-screenshot-window")
        };
        fl!("portal-window-title", title = title)
    }
    fn reset(&mut self, kind: Kind) {
        self.mode = kind;
        self.drag = None;
        let first = &self.input.source.frames[0];
        let b = self.canvas.bounds(first);
        self.cursor = Some((
            (b.x + b.width / 2.0).floor() as u32,
            (b.y + b.height / 2.0).floor() as u32,
        ));
        self.selected = match kind {
            Kind::Screen | Kind::Window | Kind::ActiveWindow => Some(Selection::Image(None)),
            Kind::Area => None,
            Kind::Color => Some(Selection::Pixel {
                frame: 0,
                x: first.width / 2,
                y: first.height / 2,
            }),
        };
    }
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
    fn valid(&self) -> bool {
        match self.selected {
            Some(Selection::Pixel { frame, x, y }) => {
                self.input.source.pixel(&self.file, frame, x, y).is_ok()
            }
            Some(Selection::Image(rect)) => {
                let rect = rect.unwrap_or(self.canvas.full());
                rect.validate(&self.canvas).is_ok()
                    && self.canvas.has_pixels(&self.input.source.frames, rect)
            }
            None | Some(Selection::ChooseWindow) => false,
        }
    }
    fn area(&mut self, point: (u32, u32)) {
        if let Some(start) = self.drag {
            let x = start.0.min(point.0);
            let y = start.1.min(point.1);
            self.selected = Some(Selection::Image(Some(Rect {
                x,
                y,
                width: start.0.max(point.0) - x + 1,
                height: start.1.max(point.1) - y + 1,
            })));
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
                let (title, window) = (self.window_title(), self.window);
                if let Some(state) = &mut self.accessibility {
                    state.opened(&title, window);
                }
            }
            Message::Apply if self.valid() => {
                *self.output.lock().expect("screenshot decision") = self.selected.clone();
                return self.exit();
            }
            Message::Cancel | Message::Event(Event::Window(window::Event::CloseRequested)) => {
                return self.exit();
            }
            Message::ChooseWindow if self.input.allow_area && self.input.allow_window => {
                *self.output.lock().expect("screenshot decision") = Some(Selection::ChooseWindow);
                return self.exit();
            }
            Message::Mode(kind)
                if self.input.allow_area && matches!(kind, Kind::Screen | Kind::Area) =>
            {
                self.reset(kind)
            }
            Message::Hover(Some(point)) => {
                self.cursor = Some(point);
                self.area(point);
            }
            Message::Press(point) => {
                self.cursor = Some(point);
                if self.mode == Kind::Area {
                    self.drag = Some(point);
                    self.area(point);
                }
                if self.mode == Kind::Color
                    && let Some((frame, x, y)) = self.canvas.pixel_at(
                        &self.input.source.frames,
                        point.0 as f64 + 0.5,
                        point.1 as f64 + 0.5,
                    )
                {
                    self.selected = Some(Selection::Pixel { frame, x, y });
                }
            }
            Message::Release(point) => {
                if let Some(point) = point.or(self.cursor) {
                    self.area(point);
                }
                self.drag = None;
            }
            Message::NextDisplay => {
                if let Some(Selection::Pixel { frame, .. }) = self.selected {
                    let next = (frame + 1) % self.input.source.frames.len();
                    let f = &self.input.source.frames[next];
                    self.selected = Some(Selection::Pixel {
                        frame: next,
                        x: f.width / 2,
                        y: f.height / 2,
                    });
                }
            }
            Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key, modifiers, ..
            })) => {
                use keyboard::key::Named;
                if modifiers.alt()
                    && let keyboard::Key::Character(value) = &key
                {
                    match value.to_ascii_lowercase().as_str() {
                        "s" => return self.apply(Message::Mode(Kind::Screen)),
                        "a" => return self.apply(Message::Mode(Kind::Area)),
                        "w" => return self.apply(Message::ChooseWindow),
                        "n" => return self.apply(Message::NextDisplay),
                        _ => {}
                    }
                }
                if dialog_ui::confirms(&key, modifiers) {
                    return self.apply(Message::Apply);
                }
                if key == keyboard::Key::Named(Named::Escape) {
                    return self.apply(Message::Cancel);
                }
                if key == keyboard::Key::Named(Named::Tab) {
                    return if modifiers.shift() {
                        iced::widget::operation::focus_previous()
                    } else {
                        iced::widget::operation::focus_next()
                    };
                }
                if key == keyboard::Key::Named(Named::Space) && self.mode == Kind::Area {
                    if self.drag.is_some() {
                        self.drag = None;
                    } else if let Some(point) = self.cursor {
                        self.drag = Some(point);
                        self.area(point);
                    }
                }
                let step = if modifiers.shift() { 10 } else { 1 };
                let delta = match key {
                    keyboard::Key::Named(Named::ArrowLeft) => (-step, 0),
                    keyboard::Key::Named(Named::ArrowRight) => (step, 0),
                    keyboard::Key::Named(Named::ArrowUp) => (0, -step),
                    keyboard::Key::Named(Named::ArrowDown) => (0, step),
                    _ => (0, 0),
                };
                if delta != (0, 0) {
                    if let Some(Selection::Pixel { frame, x, y }) = self.selected {
                        let f = &self.input.source.frames[frame];
                        self.selected = Some(Selection::Pixel {
                            frame,
                            x: x.saturating_add_signed(delta.0).min(f.width - 1),
                            y: y.saturating_add_signed(delta.1).min(f.height - 1),
                        });
                    } else if let Some(point) = self.cursor {
                        let next = (
                            point
                                .0
                                .saturating_add_signed(delta.0)
                                .min(self.canvas.width - 1),
                            point
                                .1
                                .saturating_add_signed(delta.1)
                                .min(self.canvas.height - 1),
                        );
                        self.cursor = Some(next);
                        self.area(next);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }
    fn view(&self, _: window::Id) -> Element<'_, Message> {
        let title = if self.mode == Kind::Color {
            fl!("portal-screenshot-color-title")
        } else {
            fl!("portal-screenshot-title")
        };
        let instruction = match self.mode {
            Kind::Screen => fl!(
                "portal-screenshot-screen-scope",
                count = self.input.source.frames.len()
            ),
            Kind::Window | Kind::ActiveWindow => fl!("portal-screenshot-window-hint"),
            Kind::Area => fl!("portal-screenshot-area-hint"),
            Kind::Color => fl!("portal-screenshot-color-hint"),
        };
        let mut top = column![
            semantic(
                Node::heading(title.clone(), 1),
                dialog_ui::heading(title.clone())
            ),
            text(fl!(
                "portal-requested-by",
                requester = self.requester.as_str()
            ))
            .style(canopa_ui::muted)
        ]
        .spacing(8);
        if self.input.allow_area {
            let mut modes = row![
                self.mode_button(Kind::Screen, fl!("portal-screenshot-mode-screen"), "Alt+S"),
                self.mode_button(Kind::Area, fl!("portal-screenshot-mode-area"), "Alt+A"),
            ]
            .spacing(8);
            if self.input.allow_window {
                modes = modes.push(semantic(
                    Node::button(fl!("portal-screenshot-mode-window-tab"))
                        .key("screenshot-choose-window")
                        .shortcut("Alt+W")
                        .on_click(Some(Message::ChooseWindow)),
                    dialog_ui::action(
                        text(fl!("portal-screenshot-mode-window-tab")),
                        Some(Message::ChooseWindow),
                        canopa_ui::Action::Normal,
                        false,
                    ),
                ));
            }
            top = top.push(modes);
        }
        if matches!(self.mode, Kind::Window | Kind::ActiveWindow) {
            top = top.push(text(&self.input.source.frames[0].name).size(14));
        }
        top = top.push(text(instruction.clone()).size(13).style(canopa_ui::muted));
        let mut announced = String::new();
        let status: Element<'_, Message> = match self.selected {
            Some(Selection::Pixel { frame, x, y }) => {
                let rgba = self
                    .input
                    .source
                    .pixel(&self.file, frame, x, y)
                    .unwrap_or([0; 4]);
                let color = iced::Color::from_rgb8(rgba[0], rgba[1], rgba[2]);
                let swatch = container(Space::new().width(28).height(28)).style(move |theme| {
                    container::Style::default().background(color).border(
                        iced::Border::default()
                            .rounded(6)
                            .width(1)
                            .color(canopa_ui::colors(theme).border),
                    )
                });
                let color = format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2]);
                let location = fl!(
                    "portal-screenshot-pixel-location",
                    x = x.to_string(),
                    y = y.to_string(),
                    display = self.input.source.frames[frame].name.as_str()
                );
                announced = format!("{color} {location}");
                let mut line: Vec<Element<'_, Message>> = vec![
                    swatch.into(),
                    column![text(color).size(20), dialog_ui::detail(location).size(13),]
                        .spacing(2)
                        .into(),
                ];
                if self.input.source.frames.len() > 1 {
                    line.push(semantic(
                        Node::button(fl!("portal-screenshot-next-display"))
                            .key("screenshot-next-display")
                            .shortcut("Alt+N")
                            .on_click(Some(Message::NextDisplay)),
                        canopa_ui::action(
                            text(fl!("portal-screenshot-next-display")),
                            Some(Message::NextDisplay),
                            canopa_ui::Action::Normal,
                            false,
                        ),
                    ));
                }
                canopa_ui::direction::row(line)
                    .spacing(10)
                    .align_y(iced::Center)
                    .into()
            }
            Some(Selection::Image(rect)) => {
                let rect = rect.unwrap_or(self.canvas.full());
                announced = if self.valid() {
                    fl!(
                        "portal-pixel-size",
                        width = rect.width.to_string(),
                        height = rect.height.to_string()
                    )
                } else {
                    fl!("portal-screenshot-too-large")
                };
                text(announced.clone()).style(canopa_ui::muted).into()
            }
            None if self.mode == Kind::Color => {
                dialog_ui::detail(fl!("portal-screenshot-select-pixel")).into()
            }
            None | Some(Selection::ChooseWindow) => text(fl!("portal-screenshot-select-area"))
                .style(canopa_ui::muted)
                .into(),
        };
        let scene = scene::Scene {
            frames: &self.input.source.frames,
            source: &self.input.source,
            file: &self.file,
            images: &self.images,
            canvas: &self.canvas,
            selected: self.selected.as_ref(),
            cursor: self.cursor,
            dragging: self.drag.is_some(),
            mode: self.mode,
            accent: self.theme.extended_palette().primary.base.color,
        };
        let preview = semantic(
            Node::image(fl!("portal-screenshot-preview")).key("screenshot-preview"),
            Element::new(scene),
        );
        let accept = self.valid().then_some(Message::Apply);
        let actions = dialog_ui::confirm_footer(
            accept.is_some(),
            [
                a11y::button(
                    "screenshot-cancel",
                    fl!("portal-cancel"),
                    Some(Message::Cancel),
                    dialog_ui::action(
                        text(fl!("portal-cancel")),
                        Some(Message::Cancel),
                        canopa_ui::Action::Normal,
                        false,
                    ),
                ),
                dialog_ui::confirm(
                    "screenshot-accept",
                    if self.mode == Kind::Color {
                        fl!("portal-screenshot-use-color")
                    } else {
                        fl!("portal-share")
                    },
                    accept,
                ),
            ],
        );
        a11y::dialog_window(
            WINDOW_KEY,
            self.window_title(),
            Node::dialog(title)
                .key("screenshot-dialog")
                .modal(true)
                .description(format!(
                    "{} {instruction}",
                    fl!("portal-requested-by", requester = self.requester.as_str())
                )),
            dialog_ui::frame(
                container(column![
                    column![top, preview, status].spacing(12),
                    a11y::announcer("screenshot-selection", announced, false),
                ])
                .padding([18, 24])
                .width(Length::Fill)
                .height(Length::Fill),
                actions,
            ),
        )
    }

    /// A capture mode, as one of a group where the current one is highlighted.
    fn mode_button(&self, kind: Kind, label: String, shortcut: &str) -> Element<'_, Message> {
        let selected = self.mode == kind;
        semantic(
            Node::radio(label.clone(), selected)
                .key(format!("screenshot-mode-{kind:?}"))
                .shortcut(shortcut)
                .on_click(Some(Message::Mode(kind))),
            dialog_ui::action(
                text(label),
                Some(Message::Mode(kind)),
                if selected {
                    canopa_ui::Action::Primary
                } else {
                    canopa_ui::Action::Normal
                },
                false,
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, os::fd::AsRawFd};
    fn dialog(kind: Kind) -> Dialog {
        let pixels = vec![
            10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
        ];
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&pixels).unwrap();
        let frames = vec![crate::screenshot_image::Frame {
            name: "display".into(),
            logical: crate::capture::LogicalRect {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
            },
            width: 2,
            height: 2,
            offset: 0,
        }];
        let canvas = Canvas::new(&frames).unwrap();
        let input = DialogInput {
            app_id: "test".into(),
            parent_window: String::new(),
            modal: true,
            kind,
            allow_area: kind == Kind::Screen,
            allow_window: false,
            source: crate::screenshot_image::Source {
                descriptor: file.as_raw_fd(),
                bytes: 16,
                frames,
            },
        };
        let mut result = Dialog {
            requester: "Fixture".into(),
            input,
            file: Arc::new(file),
            images: vec![iced::widget::image::Handle::from_rgba(2, 2, pixels)],
            canvas,
            theme: canopa_ui::theme(canopa_theme::Appearance::default()),
            output: Arc::new(Mutex::new(None)),
            mode: kind,
            selected: None,
            cursor: None,
            drag: None,
            completed: false,
            window: window::Id::unique(),
            accessibility: None,
        };
        result.reset(kind);
        result
    }
    #[test]
    fn choosing_a_window_is_a_target_change_and_never_screen_acceptance() {
        let mut screen = dialog(Kind::Screen);
        let _ = screen.update(Message::ChooseWindow);
        assert!(!screen.completed);
        screen.input.allow_window = true;
        let _ = screen.update(Message::ChooseWindow);
        assert!(screen.completed);
        assert_eq!(
            *screen.output.lock().unwrap(),
            Some(Selection::ChooseWindow)
        );
        for kind in [Kind::Window, Kind::ActiveWindow] {
            let mut window = dialog(kind);
            window.input.allow_window = true;
            let _ = window.update(Message::ChooseWindow);
            let _ = window.update(Message::Mode(Kind::Area));
            assert!(!window.completed);
            assert_eq!(window.mode, kind);
            let _ = window.update(Message::Apply);
            assert_eq!(*window.output.lock().unwrap(), Some(Selection::Image(None)));
        }
    }
    #[test]
    fn color_requires_confirmation_and_completed_decisions_cannot_change() {
        let mut app = dialog(Kind::Color);
        let _ = app.update(Message::Opened);
        assert!(app.output.lock().unwrap().is_none());
        let _ = app.update(Message::Press((0, 0)));
        assert!(app.output.lock().unwrap().is_none());
        let _ = app.update(Message::Apply);
        assert_eq!(
            *app.output.lock().unwrap(),
            Some(Selection::Pixel {
                frame: 0,
                x: 0,
                y: 0
            })
        );
        let _ = app.update(Message::Press((1, 1)));
        let _ = app.update(Message::Cancel);
        assert_eq!(
            *app.output.lock().unwrap(),
            Some(Selection::Pixel {
                frame: 0,
                x: 0,
                y: 0
            })
        );
    }
    #[test]
    fn area_needs_a_nonempty_selection_and_cancel_never_confirms_one() {
        let mut app = dialog(Kind::Area);
        let _ = app.update(Message::Apply);
        assert!(!app.completed);
        let _ = app.update(Message::Press((0, 0)));
        let _ = app.update(Message::Hover(Some((1, 1))));
        let _ = app.update(Message::Release(Some((1, 1))));
        assert_eq!(
            app.selected,
            Some(Selection::Image(Some(Rect {
                x: 0,
                y: 0,
                width: 2,
                height: 2
            })))
        );
        let _ = app.update(Message::Cancel);
        let _ = app.update(Message::Apply);
        assert!(app.output.lock().unwrap().is_none());
    }
    #[test]
    fn explicit_screen_target_cannot_be_changed_to_area_by_a_helper_message() {
        let mut app = dialog(Kind::Screen);
        app.input.allow_area = false;
        let _ = app.update(Message::Mode(Kind::Area));
        assert_eq!(app.mode, Kind::Screen);
        let _ = app.update(Message::Apply);
        assert_eq!(*app.output.lock().unwrap(), Some(Selection::Image(None)));
    }
    fn key(named: keyboard::key::Named, modifiers: keyboard::Modifiers) -> Message {
        Message::Event(Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(named),
            modified_key: keyboard::Key::Named(named),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Enter),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }))
    }
    #[test]
    fn ctrl_enter_confirms_each_kind_of_review_from_the_keyboard() {
        use keyboard::{Modifiers, key::Named};
        let confirm = || key(Named::Enter, Modifiers::CTRL);
        for kind in [Kind::Screen, Kind::Window, Kind::ActiveWindow, Kind::Color] {
            let mut app = dialog(kind);
            let _ = app.update(key(Named::Enter, Modifiers::empty()));
            assert!(!app.completed);
            let selected = app.selected.clone();
            let _ = app.update(confirm());
            assert!(app.completed);
            assert_eq!(*app.output.lock().unwrap(), selected);
        }
        // Nothing to confirm until an area is selected.
        let mut area = dialog(Kind::Area);
        let _ = area.update(confirm());
        assert!(!area.completed);
        let _ = area.update(key(Named::Space, Modifiers::empty()));
        let _ = area.update(key(Named::Space, Modifiers::empty()));
        let _ = area.update(confirm());
        assert!(matches!(
            *area.output.lock().unwrap(),
            Some(Selection::Image(Some(_)))
        ));
    }
    #[test]
    fn ignored_enter_never_confirms_and_keyboard_moves_exact_source_pixels() {
        use keyboard::key::Named;
        let mut app = dialog(Kind::Color);
        let _ = app.update(key(Named::Enter, keyboard::Modifiers::empty()));
        assert!(app.output.lock().unwrap().is_none());
        let _ = app.update(key(Named::ArrowLeft, keyboard::Modifiers::empty()));
        assert_eq!(
            app.selected,
            Some(Selection::Pixel {
                frame: 0,
                x: 0,
                y: 1
            })
        );
        let mut area = dialog(Kind::Area);
        let _ = area.update(key(Named::Space, keyboard::Modifiers::empty()));
        let _ = area.update(key(Named::ArrowLeft, keyboard::Modifiers::empty()));
        let _ = area.update(key(Named::ArrowUp, keyboard::Modifiers::empty()));
        let _ = area.update(key(Named::Space, keyboard::Modifiers::empty()));
        assert_eq!(
            area.selected,
            Some(Selection::Image(Some(Rect {
                x: 0,
                y: 0,
                width: 2,
                height: 2
            })))
        );
        assert!(area.output.lock().unwrap().is_none());
    }

    #[cfg(feature = "accessibility-testing")]
    #[tokio::test]
    async fn native_review_names_its_modes_and_shares_only_on_request() {
        if !canopa_ui::accessibility::testing::isolated(
            "screenshot_ui::tests::native_review_names_its_modes_and_shares_only_on_request",
        ) {
            return;
        }
        use canopa_ui::accessibility::testing::atspi;
        let mut app = dialog(Kind::Screen);
        app.input.allow_window = true;
        let title = app.window_title();
        let mut native =
            a11y::native::Native::open(WINDOW_KEY, &title, Size::new(760., 560.)).await;
        native.publish(app.view(app.window)).await;
        let (screen, area) = (
            fl!("portal-screenshot-mode-screen"),
            fl!("portal-screenshot-mode-area"),
        );
        assert!(
            native
                .find(&screen, "radio button")
                .await
                .has_state(atspi::STATE_CHECKED)
                .await
        );
        let message = native.click(&area, "radio button").await;
        assert!(matches!(message, Message::Mode(Kind::Area)));
        let _ = app.update(message);
        native.publish(app.view(app.window)).await;
        native
            .find(&area, "radio button")
            .await
            .wait_for_state(atspi::STATE_CHECKED)
            .await;
        // Nothing is selected yet, so sharing is announced as unavailable.
        assert!(
            !native
                .find(&fl!("portal-share"), "push button")
                .await
                .has_state(atspi::STATE_ENABLED)
                .await
        );
        let _ = app.update(Message::Mode(Kind::Screen));
        native.publish(app.view(app.window)).await;
        native
            .find(&fl!("portal-share"), "push button")
            .await
            .wait_for_state(atspi::STATE_ENABLED)
            .await;
        let share = native.click(&fl!("portal-share"), "push button").await;
        assert!(matches!(share, Message::Apply));
        let cancel = native.click(&fl!("portal-cancel"), "push button").await;
        assert!(matches!(cancel, Message::Cancel));
        native.close().await;
    }
}
