//! Buffer limits and conversion of compositor buffers to upright RGBA.
use std::{
    fs::File,
    os::unix::fs::FileExt,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use wayland_client::{
    WEnum,
    protocol::{wl_output, wl_shm},
};

use super::{MAX_BYTES, MAX_SIDE};

#[cfg(test)]
mod tests;

/// A shared-memory buffer the compositor asked for, within the capture limits.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Layout {
    pub(super) format: wl_shm::Format,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) stride: u32,
}

impl Layout {
    pub(super) fn checked(
        format: WEnum<wl_shm::Format>,
        width: u32,
        height: u32,
        stride: u32,
    ) -> anyhow::Result<Self> {
        let WEnum::Value(
            format @ (wl_shm::Format::Xrgb8888
            | wl_shm::Format::Argb8888
            | wl_shm::Format::Xbgr8888
            | wl_shm::Format::Abgr8888),
        ) = format
        else {
            anyhow::bail!("Screenshot buffer format unavailable");
        };
        anyhow::ensure!(
            width > 0
                && height > 0
                && width <= MAX_SIDE
                && height <= MAX_SIDE
                && stride >= width * 4
                && stride <= width * 4 + 65_536
                && stride as u64 * height as u64 <= MAX_BYTES as u64,
            "Screenshot buffer exceeds limits"
        );
        Ok(Self {
            format,
            width,
            height,
            stride,
        })
    }

    pub(super) fn bytes(self) -> usize {
        self.stride as usize * self.height as usize
    }

    pub(super) fn pixels(
        self,
        file: &File,
        inverted: bool,
        transform: wl_output::Transform,
        stop: &AtomicBool,
        end: Instant,
    ) -> anyhow::Result<image::RgbaImage> {
        let (width, height) = upright((self.width, self.height), transform);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width as usize * height as usize * 4)?;
        pixels.resize(width as usize * height as usize * 4, 0);
        let mut row = vec![0; self.stride as usize];
        for y in 0..self.height {
            check(stop, end)?;
            file.read_exact_at(&mut row, y as u64 * self.stride as u64)?;
            let upright_y = if inverted { self.height - 1 - y } else { y };
            for x in 0..self.width {
                let word = u32::from_ne_bytes(
                    row[x as usize * 4..x as usize * 4 + 4]
                        .try_into()
                        .expect("four-byte pixel"),
                );
                let (red, blue) = match self.format {
                    wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888 => {
                        ((word >> 16) as u8, word as u8)
                    }
                    _ => (word as u8, (word >> 16) as u8),
                };
                let alpha = match self.format {
                    wl_shm::Format::Argb8888 | wl_shm::Format::Abgr8888 => (word >> 24) as u8,
                    _ => 255,
                };
                let unpremultiply = |channel: u8| {
                    if alpha == 0 {
                        0
                    } else {
                        ((u32::from(channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha))
                            .min(255) as u8
                    }
                };
                let (dx, dy) = point(x, upright_y, self.width, self.height, transform);
                let offset = (dy as usize * width as usize + dx as usize) * 4;
                pixels[offset..offset + 4].copy_from_slice(&[
                    unpremultiply(red),
                    unpremultiply((word >> 8) as u8),
                    unpremultiply(blue),
                    alpha,
                ]);
            }
        }
        image::RgbaImage::from_raw(width, height, pixels)
            .ok_or_else(|| anyhow::anyhow!("Screenshot pixels unavailable"))
    }
}

/// The size of a transformed buffer once its rotation is undone.
pub(super) fn upright<T>((width, height): (T, T), transform: wl_output::Transform) -> (T, T) {
    use wl_output::Transform;
    match transform {
        Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270 => {
            (height, width)
        }
        _ => (width, height),
    }
}

fn point(x: u32, y: u32, w: u32, h: u32, transform: wl_output::Transform) -> (u32, u32) {
    use wl_output::Transform;
    match transform {
        Transform::Normal => (x, y),
        // wl_output describes the buffer transform; decode with its inverse.
        Transform::_90 => (h - 1 - y, x),
        Transform::_180 => (w - 1 - x, h - 1 - y),
        Transform::_270 => (y, w - 1 - x),
        Transform::Flipped => (w - 1 - x, y),
        Transform::Flipped90 => (y, x),
        Transform::Flipped180 => (x, h - 1 - y),
        Transform::Flipped270 => (h - 1 - y, w - 1 - x),
        _ => unreachable!("known output transform"),
    }
}

/// Fails once the caller gives up or the deadline passes.
pub(super) fn check(stop: &AtomicBool, end: Instant) -> anyhow::Result<()> {
    anyhow::ensure!(!stop.load(Ordering::Relaxed), "Screenshot cancelled");
    anyhow::ensure!(Instant::now() < end, "Screenshot timed out");
    Ok(())
}
