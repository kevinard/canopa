//! One frozen screen: the picture, the drawings, and the selection over them.
use crate::{
    draw::{self, around},
    edit::{Edges, Editor, Tool, edges},
    ui::Message,
};
use iced::{
    Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget,
        image::{self, FilterMethod, Renderer as _},
        layout, mouse,
        renderer::{self, Quad},
        text::{self, Renderer as _},
        widget::Tree,
    },
};

const DIM: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.55);
/// Without a selection the whole screen is kept, so it is only a little dark.
const DIM_ALL: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.25);
const HANDLE: f32 = 9.0;

pub struct Board<'a> {
    pub editor: &'a Editor,
    pub screen: usize,
    pub font: Font,
}

fn fill(renderer: &mut iced::Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(
        Quad {
            bounds,
            ..Quad::default()
        },
        color,
    );
}

impl Board<'_> {
    fn active(&self) -> bool {
        self.editor.active == self.screen
    }

    fn selection(&self) -> Option<Rectangle> {
        self.editor.selection().filter(|_| self.active())
    }

    fn draw_selection(&self, renderer: &mut iced::Renderer, area: Rectangle, bounds: Rectangle) {
        for part in around(bounds, area) {
            fill(renderer, part, DIM);
        }
    }

    /// The outline, the handles and the size in pixels.
    fn draw_frame(
        &self,
        renderer: &mut iced::Renderer,
        area: Rectangle,
        bounds: Rectangle,
        theme: &Theme,
    ) {
        let colors = canopa_ui::colors(theme);
        renderer.fill_quad(
            Quad {
                bounds: area.expand(2.0),
                border: Border {
                    color: colors.accent,
                    width: 2.0,
                    ..Border::default()
                },
                ..Quad::default()
            },
            Color::TRANSPARENT,
        );
        if self.editor.tool == Tool::Region {
            let (middle, corner) = (area.center(), area.position() + (area.size().into()));
            for (x, y) in [
                (area.x, area.y),
                (middle.x, area.y),
                (corner.x, area.y),
                (area.x, middle.y),
                (corner.x, middle.y),
                (area.x, corner.y),
                (middle.x, corner.y),
                (corner.x, corner.y),
            ] {
                let bounds = Rectangle::new(
                    Point::new(x - HANDLE / 2.0, y - HANDLE / 2.0),
                    Size::new(HANDLE, HANDLE),
                );
                fill(renderer, bounds, colors.accent);
            }
        }
        let label = self.editor.size_label();
        let size = Size::new(label.chars().count() as f32 * 8.0 + 16.0, 24.0);
        let above = area.y - size.height - 8.0;
        let at = Point::new(
            area.x.min(bounds.width - size.width).max(0.0),
            if above >= 0.0 { above } else { area.y + 8.0 },
        );
        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(at, size),
                border: Border::default().rounded(6),
                ..Quad::default()
            },
            colors.surface,
        );
        renderer.fill_text(
            text::Text {
                content: label,
                bounds: size,
                size: Pixels(13.0),
                line_height: text::LineHeight::default(),
                font: draw::text_font(self.font),
                align_x: text::Alignment::Center,
                align_y: iced::alignment::Vertical::Center,
                shaping: text::Shaping::Auto,
                wrapping: text::Wrapping::None,
            },
            Rectangle::new(at, size).center(),
            colors.text,
            Rectangle::new(at, size),
        );
    }
}

impl Widget<Message, Theme, iced::Renderer> for Board<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let screen = &self.editor.screens[self.screen];
        let bounds = layout.bounds();
        renderer.with_layer(bounds, |renderer| {
            renderer.draw_image(
                image::Image::new(screen.handle.clone())
                    .filter_method(FilterMethod::Nearest)
                    .snap(true),
                screen.bounds(),
                bounds,
            );
        });
        let draft = self.editor.draft().filter(|_| self.active());
        for drawing in screen.drawings.iter().chain(draft) {
            draw::draw(renderer, screen, drawing, self.font);
        }
        renderer.with_layer(bounds, |renderer| match self.selection() {
            Some(area) => {
                self.draw_selection(renderer, area, bounds);
                self.draw_frame(renderer, area, bounds, theme);
            }
            // Drawing needs the real colors.
            None if self.editor.tool == Tool::Region || !self.active() => {
                fill(renderer, bounds, DIM_ALL);
            }
            None => {}
        });
        if let Some(at) = self.editor.pointer.filter(|_| self.active()) {
            renderer.with_layer(bounds, |renderer| {
                for (side, thick, color) in [(22.0, 4.0, Color::BLACK), (20.0, 2.0, Color::WHITE)] {
                    for size in [Size::new(side, thick), Size::new(thick, side)] {
                        let corner = Point::new(at.x - size.width / 2.0, at.y - size.height / 2.0);
                        fill(renderer, Rectangle::new(corner, size), color);
                    }
                }
            });
        }
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Some(at) = cursor.position() else {
            return;
        };
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.editor.dragging() => {
                shell.publish(Message::Drag(at));
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                shell.publish(Message::Press(self.screen, at));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if self.editor.dragging() =>
            {
                shell.publish(Message::Release);
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        _: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        use mouse::Interaction;
        match (self.editor.tool, cursor.position(), self.selection()) {
            (Tool::Text, ..) => Interaction::Text,
            (Tool::Region, Some(at), Some(area)) => match edges(area, at) {
                Some(Edges {
                    left,
                    right,
                    top,
                    bottom,
                }) => match (left || right, top || bottom) {
                    (true, true) if left == top => Interaction::ResizingDiagonallyDown,
                    (true, true) => Interaction::ResizingDiagonallyUp,
                    (true, false) => Interaction::ResizingHorizontally,
                    _ => Interaction::ResizingVertically,
                },
                None if area.contains(at) => Interaction::Move,
                None => Interaction::Crosshair,
            },
            _ => Interaction::Crosshair,
        }
    }
}

impl<'a> From<Board<'a>> for Element<'a, Message> {
    fn from(board: Board<'a>) -> Self {
        Self::new(board)
    }
}
