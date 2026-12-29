//! A slider whose gesture belongs to one control identity: a provider panel's
//! generation, or one track's position. Preview stays local; release sends the
//! final value once, even when events share a frame.
use crate::app::Message;
use canopa_panel_protocol::PanelSlider;
use canopa_services::mpris::{Position, monotonic_ms};
use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, renderer,
    widget::{Operation, Tree, tree},
};
use iced::widget::{column, container, row};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, mouse};
use std::time::{Duration, Instant};

/// How far the arrow keys move a track, in seconds.
pub const SEEK_STEP: u16 = 5;
/// How long a chosen position is shown while the player has not confirmed it.
const SEEK_SETTLES: Duration = Duration::from_secs(2);

/// The slider's place in a track: its value, in whole seconds, moves by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Playback {
    pub position: Position,
    pub length_ms: u64,
}

impl Playback {
    /// The second the track is in now.
    pub fn seconds(self) -> u16 {
        let ms = self.position.at(monotonic_ms(), self.length_ms);
        u16::try_from(ms / 1000).unwrap_or(u16::MAX)
    }
}

pub struct NumericSlider<'a> {
    pub spec: PanelSlider,
    /// Takes the arrow keys, Home and End.
    pub focused: bool,
    /// The message for a released value.
    pub commit: Box<dyn Fn(u16) -> Option<Message> + 'a>,
    /// Sent when a pointer takes the slider.
    pub grabbed: Option<Message>,
    /// Draw a track's progress with its times instead of a labelled level.
    pub playback: Option<Playback>,
}

impl<'a> NumericSlider<'a> {
    /// Another `id` starts over: its gesture and shown value are dropped.
    pub fn identified(self, id: String) -> Element<'a, Message> {
        super::identity::identify(id, Element::new(self))
    }
}

struct State {
    value: u16,
    pointer: bool,
    keyboard: bool,
    submitted: Option<u16>,
    /// Where a released seek leads until the player confirms it.
    sought: Option<(Playback, Instant)>,
}
#[derive(Clone)]
enum Input {
    Preview(u16),
    Release,
}

impl NumericSlider<'_> {
    /// The value to show while no gesture holds it.
    fn resting(&self, sought: Option<(Playback, Instant)>) -> u16 {
        let sought = sought
            .filter(|(_, since)| since.elapsed() < SEEK_SETTLES)
            .map(|(playback, _)| playback);
        match sought.or(self.playback) {
            Some(playback) => playback.seconds().min(self.spec.max),
            None => self.spec.value,
        }
    }
    fn content(&self, value: u16) -> Element<'static, Input> {
        let focused = self.focused;
        let content = match self.playback {
            Some(_) => {
                let time = |seconds: u16| {
                    crate::theme::text(canopa_i18n::format::playback_time(seconds.into()))
                        .size(crate::theme::label_size())
                        .style(canopa_ui::muted)
                };
                column![
                    iced::widget::slider(self.spec.min..=self.spec.max, value, Input::Preview)
                        .step(self.spec.step)
                        .height(22)
                        .style(crate::theme::level_style(false))
                        .on_release(Input::Release),
                    // Time runs left to right with the rail, in every language.
                    row![
                        time(value),
                        iced::widget::Space::new().width(Length::Fill),
                        time(self.spec.max)
                    ],
                ]
            }
            None => column![
                row![
                    crate::theme::text(self.spec.label.clone())
                        .size(crate::theme::label_size())
                        .width(Length::Fill),
                    crate::theme::text(format!("{value}{}", self.spec.unit))
                        .size(crate::theme::body_size())
                ],
                iced::widget::slider(self.spec.min..=self.spec.max, value, Input::Preview)
                    .step(self.spec.step)
                    .height(24)
                    .style(|theme, status| {
                        let mut style = iced::widget::slider::default(theme, status);
                        style.rail.backgrounds.1 = canopa_ui::colors(theme).border.into();
                        style.rail.width = 5.0;
                        style
                    })
                    .on_release(Input::Release),
            ]
            .spacing(4),
        };
        container(content)
            .padding(4)
            .width(Length::Fill)
            .style(move |theme: &Theme| container::Style {
                border: iced::Border {
                    color: if focused {
                        canopa_ui::colors(theme).accent
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    width: 1.0,
                    radius: 4.into(),
                },
                ..Default::default()
            })
            .into()
    }
    fn commit(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        if state.value != state.submitted.unwrap_or(self.resting(state.sought))
            && let Some(message) = (self.commit)(state.value)
        {
            shell.publish(message);
            match self.playback {
                Some(playback) => {
                    let position = Position {
                        ms: u64::from(state.value) * 1000,
                        at_ms: monotonic_ms(),
                        ..playback.position
                    };
                    state.sought = Some((
                        Playback {
                            position,
                            ..playback
                        },
                        Instant::now(),
                    ));
                }
                None => state.submitted = Some(state.value),
            }
        }
    }
    /// Follow the track: show the second it is in and wake for the next one.
    fn advance(&self, state: &mut State, now: Instant, shell: &mut Shell<'_, Message>) {
        let Some(playback) = self.playback else {
            return;
        };
        if state.pointer || state.keyboard {
            return;
        }
        let value = self.resting(state.sought);
        if value != state.value {
            state.value = value;
            shell.invalidate_layout();
        }
        let rate = playback.position.rate.unsigned_abs();
        if rate > 0 && value < self.spec.max {
            let ms = playback.position.at(monotonic_ms(), playback.length_ms) % 1000;
            let wait = (1000 - ms) * 1000 / u64::from(rate);
            shell.request_redraw_at(now + Duration::from_millis(wait.clamp(50, 1000)));
        }
    }
}

impl Widget<Message, Theme, Renderer> for NumericSlider<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            value: self.resting(None),
            pointer: false,
            keyboard: false,
            submitted: None,
            sought: None,
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.content(self.resting(None)).as_widget())]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.keyboard && !self.focused {
            state.keyboard = false;
        }
        if !state.pointer && !state.keyboard && state.submitted.is_none() {
            state.value = self.resting(state.sought);
        }
        let value = state.value;
        tree.diff_children(&[self.content(value)]);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let value = tree.state.downcast_ref::<State>().value;
        self.content(value)
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let value = tree.state.downcast_ref::<State>().value;
        self.content(value).as_widget_mut().operate(
            &mut tree.children[0],
            layout,
            renderer,
            operation,
        );
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        use iced::keyboard::{Event as KeyEvent, Key, key::Named};
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            self.advance(state, *now, shell);
        }
        if let Event::Keyboard(KeyEvent::KeyPressed {
            key: Key::Named(key),
            modifiers,
            repeat,
            ..
        }) = event
        {
            if self.focused && modifiers.is_empty() && !state.pointer && (!repeat || state.keyboard)
            {
                let step = if self.playback.is_some() {
                    SEEK_STEP
                } else {
                    self.spec.step
                };
                let next = match key {
                    Named::ArrowLeft | Named::ArrowDown => {
                        Some(state.value.saturating_sub(step).max(self.spec.min))
                    }
                    Named::ArrowRight | Named::ArrowUp => {
                        Some(state.value.saturating_add(step).min(self.spec.max))
                    }
                    Named::Home => Some(self.spec.min),
                    Named::End => Some(self.spec.max),
                    _ => None,
                };
                if let Some(value) = next {
                    state.value = value;
                    state.keyboard = true;
                    shell.capture_event();
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
            // The stock slider uses pointer hover for keyboard input. This host
            // instead routes keys exclusively to the explicitly focused control.
            return;
        }
        if let Event::Keyboard(KeyEvent::KeyReleased {
            key: Key::Named(key),
            ..
        }) = event
            && matches!(
                key,
                Named::ArrowLeft
                    | Named::ArrowRight
                    | Named::ArrowUp
                    | Named::ArrowDown
                    | Named::Home
                    | Named::End
            )
            && state.keyboard
        {
            if self.focused {
                self.commit(state, shell);
            }
            state.keyboard = false;
            shell.capture_event();
            return;
        }
        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        self.content(state.value).as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            &mut local,
            viewport,
        );
        if local.is_event_captured() {
            shell.capture_event();
            if matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    | Event::Touch(iced::touch::Event::FingerPressed { .. })
            ) {
                state.pointer = true;
                if let Some(message) = self.grabbed.clone() {
                    shell.publish(message);
                }
            }
        }
        shell.request_redraw_at(local.redraw_request());
        for message in messages {
            match message {
                Input::Preview(value) => {
                    state.value = value;
                    if matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
                        self.commit(state, shell);
                    }
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
                Input::Release if state.pointer => {
                    if !matches!(event, Event::Touch(iced::touch::Event::FingerLost { .. })) {
                        self.commit(state, shell);
                    }
                    state.pointer = false;
                    shell.capture_event();
                    shell.request_redraw();
                }
                Input::Release => {}
            }
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let value = tree.state.downcast_ref::<State>().value;
        self.content(value).as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let value = tree.state.downcast_ref::<State>().value;
        self.content(value).as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
}

#[cfg(test)]
mod tests;
