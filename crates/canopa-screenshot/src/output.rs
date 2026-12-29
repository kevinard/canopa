//! What happens to a finished screenshot: a file, the clipboard, a notification.
use crate::{draw, edit::Screen};
use anyhow::{Context, Result, ensure};
use canopa_clipboard::{Clipboard, Options, Payload, Source};
use iced::{
    Color, Font, Pixels, Rectangle, Size, Vector,
    advanced::{Renderer as _, renderer::Headless},
};
use image::{ExtendedColorType, ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use zbus::zvariant::Value;

/// The part of a screen to keep, and whether to save it as a file too.
pub struct Kept {
    pub screen: Screen,
    pub area: Rectangle,
    pub save: bool,
    pub font: Font,
}

impl Kept {
    /// The selected pixels as captured, under the drawings.
    fn compose(&self) -> RgbaImage {
        let [x, y, width, height] = self.screen.physical(self.area);
        let mut image =
            image::imageops::crop_imm(&self.screen.pixels, x, y, width, height).to_image();
        if self.screen.drawings.is_empty() {
            return image;
        }
        let scale = self.screen.scale;
        let mut renderer = iced_tiny_skia::Renderer::new(self.font, Pixels(16.0));
        renderer.with_translation(
            Vector::new(-(x as f32), -(y as f32)) * (1.0 / scale),
            |renderer| {
                for drawing in &self.screen.drawings {
                    draw::draw(renderer, &self.screen, drawing, self.font);
                }
            },
        );
        // Alpha is multiplied into the colors.
        let drawn = renderer.screenshot(Size::new(width, height), scale, Color::TRANSPARENT);
        for (pixel, over) in image.pixels_mut().zip(drawn.chunks_exact(4)) {
            let through = 255 - u32::from(over[3]);
            for (value, over) in pixel.0.iter_mut().zip(over).take(3) {
                *value =
                    (u32::from(*over) + (u32::from(*value) * through + 127) / 255).min(255) as u8;
            }
        }
        image
    }

    fn png(&self) -> Result<Vec<u8>> {
        let image = self.compose();
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes).write_image(
            &image,
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )?;
        Ok(bytes)
    }
}

/// `Screenshots` in the person's Pictures folder.
fn folder() -> Result<PathBuf> {
    let home = std::env::home_dir().context("no home folder")?;
    let pictures = canopa_file::user_dirs::load(&home, &canopa_config::config_home()?)
        .remove("PICTURES")
        .unwrap_or_else(|| home.join("Pictures"));
    Ok(pictures.join("Screenshots"))
}

/// Write a new file, never over another one.
fn save(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let mut number = 1;
    loop {
        let path = folder.join(if number == 1 {
            format!("{name}.png")
        } else {
            format!("{name} ({number}).png")
        });
        match File::create_new(&path) {
            Ok(mut file) => {
                return match file.write_all(bytes) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        let _ = std::fs::remove_file(&path);
                        Err(error)
                    }
                };
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Save, copy and tell. The copy outlives this process in one of its own,
/// which [`serve`]s it.
pub fn finish(kept: &Kept) -> Result<()> {
    let png = kept.png()?;
    let saved = kept.save.then(|| {
        let name = canopa_i18n::chrono::Local::now().format("Screenshot from %Y-%m-%d %H-%M-%S");
        Ok::<_, anyhow::Error>(save(&folder()?, &name.to_string(), &png)?)
    });
    let copied = hand_over(&png);
    match (saved, copied) {
        (Some(Ok(path)), copied) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            notify(&fl!("screenshot-saved"), &name, Some(&path));
            copied
        }
        (Some(Err(error)), Ok(())) => {
            eprintln!("canopa-screenshot: not saved: {error:#}");
            let error = error.to_string();
            let body = fl!("screenshot-not-saved-copied", error = error);
            notify(&fl!("screenshot-not-saved"), &body, None);
            Ok(())
        }
        (Some(Err(error)), Err(_)) => Err(error),
        (None, copied) => copied,
    }
}

/// Start the process that serves the clipboard and wait until it does.
fn hand_over(png: &[u8]) -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // It outlives a terminal's Ctrl+C.
        .process_group(0)
        .spawn()?;
    child.stdin.take().context("piped")?.write_all(png)?;
    let mut answer = String::new();
    child
        .stdout
        .take()
        .context("piped")?
        .read_to_string(&mut answer)?;
    ensure!(answer == COPIED, "the clipboard did not take the image");
    Ok(())
}

/// What the serving process says once the image is on the clipboard.
const COPIED: &str = "copied";

/// Offer the image on standard input until another program takes the clipboard.
pub fn serve() -> Result<()> {
    let mut png = Vec::new();
    io::stdin().read_to_end(&mut png)?;
    runtime()?.block_on(async {
        let clipboard = Clipboard::start(Options::new("screenshot-clipboard"))?;
        let mut changes = clipboard.changes();
        let ready = changes.wait_for(|state| state.ready || state.error.is_some());
        let state = tokio::time::timeout(canopa_clipboard::DEADLINE, ready).await??;
        if let Some(error) = state.error.clone() {
            return Err(error.into());
        }
        drop(state);
        let payload = Payload::default().with("image/png", png);
        clipboard.publish(Source::Payload(payload))?.await??;
        // Closing it tells the other process to go on.
        let mut answer = File::from(rustix::stdio::stdout().as_fd().try_clone_to_owned()?);
        rustix::stdio::dup2_stdout(File::open("/dev/null")?)?;
        answer.write_all(COPIED.as_bytes())?;
        drop(answer);
        // The first reading may be older than the copy.
        changes.wait_for(|state| state.owner.is_some()).await?;
        changes.wait_for(|state| state.owner.is_none()).await?;
        Ok(())
    })
}

fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// Best effort: a desktop without notifications still has its screenshot.
pub fn notify(title: &str, body: &str, image: Option<&Path>) {
    let mut hints = HashMap::from([("desktop-entry", Value::from("org.canopa.Screenshot"))]);
    if let Some(path) = image.and_then(Path::to_str) {
        hints.insert("image-path", path.into());
    }
    let send = async {
        zbus::Connection::session()
            .await?
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    fl!("screenshot-title"),
                    0u32,
                    "",
                    title,
                    body,
                    Vec::<&str>::new(),
                    hints,
                    -1i32,
                ),
            )
            .await
    };
    if let Ok(runtime) = runtime() {
        let _ =
            runtime.block_on(async { tokio::time::timeout(Duration::from_secs(3), send).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Drawing, Shape, tests::screen};
    use iced::Point;
    use image::Rgba;

    const RED: Color = Color::from_rgb8(255, 0, 0);
    const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);
    const WHITE: Rgba<u8> = Rgba([255; 4]);

    fn kept(shapes: Vec<Shape>, area: Rectangle) -> Kept {
        let mut screen = screen(2);
        // As the editor does before it adds a pixelated area.
        let mut editor = crate::edit::Editor::new(vec![screen]);
        editor.choose(crate::edit::Tool::Pixelate);
        editor.press(0, Point::ORIGIN);
        editor.release();
        screen = editor.screens.remove(0);
        screen.drawings = shapes
            .into_iter()
            .map(|shape| Drawing { shape, color: RED })
            .collect();
        Kept {
            screen,
            area,
            save: false,
            font: Font::DEFAULT,
        }
    }

    fn area(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    #[test]
    fn the_image_has_the_selected_pixels_and_what_was_drawn() {
        let selected = area(80.0, 10.0, 60.0, 40.0);
        let plain = kept(vec![], selected).compose();
        assert_eq!(plain.dimensions(), (120, 80));
        assert_eq!(
            (plain.get_pixel(39, 5), plain.get_pixel(40, 5)),
            (&BLACK, &WHITE)
        );

        let line = Shape::Marker(Point::new(0.0, 30.0), Point::new(200.0, 30.0));
        let marked = kept(vec![line], selected).compose();
        assert_eq!(marked.get_pixel(39, 5), &BLACK, "away from the line");
        let [r, g, b, a] = marked.get_pixel(10, 40).0;
        assert!(
            (98..=106).contains(&r) && (g, b, a) == (0, 0, 255),
            "{r} {g} {b} {a}"
        );
        let [r, g, b, _] = marked.get_pixel(100, 40).0;
        assert!(
            r >= 254 && (149..=157).contains(&g) && g == b,
            "{r} {g} {b}"
        );
    }

    #[test]
    fn later_shapes_cover_earlier_ones() {
        let hidden = area(85.0, 10.0, 30.0, 40.0);
        let bar = Shape::Marker(Point::new(0.0, 30.0), Point::new(200.0, 30.0));
        let all = area(0.0, 0.0, 200.0, 100.0);
        let covered = kept(vec![bar.clone(), Shape::Pixelate(hidden)], all).compose();
        // The block across the edge is one grey, over the marker.
        let block = covered.get_pixel(200, 60);
        assert_eq!(block, covered.get_pixel(199, 60));
        assert!(
            block[0] == block[1] && (1..255).contains(&block[0]),
            "{block:?}"
        );
        assert_eq!(covered.get_pixel(168, 25), &BLACK, "beside the area");
        let over = kept(vec![Shape::Pixelate(hidden), bar], all).compose();
        assert_ne!(over.get_pixel(200, 60)[0], over.get_pixel(200, 60)[1]);
    }

    #[test]
    fn text_is_drawn_where_it_was_typed() {
        let text = Shape::Text(Point::new(20.0, 30.0), "Here".into());
        let image = kept(vec![text], area(0.0, 0.0, 100.0, 100.0)).compose();
        let red: Vec<_> = image
            .enumerate_pixels()
            .filter(|(.., pixel)| pixel[0] > 200)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!red.is_empty());
        assert!(
            red.iter()
                .all(|(x, y)| (38..180).contains(x) && (58..128).contains(y))
        );
    }

    #[test]
    fn a_file_is_never_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("Pictures/Screenshots");
        let first = save(&folder, "Shot", b"one").unwrap();
        let second = save(&folder, "Shot", b"two").unwrap();
        assert_eq!(second.file_name().unwrap(), "Shot (2).png");
        assert_eq!(std::fs::read(first).unwrap(), b"one");
    }
}
