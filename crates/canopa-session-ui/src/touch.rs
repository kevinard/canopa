//! Touch screens drive the same widgets as the pointer: the first finger moves,
//! presses and releases it. One that slides up or down scrolls instead.
use crate::presentation::Pointer;
use wayland_client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface, wl_touch::WlTouch};

#[derive(Default)]
pub struct Touch {
    screens: Vec<(WlSeat, WlTouch)>,
    /// The finger that acts as the pointer.
    finger: Option<Finger>,
}
struct Finger {
    id: i32,
    surface: WlSurface,
    at: (f64, f64),
    drag: Drag,
}
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Still where it went down, or nearly: a tap so far.
    None,
    /// Along a line of text, to select it.
    Along,
    Scroll,
}
/// How far a finger may stray in a tap, in logical pixels.
const SLOP: f64 = 12.;
impl Touch {
    pub fn has(&self, seat: &WlSeat) -> bool {
        self.screens.iter().any(|(s, _)| s == seat)
    }
    pub fn add(&mut self, seat: WlSeat, touch: WlTouch) {
        self.screens.push((seat, touch));
    }
    pub fn remove(&mut self, seat: &WlSeat) {
        self.screens.retain(|(s, touch)| {
            if s == seat {
                touch.release();
            }
            s != seat
        });
        self.finger = None;
    }
    /// Whether this finger is now the pointer.
    pub fn down(&mut self, id: i32, surface: &WlSurface, at: (f64, f64)) -> bool {
        let first = self.finger.is_none();
        if first {
            self.finger = Some(Finger {
                id,
                surface: surface.clone(),
                at,
                drag: Drag::None,
            });
        }
        first
    }
    /// The finger moved; returns the surface it is on, and what it does there,
    /// when it is the pointer.
    pub fn moved(&mut self, id: i32, to: (f64, f64)) -> Option<(WlSurface, Move)> {
        let finger = self.finger.as_mut().filter(|finger| finger.id == id)?;
        let (across, down) = (to.0 - finger.at.0, to.1 - finger.at.1);
        let before = finger.drag;
        if before == Drag::None && across.abs().max(down.abs()) > SLOP {
            finger.drag = if down.abs() > across.abs() {
                Drag::Scroll
            } else {
                Drag::Along
            };
        }
        let moved = if finger.drag == Drag::Scroll {
            finger.at = to;
            Move::Scroll {
                to,
                by: down,
                begins: before != Drag::Scroll,
            }
        } else {
            Move::Point(to)
        };
        Some((finger.surface.clone(), moved))
    }
    /// The finger left; returns the surface it was on when it was the pointer.
    pub fn up(&mut self, id: i32) -> Option<WlSurface> {
        let finger = self.finger.take_if(|finger| finger.id == id)?;
        Some(finger.surface)
    }
    pub fn cancel(&mut self) -> Option<WlSurface> {
        self.finger.take().map(|finger| finger.surface)
    }
}

/// What a moving finger does, in logical pixels.
#[derive(Clone, Copy)]
pub enum Move {
    Point((f64, f64)),
    Scroll {
        to: (f64, f64),
        by: f64,
        begins: bool,
    },
}
impl Move {
    /// The pointer's part, in the surface's physical pixels.
    pub fn pointer(self, scale: f32) -> Vec<Pointer> {
        match self {
            Self::Point(to) => vec![at(to, scale)],
            Self::Scroll { to, by, begins } => {
                let mut inputs = Vec::with_capacity(4);
                if begins {
                    // Nothing under the finger is pressed after all.
                    inputs.extend([Pointer::Leave, Pointer::Release]);
                }
                let y = by as f32 * scale;
                inputs.extend([at(to, scale), Pointer::Scroll { x: 0., y }]);
                inputs
            }
        }
    }
}

/// Where a finger is, in the surface's physical pixels.
pub fn at((x, y): (f64, f64), scale: f32) -> Pointer {
    Pointer::Move {
        x: x as f32 * scale,
        y: y as f32 * scale,
    }
}

/// Route touch to a native host that has `touch: Touch` and
/// `fn pointed(&mut self, &WlSurface, impl Fn(f32) -> Vec<Pointer>)`, which
/// takes the surface's scale and returns what the pointer did there.
#[macro_export]
macro_rules! touch_as_pointer {
    ($app:ty) => {
        impl smithay_client_toolkit::seat::touch::TouchHandler for $app {
            fn down(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
                _: u32,
                _: u32,
                surface: wayland_client::protocol::wl_surface::WlSurface,
                id: i32,
                position: (f64, f64),
            ) {
                use $crate::presentation::Pointer;
                if self.touch.down(id, &surface, position) {
                    self.pointed(&surface, |scale| {
                        vec![$crate::touch::at(position, scale), Pointer::Press]
                    });
                }
            }
            fn up(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
                _: u32,
                _: u32,
                id: i32,
            ) {
                use $crate::presentation::Pointer;
                if let Some(surface) = self.touch.up(id) {
                    self.pointed(&surface, |_| vec![Pointer::Release, Pointer::Leave]);
                }
            }
            fn motion(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
                _: u32,
                id: i32,
                position: (f64, f64),
            ) {
                if let Some((surface, moved)) = self.touch.moved(id, position) {
                    self.pointed(&surface, |scale| moved.pointer(scale));
                }
            }
            fn shape(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
                _: i32,
                _: f64,
                _: f64,
            ) {
            }
            fn orientation(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
                _: i32,
                _: f64,
            ) {
            }
            fn cancel(
                &mut self,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
                _: &wayland_client::protocol::wl_touch::WlTouch,
            ) {
                use $crate::presentation::Pointer;
                // Leaving first, so nothing is pressed.
                if let Some(surface) = self.touch.cancel() {
                    self.pointed(&surface, |_| vec![Pointer::Leave, Pointer::Release]);
                }
            }
        }
        smithay_client_toolkit::delegate_touch!($app);
    };
}
