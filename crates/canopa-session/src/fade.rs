//! The wallpaper's cross-fade. The new picture is drawn on a subsurface with
//! rising opacity above the wallpaper surface, which keeps showing the old one,
//! so the daemon never holds a decoded picture it is not about to show.
use crate::background;
use anyhow::Result;
use image::RgbImage;
use smithay_client_toolkit::{
    shm::{Shm, slot::SlotPool},
    subcompositor::SubcompositorState,
};
use std::time::{Duration, Instant};
use wayland_client::{
    QueueHandle,
    protocol::{wl_shm, wl_subsurface::WlSubsurface, wl_surface::WlSurface},
};

pub(crate) const DURATION: Duration = Duration::from_millis(320);

pub(crate) struct Fade {
    subsurface: WlSubsurface,
    surface: WlSurface,
    pool: SlotPool,
    image: RgbImage,
    started: Instant,
}

impl Fade {
    /// Begin showing `image` above `parent`. The caller commits the parent.
    pub fn start(
        image: RgbImage,
        parent: &WlSurface,
        scale: i32,
        subcompositor: &SubcompositorState,
        shm: &Shm,
        qh: &QueueHandle<crate::wayland::App>,
    ) -> Result<Self> {
        let pool = SlotPool::new(
            background::dimensions(image.width(), image.height())? * 2,
            shm,
        )?;
        let (subsurface, surface) = subcompositor.create_subsurface(parent.clone(), qh);
        subsurface.set_desync();
        surface.set_buffer_scale(scale);
        let mut fade = Self {
            subsurface,
            surface,
            pool,
            image,
            started: Instant::now(),
        };
        fade.draw(qh)?;
        Ok(fade)
    }
    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }
    pub fn finished(&self) -> bool {
        self.started.elapsed() >= DURATION
    }
    /// Submit the picture at this moment's opacity and ask for the next frame.
    pub fn draw(&mut self, qh: &QueueHandle<crate::wayland::App>) -> Result<()> {
        let (width, height) = (self.image.width() as i32, self.image.height() as i32);
        let progress = (self.started.elapsed().as_secs_f32() / DURATION.as_secs_f32()).min(1.);
        // The first frame already shows a little of the picture.
        let eased = progress * progress * (3. - 2. * progress);
        let opacity = (eased * 255.).round().max(8.) as u32;
        let (buffer, canvas) =
            self.pool
                .create_buffer(width, height, width * 4, wl_shm::Format::Argb8888)?;
        write(&self.image, canvas, opacity);
        buffer.attach_to(&self.surface)?;
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.frame(qh, self.surface.clone());
        self.surface.commit();
        Ok(())
    }
    pub fn image(&self) -> &RgbImage {
        &self.image
    }
}
impl Drop for Fade {
    fn drop(&mut self) {
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

/// Write an image as premultiplied ARGB (or XRGB) pixels of one opacity.
pub(crate) fn write(image: &RgbImage, canvas: &mut [u8], opacity: u32) {
    for (from, to) in image.chunks_exact(3).zip(canvas.chunks_exact_mut(4)) {
        // Red and blue share one multiplication: each result fits its 16 bits.
        let (red_blue, green) = (
            (((u32::from(from[0]) << 16) | u32::from(from[2])) * (opacity + 1)) >> 8,
            (u32::from(from[1]) * (opacity + 1)) >> 8,
        );
        let pixel = opacity << 24 | red_blue & 0x00ff_00ff | green << 8;
        to.copy_from_slice(&pixel.to_ne_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixels_are_premultiplied_and_exact_when_opaque() {
        let image = RgbImage::from_pixel(1, 1, image::Rgb([255, 128, 7]));
        let mut canvas = [0; 4];
        write(&image, &mut canvas, 255);
        assert_eq!(u32::from_ne_bytes(canvas), 0xffff_8007);
        write(&image, &mut canvas, 127);
        assert_eq!(u32::from_ne_bytes(canvas), 0x7f7f_4003);
    }
}
