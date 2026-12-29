//! The installed icon and cursor themes, with a few of their drawings, and the
//! icon theme chosen for the desktop.
//!
//! GTK's `settings.ini` names the icon theme (`canopa_file::icon_theme`), so
//! choosing one writes it there. The cursor theme is Niri's and is part of
//! [`crate::input::Input`].
use crate::storage::Snapshot;
use anyhow::{Context, Result, ensure};
use canopa_assets::{
    DecoderAllocation, FileAccess, Formats, Raster, RasterBatch, RasterBudget, RasterPolicy,
    icons::{IconFormats, IconLookup, LookupOptions, search_roots},
    svg,
};
use canopa_file::icon_theme;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// Entries read from one theme directory, and themes listed, at most.
const MAX_ENTRIES: usize = 1024;
const MAX_THEMES: usize = 64;
const MAX_INDEX_BYTES: usize = 256 * 1024;
/// The size icons are looked up at, and their pixels for sharp scaled displays.
const ICON_SIZE: u16 = 32;
const ICON_PIXELS: u32 = 64;
/// The size a cursor is read at.
const CURSOR_PIXELS: u32 = 48;

/// What a theme's tile draws: a folder, a document and a picture.
const SAMPLES: [&[&str]; 3] = [
    &["folder"],
    &["text-x-generic"],
    &["image-x-generic", "image-png"],
];

#[derive(Clone, Debug)]
pub struct Theme {
    /// The directory name, which settings refer to.
    pub id: String,
    /// The theme's own name for people.
    pub name: String,
    pub samples: Vec<Raster>,
}

#[derive(Clone, Debug, Default)]
pub struct Themes {
    pub icons: Vec<Theme>,
    pub cursors: Vec<Theme>,
    /// The cursor drawn while no theme is chosen.
    pub default_cursor: Option<Raster>,
}

/// Read the installed themes. This reads and decodes files: call it on a worker.
pub fn installed(foreground: [u8; 3]) -> Themes {
    let roots = search_roots();
    let directories = directories(&roots);
    let current = icon_theme();
    let mut icons = Vec::new();
    let mut cursors = Vec::new();
    for (id, paths) in &directories {
        let index = paths
            .iter()
            .find_map(|path| {
                canopa_file::read_bounded(&path.join("index.theme"), MAX_INDEX_BYTES).ok()
            })
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|text| Index::parse(&text))
            .unwrap_or_default();
        let name = index.name.clone().unwrap_or_else(|| id.clone());
        // Adwaita hides itself although it is GTK's own theme.
        let offered = !index.hidden || id == "Adwaita" || current.as_ref() == Some(id);
        if icons.len() < MAX_THEMES && index.directories && offered && id != "hicolor" {
            let samples = icon_samples(&roots, id, foreground);
            if !samples.is_empty() {
                icons.push(Theme {
                    id: id.clone(),
                    name: name.clone(),
                    samples,
                });
            }
        }
        if cursors.len() < MAX_THEMES
            && id != "default"
            && paths.iter().any(|path| path.join("cursors").is_dir())
            && let Some(sample) = cursor_sample(id)
        {
            cursors.push(Theme {
                id: id.clone(),
                name,
                samples: vec![sample],
            });
        }
    }
    let by_name = |theme: &Theme| theme.name.to_lowercase();
    icons.sort_by_key(by_name);
    cursors.sort_by_key(by_name);
    Themes {
        icons,
        cursors,
        default_cursor: cursor_sample("default"),
    }
}

/// The theme directories of `roots` by name, each in the order of the roots.
fn directories(roots: &[PathBuf]) -> BTreeMap<String, Vec<PathBuf>> {
    let mut found = BTreeMap::<String, Vec<PathBuf>>::new();
    for root in roots.iter().filter(|root| !root.ends_with("pixmaps")) {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.take(MAX_ENTRIES).flatten() {
            if let Ok(name) = entry.file_name().into_string()
                && icon_theme::valid_theme_name(&name)
                && entry.path().is_dir()
            {
                found.entry(name).or_default().push(entry.path());
            }
        }
    }
    found
}

/// The parts of an `index.theme` a list of themes needs.
#[derive(Debug, Default, PartialEq)]
struct Index {
    name: Option<String>,
    /// It holds icons, not only a cursor or a reference to another theme.
    directories: bool,
    hidden: bool,
}

impl Index {
    fn parse(text: &str) -> Self {
        let mut index = Self::default();
        let header = text
            .lines()
            .map(str::trim)
            .skip_while(|line| *line != "[Icon Theme]")
            .skip(1)
            .take_while(|line| !line.starts_with('['));
        for (key, value) in header.filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "Name" if !value.is_empty() => index.name = Some(value.to_owned()),
                "Directories" => index.directories = !value.is_empty(),
                "Hidden" => index.hidden = value.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        index
    }
}

/// The theme's drawings of [`SAMPLES`]; none when it draws no folder.
fn icon_samples(roots: &[PathBuf], theme: &str, foreground: [u8; 3]) -> Vec<Raster> {
    const BYTES: usize = 1024 * 1024;
    let mut lookup = IconLookup::new(
        roots,
        LookupOptions {
            theme,
            scale: 2,
            formats: IconFormats::PngSvgXpm,
            allow_unindexed_hicolor: false,
        },
        &|| false,
    );
    let mut rasters = RasterBatch::new(
        RasterPolicy {
            max_encoded_bytes: BYTES,
            max_dimension: 1024,
            max_pixels: 1024 * 1024,
            decoder_allocation: DecoderAllocation::IncludingOutput(8 * 1024 * 1024),
            formats: Formats::EnabledRasterCodecs,
            file_access: FileAccess::Follow,
            apply_orientation: false,
            thumbnail: Some(ICON_PIXELS),
        },
        RasterBudget {
            file_attempts: SAMPLES.len(),
            encoded_bytes: 2 * BYTES,
            pixel_bytes: 16 * 1024 * 1024,
        },
        &|| false,
    );
    let vector = svg::Policy {
        max_encoded_bytes: BYTES,
        max_dimension: 1024,
        max_pixels: 1024 * 1024,
        output_side: ICON_PIXELS,
        foreground,
    };
    let mut samples = Vec::new();
    for names in SAMPLES {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        let sample = lookup
            .resolve(&names, ICON_SIZE)
            .and_then(|path| rasters.load_image_or_svg(&path, &vector));
        match sample {
            Some(sample) => samples.push(sample),
            None if samples.is_empty() => return samples,
            None => {}
        }
    }
    samples
}

/// The theme's ordinary pointer.
fn cursor_sample(theme: &str) -> Option<Raster> {
    let theme = xcursor::CursorTheme::load(theme);
    let path = ["default", "left_ptr"]
        .iter()
        .find_map(|name| theme.load_icon(name))?;
    let bytes = canopa_file::read_bounded(&path, 8 * 1024 * 1024).ok()?;
    let image = xcursor::parser::parse_xcursor(&bytes)?
        .into_iter()
        .filter(|image| image.width.max(image.height) <= 256)
        .min_by_key(|image| image.size.abs_diff(CURSOR_PIXELS))?;
    Some(
        Raster {
            width: image.width,
            height: image.height,
            // The file holds little-endian premultiplied ARGB.
            pixels: image
                .pixels_rgba
                .chunks_exact(4)
                .flat_map(|pixel| {
                    let straight = |value: u8| match pixel[3] {
                        0 => 0,
                        alpha => (u16::from(value) * 255 / u16::from(alpha)).min(255) as u8,
                    };
                    [
                        straight(pixel[2]),
                        straight(pixel[1]),
                        straight(pixel[0]),
                        pixel[3],
                    ]
                })
                .collect(),
        }
        .trimmed(),
    )
}

/// The icon theme in use, if GTK's settings name one.
pub fn icon_theme() -> Option<String> {
    icon_theme::theme_from_files(&icon_theme::settings_files())
}

/// Name `theme` in GTK 3's and GTK 4's settings, keeping their other lines.
/// Canopa's applications follow the file; the session passes the choice on to
/// GTK applications that run.
pub fn set_icon_theme(theme: &str) -> Result<()> {
    // The person's own files are the first ones.
    let home = canopa_config::config_home()?;
    set_icon_theme_in(&home, theme)
}

fn set_icon_theme_in(config_home: &Path, theme: &str) -> Result<()> {
    ensure!(
        icon_theme::valid_theme_name(theme),
        "invalid icon theme name"
    );
    // Read both before writing one, so a file that can't be edited changes nothing.
    let sources = ["gtk-3.0", "gtk-4.0"]
        .iter()
        .map(|toolkit| Snapshot::load(config_home.join(toolkit).join("settings.ini")))
        .collect::<Result<Vec<_>>>()?;
    for source in sources {
        let text = with_setting(&source.text, "gtk-icon-theme-name", theme);
        if text != source.text {
            source
                .save(&text, |_| Ok(()))
                .with_context(|| source.path.display().to_string())?;
        }
    }
    Ok(())
}

/// `text` with `key` set in its `[Settings]` group; other lines stay as they are.
fn with_setting(text: &str, key: &str, value: &str) -> String {
    const GROUP: &str = "[Settings]";
    let line = format!("{key}={value}\n");
    let mut result = String::with_capacity(text.len() + line.len());
    let mut inside = false;
    let mut written = false;
    // Where the setting goes when the group doesn't have it yet.
    let mut start = None;
    for source in text.split_inclusive('\n') {
        let content = source.trim();
        if content.starts_with('[') {
            inside = content == GROUP;
        }
        if inside
            && content
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key)
        {
            if !std::mem::replace(&mut written, true) {
                result.push_str(&line);
            }
            continue;
        }
        result.push_str(source);
        if content == GROUP && start.is_none() {
            if !source.ends_with('\n') {
                result.push('\n');
            }
            start = Some(result.len());
        }
    }
    match start {
        _ if written => {}
        Some(start) => result.insert_str(start, &line),
        None => {
            if !result.is_empty() && !result.ends_with('\n') {
                result.push('\n');
            }
            result.push_str(&format!("{GROUP}\n{line}"));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_replaces_its_line_and_keeps_the_others() {
        let set = |text: &str| with_setting(text, "gtk-icon-theme-name", "Papirus");
        assert_eq!(set(""), "[Settings]\ngtk-icon-theme-name=Papirus\n");
        assert_eq!(
            set(
                "# mine\n[Settings]\ngtk-theme-name=Arc\ngtk-icon-theme-name = Old\n[Other]\ngtk-icon-theme-name=kept\n"
            ),
            "# mine\n[Settings]\ngtk-theme-name=Arc\ngtk-icon-theme-name=Papirus\n[Other]\ngtk-icon-theme-name=kept\n"
        );
        assert_eq!(
            set("[Settings]\n#gtk-icon-theme-name=Off"),
            "[Settings]\ngtk-icon-theme-name=Papirus\n#gtk-icon-theme-name=Off"
        );
        assert_eq!(
            set("[Other]\na=1"),
            "[Other]\na=1\n[Settings]\ngtk-icon-theme-name=Papirus\n"
        );
    }

    #[test]
    fn choosing_an_icon_theme_writes_both_gtk_files_or_neither() {
        let root = tempfile::tempdir().unwrap();
        let file = |toolkit: &str| root.path().join(toolkit).join("settings.ini");
        set_icon_theme_in(root.path(), "Papirus").unwrap();
        for toolkit in ["gtk-3.0", "gtk-4.0"] {
            assert_eq!(
                icon_theme::theme_from_files(&[file(toolkit)]).as_deref(),
                Some("Papirus")
            );
        }
        // A link belongs to a dotfile manager.
        std::fs::remove_file(file("gtk-4.0")).unwrap();
        std::os::unix::fs::symlink("elsewhere", file("gtk-4.0")).unwrap();
        assert!(set_icon_theme_in(root.path(), "Adwaita").is_err());
        assert_eq!(
            icon_theme::theme_from_files(&[file("gtk-3.0")]).as_deref(),
            Some("Papirus")
        );
        assert!(set_icon_theme_in(root.path(), "../x").is_err());
    }

    #[test]
    fn an_index_tells_icon_themes_from_references_and_hidden_ones() {
        let index = Index::parse(
            "[Icon Theme]\nName=Papirus Dark\nName[fr]=Autre\nDirectories=a,b\n\n[a]\nHidden=true\n",
        );
        assert_eq!(index.name.as_deref(), Some("Papirus Dark"));
        assert!(index.directories && !index.hidden);
        assert!(!Index::parse("[Icon Theme]\nInherits=Adwaita\n").directories);
        assert!(Index::parse("[Icon Theme]\nHidden=true\n").hidden);
    }
}
