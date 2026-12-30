//! The pictures the picker offers: where they are found, their thumbnails and
//! the copies it keeps of pictures added from elsewhere.
use crate::{
    background::{self, Fit},
    ipc,
    settings::{Background, Settings},
};
use anyhow::{Context, Result};
use canopa_assets::thumbnails::{Cache, Flavor, Lookup, Source, encode};
use iced::widget::image::Handle;
use image::RgbaImage;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The folders searched when no picture is named: the person's wallpapers
/// and pictures (the XDG pictures folder when it is set), then the
/// wallpapers installed for everyone.
pub(super) fn default_folders(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let absolute =
        |value: std::ffi::OsString| Some(PathBuf::from(value)).filter(|p| p.is_absolute());
    let mut folders = Vec::new();
    if let Some(home) = var("HOME").and_then(absolute) {
        let config = var("XDG_CONFIG_HOME")
            .and_then(absolute)
            .unwrap_or_else(|| home.join(".config"));
        // A pictures folder set to the home folder itself would scan everything.
        let pictures = canopa_file::user_dirs::load(&home, &config)
            .remove("PICTURES")
            .filter(|path| *path != home)
            .unwrap_or_else(|| home.join("Pictures"));
        folders.push(pictures.join("Wallpapers"));
        folders.push(pictures);
        let data = var("XDG_DATA_HOME")
            .and_then(absolute)
            .unwrap_or_else(|| home.join(".local/share"));
        folders.push(data.join("backgrounds"));
        folders.push(data.join("wallpapers"));
    }
    let shared = var("XDG_DATA_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for directory in std::env::split_paths(&shared)
        .filter(|p| p.is_absolute())
        .take(8)
    {
        folders.push(directory.join("backgrounds"));
        folders.push(directory.join("wallpapers"));
    }
    folders.dedup();
    folders
}
/// Pictures among `inputs`: files as named, and JPEG or PNG images in the
/// folders and two levels of their subfolders, skipping hidden ones. Each input
/// has its own limits, so a large one leaves room for the others. Each comes
/// with when it last changed.
pub(super) fn scan(inputs: &[PathBuf]) -> HashMap<PathBuf, SystemTime> {
    let mut paths = Vec::new();
    let image = |path: &std::path::Path| {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
    };
    for input in inputs.iter().take(256) {
        if input.is_file() {
            paths.extend(std::path::absolute(input));
            continue;
        }
        let mut budget = 4096usize;
        let mut found = Vec::new();
        let mut folders = vec![(input.clone(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries {
                if budget == 0 {
                    break;
                }
                budget -= 1;
                let Ok(entry) = entry else {
                    continue;
                };
                let path = entry.path();
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() && !hidden && depth < 2 {
                    folders.push((path, depth + 1));
                } else if !hidden && path.is_file() && image(&path) {
                    found.extend(std::path::absolute(path));
                }
            }
        }
        found.sort();
        found.truncate(512);
        paths.append(&mut found);
    }
    paths
        .into_iter()
        .map(|path| {
            let modified = std::fs::metadata(&path).and_then(|file| file.modified());
            (path, modified.unwrap_or(SystemTime::UNIX_EPOCH))
        })
        .collect()
}

/// The name of a picture as a person would write it.
pub(super) fn title(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace(['_', '-'], " ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn handle(image: RgbaImage) -> Handle {
    let (width, height) = image.dimensions();
    Handle::from_rgba(width, height, image.into_raw())
}

/// This application's failure records in the shared thumbnail cache.
const APPLICATION: &str = concat!("canopa-wallpaper-", env!("CARGO_PKG_VERSION"));
const SIDE: u32 = 512;

/// The thumbnail the desktop's shared cache has of a picture.
pub(super) fn cached(path: &Path) -> Option<Handle> {
    let (cache, source) = Cache::user().zip(Source::of(path))?;
    match cache.lookup(Flavor::XLarge, &source, APPLICATION) {
        Lookup::Found(_, png) => decode(&png),
        _ => None,
    }
}
fn decode(png: &[u8]) -> Option<Handle> {
    let image = image::load_from_memory(png).ok()?;
    shrink(&image.into_rgba8()).map(handle)
}

/// The thumbnail of a picture, from the desktop's shared cache when it has a
/// current one, or made and stored there. `None` when it cannot be read.
pub(super) fn thumbnail(path: &Path) -> Option<Handle> {
    let cache = Cache::user().zip(Source::of(path));
    if let Some((cache, source)) = &cache {
        match cache.lookup(Flavor::XLarge, source, APPLICATION) {
            Lookup::Found(_, png) => {
                if let Some(image) = decode(&png) {
                    return Some(image);
                }
            }
            Lookup::Failed => return None,
            Lookup::Missing => {}
        }
    }
    let made = background::load(path).ok().and_then(|image| shrink(&image));
    if let Some((cache, source)) = &cache {
        // The cache is a convenience: the picker works without it.
        let _ = match &made {
            Some(image) => encode(
                image.width(),
                image.height(),
                image,
                source,
                None,
                APPLICATION,
            )
            .map(|png| cache.store(Flavor::XLarge, source, &png).map(drop)),
            None => Some(cache.record_failure(APPLICATION, source)),
        };
    }
    made.map(handle)
}

/// A picture no larger than a thumbnail, in its own proportions.
fn shrink(image: &RgbaImage) -> Option<RgbaImage> {
    let (width, height) = image.dimensions();
    let longest = width.max(height);
    if longest <= SIDE {
        return Some(image.clone());
    }
    let side = |value: u32| (value * SIDE / longest).max(1);
    background::scale(image, (0, 0, width, height), side(width), side(height)).ok()
}

/// What displays with no picture show: Canopa's own wallpaper or a color.
pub(super) fn default_thumbnail(settings: &Settings) -> Option<Handle> {
    background::wallpaper_source(None, settings)
        .ok()
        .flatten()
        .and_then(|image| shrink(&image))
        .map(handle)
}

/// A display's wallpaper exactly as the daemon draws it, at preview size.
#[derive(Clone, Debug)]
pub(super) struct Preview {
    pub output: String,
    pub background: Background,
    pub image: Handle,
    /// The picture's own size.
    pub picture: Option<(u32, u32)>,
}

/// Longest side of a preview: twice what the window draws, for sharp previews
/// on scaled displays.
const PREVIEW: u32 = 960;

pub(super) fn previews(settings: &Settings, outputs: &[ipc::Output]) -> Vec<Preview> {
    let mut decoded: Option<(Option<PathBuf>, Option<RgbaImage>)> = None;
    let mut previews = Vec::new();
    for output in outputs {
        let bg = &output.background;
        if decoded.as_ref().is_none_or(|(path, _)| *path != bg.image) {
            let Ok(source) = background::wallpaper_source(bg.image.as_deref(), settings) else {
                continue;
            };
            decoded = Some((bg.image.clone(), source));
        }
        let source = decoded.as_ref().and_then(|(_, source)| source.as_ref());
        if let Ok(image) = preview(source, bg.fit, settings.color, output) {
            previews.push(Preview {
                output: output.name.clone(),
                background: bg.clone(),
                image,
                picture: source.map(RgbaImage::dimensions),
            });
        }
    }
    previews
}

fn preview(
    source: Option<&RgbaImage>,
    fit: Fit,
    color: canopa_theme::Rgb,
    output: &ipc::Output,
) -> Result<Handle> {
    let (width, height) = (output.width * output.scale, output.height * output.scale);
    let ratio = f64::from(PREVIEW) / f64::from(width.max(height));
    let side = |value: u32| (f64::from(value) * ratio).round().max(1.) as u32;
    // A centered picture is shown at its own size, so only the full-size
    // rendering says how much of the display it covers.
    let image = if fit == Fit::Center {
        let full = background::render_source(source, fit, color, width, height)?;
        background::scale_opaque(&full, side(width), side(height))?
    } else {
        background::render_source(source, fit, color, side(width), side(height))?
    };
    Ok(handle(image::DynamicImage::ImageRgb8(image).into_rgba8()))
}

#[derive(Clone, Debug, Default)]
pub(super) struct Added {
    pub pictures: Vec<PathBuf>,
    /// At least one file could not be shown or copied.
    pub failed: bool,
}

/// Keep a copy of pictures chosen elsewhere with the person's wallpapers.
/// Files already in one of the searched folders stay where they are.
pub(super) fn add(files: Vec<PathBuf>, known: &[PathBuf]) -> Result<Added> {
    let folder = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
        .context("no home folder")?
        .join("backgrounds");
    let mut added = Added::default();
    for file in files {
        if known.contains(&file) {
            added.pictures.push(file);
            continue;
        }
        // Only pictures a wallpaper can show are worth keeping.
        match background::load(&file).and_then(|_| copy_into(&file, &folder)) {
            Ok(copy) => added.pictures.push(copy),
            Err(_) => added.failed = true,
        }
    }
    Ok(added)
}

fn copy_into(file: &Path, folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    for number in 1..1000 {
        let name = if number == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{number}.{extension}")
        };
        let target = folder.join(name);
        match std::fs::File::create_new(&target) {
            Ok(mut copy) => {
                let copied = std::fs::File::open(file)
                    .and_then(|mut source| std::io::copy(&mut source, &mut copy));
                if let Err(error) = copied {
                    let _ = std::fs::remove_file(&target);
                    return Err(error.into());
                }
                return Ok(target);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::read(&target)? == std::fs::read(file)? {
                    return Ok(target);
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    anyhow::bail!("too many pictures have this name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn pictures_are_found_in_the_xdg_folder_its_subfolders_and_the_system_wallpapers() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let pictures = home.join("Documents/Pictures");
        std::fs::create_dir_all(pictures.join("Holidays/2026")).unwrap();
        std::fs::create_dir_all(pictures.join(".cache")).unwrap();
        std::fs::create_dir_all(home.join(".config")).unwrap();
        std::fs::write(
            home.join(".config/user-dirs.dirs"),
            "XDG_DESKTOP_DIR=\"$HOME/\"\nXDG_PICTURES_DIR=\"$HOME/Documents/Pictures\"\n",
        )
        .unwrap();
        let shared = root.path().join("share");
        std::fs::create_dir_all(shared.join("backgrounds/vendor")).unwrap();
        for file in [
            pictures.join("Holidays/2026/beach.JPG"),
            pictures.join(".cache/thumb.png"),
            pictures.join("notes.txt"),
            shared.join("backgrounds/vendor/blue.png"),
        ] {
            std::fs::write(file, b"").unwrap();
        }
        let vars = |name: &str| match name {
            "HOME" => Some(home.clone().into_os_string()),
            "XDG_DATA_DIRS" => Some(shared.clone().into_os_string()),
            _ => None,
        };
        let folders = default_folders(&vars);
        assert_eq!(folders[0], pictures.join("Wallpapers"));
        assert_eq!(folders[1], pictures);
        assert_eq!(
            scan(&folders).into_keys().collect::<BTreeSet<_>>(),
            BTreeSet::from([
                pictures.join("Holidays/2026/beach.JPG"),
                shared.join("backgrounds/vendor/blue.png"),
            ])
        );
        // A large folder leaves room for the others.
        for index in 0..600 {
            std::fs::write(pictures.join(format!("{index}.jpg")), b"").unwrap();
        }
        assert!(scan(&folders).contains_key(&shared.join("backgrounds/vendor/blue.png")));
        // The home folder itself is never searched as the pictures folder.
        std::fs::write(
            home.join(".config/user-dirs.dirs"),
            "XDG_PICTURES_DIR=\"$HOME/\"\n",
        )
        .unwrap();
        assert_eq!(default_folders(&vars)[1], home.join("Pictures"));
    }
    #[test]
    fn added_pictures_are_copied_once_and_never_replace_another() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("backgrounds");
        let (first, second) = (root.path().join("a/sea.png"), root.path().join("b/sea.png"));
        for (path, red) in [(&first, 10), (&second, 20)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            RgbaImage::from_pixel(4, 4, image::Rgba([red, 0, 0, 255]))
                .save(path)
                .unwrap();
        }
        assert_eq!(copy_into(&first, &folder).unwrap(), folder.join("sea.png"));
        assert_eq!(copy_into(&first, &folder).unwrap(), folder.join("sea.png"));
        assert_eq!(
            copy_into(&second, &folder).unwrap(),
            folder.join("sea-2.png")
        );
        assert_eq!(title(&folder.join("sea-2.png")), "sea 2");
    }
}
