//! Drawing a [`Shape`], the same way on the screen and in the saved image.
use crate::edit::{Drawing, Screen, Shape};
use iced::{
    Color, Font, Pixels, Point, Rectangle, Vector,
    advanced::{
        graphics::geometry::{self, Frame, LineCap, LineJoin, Path, Stroke},
        image::{self, FilterMethod},
        text::{self, Text},
    },
    font::Weight,
};
use std::fmt;

pub const TEXT_SIZE: f32 = 24.0;
pub const LINE_HEIGHT: text::LineHeight = text::LineHeight::Relative(1.3);
const STROKE: f32 = 4.0;
const MARKER: f32 = 22.0;
const ARROW_HEAD: f32 = 18.0;

pub trait Renderer:
    geometry::Renderer + image::Renderer<Handle = image::Handle> + text::Renderer<Font = Font>
{
}
impl<R> Renderer for R where
    R: geometry::Renderer + image::Renderer<Handle = image::Handle> + text::Renderer<Font = Font>
{
}

/// The font of text on the screenshot.
pub fn text_font(font: Font) -> Font {
    Font {
        weight: Weight::Semibold,
        ..font
    }
}

/// Draw one shape above what is already there.
pub fn draw<R: Renderer>(renderer: &mut R, screen: &Screen, drawing: &Drawing, font: Font) {
    let bounds = screen.bounds();
    let color = drawing.color;
    // Quads, lines, images and text of one layer have an order of their own.
    match &drawing.shape {
        Shape::Pixelate(area) => {
            if let Some((blocks, bounds)) = screen.mosaic() {
                renderer.with_layer(*area, |renderer| {
                    renderer.draw_image(
                        image::Image::new(blocks.clone())
                            .filter_method(FilterMethod::Nearest)
                            .snap(true),
                        bounds,
                        *area,
                    );
                });
            }
        }
        Shape::Text(at, content) => renderer.with_layer(bounds, |renderer| {
            renderer.fill_text(
                Text {
                    content: content.clone(),
                    bounds: bounds.size(),
                    size: Pixels(TEXT_SIZE),
                    line_height: LINE_HEIGHT,
                    font: text_font(font),
                    align_x: text::Alignment::Left,
                    align_y: iced::alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                *at,
                color,
                bounds,
            );
        }),
        shape => renderer.with_layer(bounds, |renderer| {
            let mut frame = Frame::new(renderer, bounds.size());
            lines(&mut frame, shape, color);
            renderer.draw_geometry(frame.into_geometry());
        }),
    }
}

fn lines<R: geometry::Renderer>(frame: &mut Frame<R>, shape: &Shape, color: Color) {
    let stroke = Stroke::default()
        .with_color(color)
        .with_width(STROKE)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round);
    match shape {
        Shape::Arrow(from, to) => {
            let length = from.distance(*to);
            if length < f32::EPSILON {
                return;
            }
            let along = (*to - *from) * (1.0 / length);
            let across = Vector::new(-along.y, along.x);
            // A short arrow is all head.
            let head = ARROW_HEAD.min(length);
            let base = *to - along * head;
            frame.stroke(&Path::line(*from, base), stroke);
            let head = Path::new(|path| {
                path.move_to(*to);
                path.line_to(base + across * (head * 0.5));
                path.line_to(base - across * (head * 0.5));
                path.close();
            });
            frame.fill(&head, color);
        }
        Shape::Box(area) => {
            let path = Path::rounded_rectangle(area.position(), area.size(), 3.0.into());
            frame.stroke(&path, stroke);
        }
        Shape::Pen(points) => frame.stroke(&smooth(points), stroke),
        Shape::Marker(from, to) => frame.stroke(
            &Path::line(*from, *to),
            stroke
                .with_color(color.scale_alpha(0.4))
                .with_width(MARKER)
                .with_line_cap(LineCap::Butt),
        ),
        Shape::Text(..) | Shape::Pixelate(_) => {}
    }
}

/// A curve through the middles of the pointer's steps.
fn smooth(points: &[Point]) -> Path {
    Path::new(|path| {
        let [first, rest @ ..] = points else { return };
        path.move_to(*first);
        for pair in rest.windows(2) {
            let middle = pair[0] + (pair[1] - pair[0]) * 0.5;
            path.quadratic_curve_to(pair[0], middle);
        }
        if let Some(last) = rest.last() {
            path.line_to(*last);
        }
    })
}

/// Fill the parts of `bounds` around `hole`.
pub fn around(bounds: Rectangle, hole: Rectangle) -> [Rectangle; 4] {
    let (right, bottom) = (hole.x + hole.width, hole.y + hole.height);
    let area = |x: f32, y: f32, width: f32, height: f32| Rectangle {
        x,
        y,
        width: width.max(0.0),
        height: height.max(0.0),
    };
    [
        area(0.0, 0.0, bounds.width, hole.y),
        area(0.0, bottom, bounds.width, bounds.height - bottom),
        area(0.0, hole.y, hole.x, hole.height),
        area(right, hole.y, bounds.width - right, hole.height),
    ]
}

impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
