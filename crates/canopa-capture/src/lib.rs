//! One still image of every output, read directly from the compositor.
//!
//! Capture uses `ext-image-copy-capture-v1` when the compositor offers it and
//! `wlr-screencopy` v3 otherwise. It never touches the clipboard or publishes a
//! file; asking for consent and using the pixels belong to the caller.
use std::{os::unix::net::UnixStream, sync::atomic::AtomicBool, time::Instant};

mod pixels;
#[cfg(test)]
mod tests;
mod wayland;

pub const MAX_OUTPUTS: usize = 16;
pub const MAX_SIDE: u32 = 16_384;
/// Shared by all outputs of one capture.
pub const MAX_PIXELS: usize = 64 * 1024 * 1024;
/// Shared by all outputs of one capture.
pub const MAX_BYTES: usize = MAX_PIXELS * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub struct OutputFrame {
    /// Empty when the compositor does not name the output.
    pub name: String,
    pub logical: LogicalRect,
    /// Upright physical pixels, independent of subsequent output/layout changes.
    pub pixels: image::RgbaImage,
}

/// Capture every output, without the cursor, over a fresh compositor connection.
///
/// Blocks until all outputs are read. Setting `stop` or reaching `end` fails the
/// capture, as does any change of the output layout while it runs.
pub fn capture_outputs(
    stream: UnixStream,
    stop: &AtomicBool,
    end: Instant,
) -> anyhow::Result<Vec<OutputFrame>> {
    wayland::capture(stream, stop, end)
}
