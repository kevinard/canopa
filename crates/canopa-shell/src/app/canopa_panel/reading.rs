//! Keyboard reading of Center content without changing or invoking the selected action.
use super::*;
use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, renderer,
    widget::{Operation, Tree, tree},
};
use iced::{Event, Rectangle, Renderer, Size, Theme, mouse};

/// What to keep in view: a widget, under an identity that says when it
/// changed (and so when to scroll again), and the rows whose tops the list
/// may stop at, so no row is left half cut at the top.
pub(super) struct Reveal {
    pub identity: String,
    pub target: iced::widget::Id,
    pub rows: Vec<iced::widget::Id>,
}

pub(super) fn wrap<'a>(
    content: Element<'a, Message>,
    id: iced::widget::Id,
    reveal: Option<Reveal>,
) -> Element<'a, Message> {
    Element::new(ReadingPanel {
        content,
        id,
        reveal,
    })
}

struct ReadingPanel<'a> {
    content: Element<'a, Message>,
    id: iced::widget::Id,
    reveal: Option<Reveal>,
}

#[derive(Default)]
struct FocusedSlider(Option<String>);

impl Widget<Message, Theme, Renderer> for ReadingPanel<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<FocusedSlider>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(FocusedSlider::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.content.as_widget())]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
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
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        let focused_identity = self.reveal.as_ref().map(|reveal| &reveal.identity);
        if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) && tree.state.downcast_ref::<FocusedSlider>().0.as_ref() != focused_identity
        {
            tree.state.downcast_mut::<FocusedSlider>().0 = focused_identity.cloned();
            if let Some(reveal) = &self.reveal {
                let mut find = SliderPosition {
                    target: reveal.target.clone(),
                    rows: &reveal.rows,
                    scroll: self.id.clone(),
                    bounds: None,
                    row_tops: Vec::new(),
                    viewport: None,
                };
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    &mut find,
                );
                if let (Some(target), Some((viewport, translation))) = (find.bounds, find.viewport)
                {
                    // In the list's own coordinates: what is shown starts at
                    // `shown` and is `viewport.height` tall.
                    let shown = translation.y;
                    let top = target.y - viewport.y;
                    let bottom = top + target.height;
                    let tops: Vec<f32> = find.row_tops.iter().map(|row| row - viewport.y).collect();
                    let goal = if top < shown {
                        // Up: the top of the row holding the target.
                        tops.iter()
                            .copied()
                            .filter(|row| *row <= top)
                            .reduce(f32::max)
                            .unwrap_or(top)
                    } else if bottom > shown + viewport.height {
                        // Down: the first row boundary that shows the whole target.
                        let needed = bottom - viewport.height;
                        tops.iter()
                            .copied()
                            .filter(|row| *row >= needed && *row <= top)
                            .fold(top, f32::min)
                    } else {
                        shown
                    };
                    let delta = goal - shown;
                    if delta.abs() > 0.5 {
                        use iced::advanced::widget::operation::scrollable::{
                            AbsoluteOffset, scroll_by,
                        };
                        self.content.as_widget_mut().operate(
                            &mut tree.children[0],
                            layout,
                            renderer,
                            &mut scroll_by(self.id.clone(), AbsoluteOffset { x: 0.0, y: delta }),
                        );
                        shell.request_redraw();
                    }
                }
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if !shell.is_event_captured()
            && let Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(key),
                modifiers,
                ..
            }) = event
            && modifiers.is_empty()
            && matches!(
                key,
                iced::keyboard::key::Named::PageUp
                    | iced::keyboard::key::Named::PageDown
                    | iced::keyboard::key::Named::Home
                    | iced::keyboard::key::Named::End
            )
        {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut ScrollReading {
                    id: self.id.clone(),
                    key: *key,
                },
            );
            shell.capture_event();
            shell.request_redraw();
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
        self.content.as_widget().draw(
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
}

/// Finds the target, the list rows and the scrolled list.
struct SliderPosition<'r> {
    target: iced::widget::Id,
    rows: &'r [iced::widget::Id],
    scroll: iced::widget::Id,
    bounds: Option<Rectangle>,
    row_tops: Vec<f32>,
    viewport: Option<(Rectangle, iced::Vector)>,
}
impl Operation for SliderPosition<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn container(&mut self, id: Option<&iced::widget::Id>, bounds: Rectangle) {
        let Some(id) = id else {
            return;
        };
        if *id == self.target {
            self.bounds = Some(bounds);
        }
        if self.rows.contains(id) {
            self.row_tops.push(bounds.y);
        }
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: iced::Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&self.scroll) {
            self.viewport = Some((bounds, translation));
        }
    }
}

struct ScrollReading {
    id: iced::widget::Id,
    key: iced::keyboard::key::Named,
}

impl Operation for ScrollReading {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id != Some(&self.id) {
            return;
        }
        use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset};
        use iced::keyboard::key::Named;
        match self.key {
            Named::PageUp | Named::PageDown => state.scroll_by(
                AbsoluteOffset {
                    x: 0.0,
                    y: bounds.height
                        * if self.key == Named::PageDown {
                            0.8
                        } else {
                            -0.8
                        },
                },
                bounds,
                content,
            ),
            Named::Home | Named::End => state.snap_to(RelativeOffset {
                x: None,
                y: Some(if self.key == Named::Home { 0.0 } else { 1.0 }),
            }),
            _ => {}
        }
    }
}
