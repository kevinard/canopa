//! The frozen screens, the selected part and what is drawn on them, without
//! any window. Positions are logical, from the screen's top left corner.
use canopa_capture::OutputFrame;
use iced::{
    Color, Point, Rectangle, Size, Vector,
    advanced::{graphics::core::Bytes, image::Handle},
};
use image::{ImageBuffer, Rgba, RgbaImage};

/// How near the selection's edge a press resizes it.
const EDGE: f32 = 10.0;
/// Drags shorter than this are clicks.
const CLICK: f32 = 4.0;
/// The side of one pixelated block.
const BLOCK: f32 = 14.0;
/// Pen points closer than this add nothing.
const PEN_STEP: f32 = 1.5;

pub const COLORS: [Color; 6] = [
    Color::from_rgb8(0xff, 0x4d, 0x52),
    Color::from_rgb8(0xff, 0xd2, 0x3f),
    Color::from_rgb8(0x2f, 0xc4, 0x7f),
    Color::from_rgb8(0x3d, 0x95, 0xff),
    Color::WHITE,
    Color::BLACK,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Select, move and resize the part to keep.
    Region,
    Arrow,
    Box,
    Pen,
    Marker,
    Text,
    Pixelate,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Arrow(Point, Point),
    Box(Rectangle),
    Pen(Vec<Point>),
    /// A straight line, so its transparent color never covers itself.
    Marker(Point, Point),
    Text(Point, String),
    Pixelate(Rectangle),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub shape: Shape,
    pub color: Color,
}

/// One output as it was when the tool started.
pub struct Screen {
    /// The connector; empty when the compositor does not name it.
    pub name: String,
    pub size: Size,
    /// Physical pixels per logical one.
    pub scale: f32,
    pub pixels: ImageBuffer<Rgba<u8>, Bytes>,
    pub handle: Handle,
    pub drawings: Vec<Drawing>,
    /// The screen as blocks of one color, made when first needed, and the
    /// logical size of a block.
    mosaic: Option<(Handle, Size)>,
}

impl Screen {
    pub fn new(frame: OutputFrame) -> Self {
        let (width, height) = frame.pixels.dimensions();
        let bytes = Bytes::from(frame.pixels.into_raw());
        Self {
            name: frame.name,
            size: Size::new(frame.logical.width as f32, frame.logical.height as f32),
            scale: width as f32 / frame.logical.width as f32,
            pixels: ImageBuffer::from_raw(width, height, bytes.clone())
                .expect("the same dimensions"),
            handle: Handle::from_rgba(width, height, bytes),
            drawings: Vec::new(),
            mosaic: None,
        }
    }

    pub fn bounds(&self) -> Rectangle {
        Rectangle::with_size(self.size)
    }

    /// The physical pixels that a logical area covers: x, y, width, height.
    pub fn physical(&self, area: Rectangle) -> [u32; 4] {
        let edge = |at: f32, limit: u32| ((at * self.scale).round() as u32).min(limit);
        let (width, height) = self.pixels.dimensions();
        let [left, top] = [edge(area.x, width - 1), edge(area.y, height - 1)];
        let right = edge(area.x + area.width, width).max(left + 1);
        let bottom = edge(area.y + area.height, height).max(top + 1);
        [left, top, right - left, bottom - top]
    }

    /// The blocks to show through a pixelated area, and where they lie.
    pub fn mosaic(&self) -> Option<(&Handle, Rectangle)> {
        let (handle, size) = self.mosaic.as_ref()?;
        Some((handle, Rectangle::with_size(*size)))
    }

    fn make_mosaic(&mut self) {
        if self.mosaic.is_some() {
            return;
        }
        let side = ((BLOCK * self.scale).round() as u32).max(2);
        let (width, height) = self.pixels.dimensions();
        let blocks = RgbaImage::from_fn(width.div_ceil(side), height.div_ceil(side), |x, y| {
            let mut sum = [0u64; 3];
            let mut count = 0;
            for y in y * side..((y + 1) * side).min(height) {
                for x in x * side..((x + 1) * side).min(width) {
                    let pixel = self.pixels.get_pixel(x, y);
                    for (sum, value) in sum.iter_mut().zip(pixel.0) {
                        *sum += u64::from(value);
                    }
                    count += 1;
                }
            }
            let [r, g, b] = sum.map(|sum| (sum / count) as u8);
            Rgba([r, g, b, 255])
        });
        let (columns, rows) = blocks.dimensions();
        let logical = |blocks: u32| (blocks * side) as f32 / self.scale;
        self.mosaic = Some((
            Handle::from_rgba(columns, rows, blocks.into_raw()),
            Size::new(logical(columns), logical(rows)),
        ));
    }
}

/// The sides of the selection a drag moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

enum Drag {
    Select(Point),
    /// From the pointer to the selection's corner.
    Move(Vector),
    Resize(Edges, Rectangle),
    Draw(Point, Drawing),
}

/// Text that is still being typed.
pub struct Typing {
    pub at: Point,
    pub text: String,
}

pub struct Editor {
    pub screens: Vec<Screen>,
    /// The screen that the keyboard and the bar act on.
    pub active: usize,
    pub tool: Tool,
    pub color: Color,
    pub typing: Option<Typing>,
    /// Shown once the arrow keys move it.
    pub pointer: Option<Point>,
    /// The selected part of the active screen.
    selection: Option<Rectangle>,
    drag: Option<Drag>,
}

fn between(from: Point, to: Point) -> Rectangle {
    Rectangle::new(
        Point::new(from.x.min(to.x), from.y.min(to.y)),
        Size::new((from.x - to.x).abs(), (from.y - to.y).abs()),
    )
}

/// The edges of `area` near `point`, if any.
pub fn edges(area: Rectangle, point: Point) -> Option<Edges> {
    if !area.expand(EDGE).contains(point) {
        return None;
    }
    let near = |a: f32, b: f32, at: f32| {
        let (a, b) = ((at - a).abs(), (at - b).abs());
        (a <= EDGE && a <= b, b <= EDGE && b < a)
    };
    let (left, right) = near(area.x, area.x + area.width, point.x);
    let (top, bottom) = near(area.y, area.y + area.height, point.y);
    let edges = Edges {
        left,
        right,
        top,
        bottom,
    };
    (edges != Edges::default()).then_some(edges)
}

impl Editor {
    pub fn new(screens: Vec<Screen>) -> Self {
        Self {
            screens,
            active: 0,
            tool: Tool::Region,
            color: COLORS[0],
            typing: None,
            pointer: None,
            selection: None,
            drag: None,
        }
    }

    fn screen(&self) -> &Screen {
        &self.screens[self.active]
    }

    pub fn selection(&self) -> Option<Rectangle> {
        self.selection
    }

    /// What to keep: the selection, or all of the screen without one.
    pub fn area(&self) -> Rectangle {
        self.selection.unwrap_or_else(|| self.screen().bounds())
    }

    /// The kept part's size in pixels.
    pub fn size_label(&self) -> String {
        let [_, _, width, height] = self.screen().physical(self.area());
        fl!(
            "screenshot-size",
            width = width.to_string(),
            height = height.to_string()
        )
    }

    pub fn can_undo(&self) -> bool {
        self.typing.is_some() || !self.screen().drawings.is_empty()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The drawing under the pointer, before it is let go.
    pub fn draft(&self) -> Option<&Drawing> {
        match &self.drag {
            Some(Drag::Draw(_, drawing)) => Some(drawing),
            _ => None,
        }
    }

    /// Give another screen the keyboard. The selection belongs to one screen.
    pub fn activate(&mut self, screen: usize) {
        if screen != self.active && screen < self.screens.len() && self.drag.is_none() {
            self.finish_text();
            self.active = screen;
            self.selection = None;
            self.pointer = None;
        }
    }

    pub fn select_screen(&mut self) {
        self.finish_text();
        self.selection = Some(self.screen().bounds());
    }

    pub fn choose(&mut self, tool: Tool) {
        self.finish_text();
        self.drag = None;
        self.tool = tool;
    }

    pub fn next_color(&mut self) {
        let index = COLORS.iter().position(|color| *color == self.color);
        self.color = COLORS[index.map_or(0, |index| (index + 1) % COLORS.len())];
    }

    pub fn undo(&mut self) {
        self.drag = None;
        if self.typing.take().is_none() {
            self.screens[self.active].drawings.pop();
        }
    }

    /// Keep the text that is being typed.
    pub fn finish_text(&mut self) {
        if let Some(Typing { at, text }) = self.typing.take()
            && !text.trim().is_empty()
        {
            let color = self.color;
            self.screens[self.active].drawings.push(Drawing {
                shape: Shape::Text(at, text),
                color,
            });
        }
    }

    pub fn press(&mut self, screen: usize, point: Point) {
        self.activate(screen);
        self.finish_text();
        let shape = match self.tool {
            Tool::Region => {
                self.drag = Some(match self.selection {
                    Some(area) if edges(area, point).is_some() => {
                        Drag::Resize(edges(area, point).unwrap_or_default(), area)
                    }
                    Some(area) if area.contains(point) => Drag::Move(area.position() - point),
                    _ => Drag::Select(point),
                });
                return;
            }
            Tool::Text => {
                self.typing = Some(Typing {
                    at: point,
                    text: String::new(),
                });
                return;
            }
            Tool::Arrow => Shape::Arrow(point, point),
            Tool::Box => Shape::Box(between(point, point)),
            Tool::Pen => Shape::Pen(vec![point]),
            Tool::Marker => Shape::Marker(point, point),
            Tool::Pixelate => {
                self.screens[self.active].make_mosaic();
                Shape::Pixelate(between(point, point))
            }
        };
        self.drag = Some(Drag::Draw(
            point,
            Drawing {
                shape,
                color: self.color,
            },
        ));
    }

    /// Follow the pointer during a drag.
    pub fn drag_to(&mut self, point: Point) {
        let size = self.screen().size;
        let point = Point::new(
            point.x.clamp(0.0, size.width),
            point.y.clamp(0.0, size.height),
        );
        match &mut self.drag {
            None => {}
            Some(Drag::Select(from)) => {
                let area = between(*from, point);
                self.selection = (area.width >= CLICK && area.height >= CLICK).then_some(area);
            }
            Some(Drag::Move(grip)) => {
                if let Some(area) = &mut self.selection {
                    let corner = point + *grip;
                    area.x = corner.x.clamp(0.0, size.width - area.width);
                    area.y = corner.y.clamp(0.0, size.height - area.height);
                }
            }
            Some(Drag::Resize(edges, area)) => {
                let side = |moves: bool, at: f32, to: f32| if moves { to } else { at };
                let from = Point::new(
                    side(edges.left, area.x, point.x),
                    side(edges.top, area.y, point.y),
                );
                let to = Point::new(
                    side(edges.right, area.x + area.width, point.x),
                    side(edges.bottom, area.y + area.height, point.y),
                );
                let area = between(from, to);
                if area.width >= CLICK && area.height >= CLICK {
                    self.selection = Some(area);
                }
            }
            Some(Drag::Draw(from, drawing)) => match &mut drawing.shape {
                Shape::Arrow(_, to) | Shape::Marker(_, to) => *to = point,
                Shape::Box(area) | Shape::Pixelate(area) => *area = between(*from, point),
                Shape::Pen(points) => {
                    if points
                        .last()
                        .is_none_or(|last| last.distance(point) >= PEN_STEP)
                    {
                        points.push(point);
                    }
                }
                Shape::Text(..) => {}
            },
        }
    }

    pub fn release(&mut self) {
        let Some(Drag::Draw(_, drawing)) = self.drag.take() else {
            return;
        };
        let drawn = match &drawing.shape {
            Shape::Arrow(from, to) | Shape::Marker(from, to) => from.distance(*to) >= CLICK,
            Shape::Box(area) | Shape::Pixelate(area) => area.width.max(area.height) >= CLICK,
            Shape::Pen(points) => points.len() > 1,
            Shape::Text(..) => true,
        };
        if drawn {
            self.screens[self.active].drawings.push(drawing);
        }
    }

    /// Move the keyboard's pointer, with whatever it drags.
    pub fn nudge(&mut self, step: Vector) {
        let size = self.screen().size;
        let from = self.pointer.unwrap_or_else(|| self.area().center());
        let to = from + step;
        let to = Point::new(to.x.clamp(0.0, size.width), to.y.clamp(0.0, size.height));
        self.pointer = Some(to);
        self.drag_to(to);
    }

    /// Press or let go at the keyboard's pointer.
    pub fn toggle_press(&mut self) {
        if self.dragging() {
            self.release();
        } else {
            self.nudge(Vector::ZERO);
            if let Some(point) = self.pointer {
                self.press(self.active, point);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use canopa_capture::LogicalRect;

    /// A 200 × 100 screen at `scale`, black but for a white right half.
    pub fn screen(scale: u32) -> Screen {
        Screen::new(OutputFrame {
            name: "TEST-1".into(),
            logical: LogicalRect {
                x: 0,
                y: 0,
                width: 200,
                height: 100,
            },
            pixels: RgbaImage::from_fn(200 * scale, 100 * scale, |x, _| {
                let value = if x < 100 * scale { 0 } else { 255 };
                Rgba([value, value, value, 255])
            }),
        })
    }

    fn drag(editor: &mut Editor, from: (f32, f32), to: (f32, f32)) {
        editor.press(0, from.into());
        editor.drag_to(to.into());
        editor.release();
    }

    fn area(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    #[test]
    fn the_region_is_selected_moved_resized_and_cleared() {
        let mut editor = Editor::new(vec![screen(1)]);
        assert_eq!(editor.area(), area(0.0, 0.0, 200.0, 100.0));
        drag(&mut editor, (120.0, 80.0), (20.0, 20.0));
        assert_eq!(editor.selection(), Some(area(20.0, 20.0, 100.0, 60.0)));
        // Inside, it moves and stays on the screen.
        drag(&mut editor, (70.0, 50.0), (0.0, 95.0));
        assert_eq!(editor.selection(), Some(area(0.0, 40.0, 100.0, 60.0)));
        // A corner, dragged past the opposite one.
        drag(&mut editor, (100.0, 100.0), (50.0, 0.0));
        assert_eq!(editor.selection(), Some(area(0.0, 0.0, 50.0, 40.0)));
        // One edge leaves the others.
        drag(&mut editor, (52.0, 20.0), (90.0, 90.0));
        assert_eq!(editor.selection(), Some(area(0.0, 0.0, 90.0, 40.0)));
        drag(&mut editor, (150.0, 80.0), (151.0, 80.0));
        assert_eq!(editor.selection(), None, "a click elsewhere clears it");
    }

    #[test]
    fn the_keyboard_selects_and_draws() {
        let mut editor = Editor::new(vec![screen(1)]);
        editor.nudge(Vector::new(-50.0, -30.0));
        editor.toggle_press();
        editor.nudge(Vector::new(30.0, 20.0));
        editor.toggle_press();
        assert_eq!(editor.selection(), Some(area(50.0, 20.0, 30.0, 20.0)));
        editor.choose(Tool::Arrow);
        editor.toggle_press();
        assert!(editor.draft().is_some());
        editor.nudge(Vector::new(10.0, 0.0));
        editor.toggle_press();
        assert_eq!(
            editor.screens[0].drawings[0].shape,
            Shape::Arrow(Point::new(80.0, 40.0), Point::new(90.0, 40.0))
        );
        assert!(!editor.dragging());
    }

    #[test]
    fn clicks_draw_nothing_and_undo_takes_back_the_last_drawing() {
        let mut editor = Editor::new(vec![screen(1)]);
        for tool in [
            Tool::Arrow,
            Tool::Box,
            Tool::Pen,
            Tool::Marker,
            Tool::Pixelate,
        ] {
            editor.choose(tool);
            editor.press(0, Point::new(9.0, 9.0));
            editor.release();
        }
        assert!(editor.screens[0].drawings.is_empty());
        editor.choose(Tool::Pen);
        drag(&mut editor, (9.0, 9.0), (30.0, 9.0));
        editor.choose(Tool::Text);
        editor.press(0, Point::new(50.0, 50.0));
        editor.typing.as_mut().unwrap().text = "Here".into();
        editor.press(0, Point::new(90.0, 50.0));
        assert_eq!(editor.screens[0].drawings.len(), 2);
        // The empty text first, then the typed one.
        editor.undo();
        assert_eq!(editor.screens[0].drawings.len(), 2);
        editor.undo();
        assert!(matches!(
            editor.screens[0].drawings[..],
            [Drawing {
                shape: Shape::Pen(_),
                ..
            }]
        ));
    }

    #[test]
    fn another_screen_starts_without_a_selection() {
        let mut editor = Editor::new(vec![screen(1), screen(2)]);
        drag(&mut editor, (0.0, 0.0), (50.0, 50.0));
        editor.press(1, Point::new(10.0, 10.0));
        assert_eq!((editor.active, editor.selection()), (1, None));
        // A drag keeps its screen.
        editor.activate(0);
        assert_eq!(editor.active, 1);
        assert_eq!(
            editor.screens[1].physical(area(0.4, 0.0, 10.0, 5.2)),
            [1, 0, 20, 10]
        );
    }
}
