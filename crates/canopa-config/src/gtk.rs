//! GTK's interface settings (`org.gnome.desktop.interface`), derived from
//! Canopa's own sources. The Settings portal serves them to sandboxed
//! applications and the session writes them to GSettings for the others, so
//! both agree. A key without a Canopa source is left out, never guessed.
use canopa_file::icon_theme;
use canopa_theme::{Appearance, ColorScheme};
use std::path::PathBuf;

pub const SCHEMA: &str = "org.gnome.desktop.interface";

/// The files that complete the shared appearance. The default reads none.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    /// GTK's `settings.ini` files, highest precedence first.
    settings: Vec<PathBuf>,
    /// The session's compositor input include, which holds the cursor's theme
    /// and size.
    input: Option<PathBuf>,
}

impl Sources {
    pub fn discover() -> Self {
        Self {
            settings: icon_theme::settings_files(),
            input: crate::config_home()
                .ok()
                .map(|home| home.join("canopa/niri-input.kdl")),
        }
    }

    /// The files to watch for changes.
    pub fn files(&self) -> impl Iterator<Item = &PathBuf> {
        self.settings.iter().chain(&self.input)
    }

    /// The cursor theme and size the compositor draws.
    fn cursor(&self) -> (Option<String>, Option<i32>) {
        let read = || {
            let text = crate::read(self.input.as_deref()?).ok()?;
            let document = crate::parse_kdl(&text).ok()?;
            document.get("cursor")?.children().cloned()
        };
        let Some(cursor) = read() else {
            return (None, None);
        };
        let value = |name| cursor.get(name).and_then(|node| node.get(0));
        let theme = value("xcursor-theme").and_then(|theme| theme.as_string());
        let size = value("xcursor-size").and_then(|size| size.as_integer());
        (
            theme.filter(|name| valid_name(name)).map(str::to_owned),
            size.and_then(|size| size.try_into().ok())
                .filter(|size| *size > 0),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Integer(i32),
}

/// The settings by key, in a stable order.
pub fn interface(appearance: &Appearance, sources: &Sources) -> Vec<(&'static str, Value)> {
    let dark = appearance.color_scheme == ColorScheme::Dark;
    let setting = |key| icon_theme::setting_from_files(&sources.settings, key, valid_name);
    let typography = &appearance.customization.typography;
    // GTK sizes fonts in points at 96 dpi.
    let points = typography.body_size.px() * 0.75;
    let text = |value: &str| Value::Text(value.into());
    let (cursor_theme, cursor_size) = sources.cursor();
    [
        (
            "color-scheme",
            Some(text(if dark { "prefer-dark" } else { "default" })),
        ),
        (
            "gtk-theme",
            Some(setting("gtk-theme-name").map_or_else(
                || text(if dark { "Adwaita-dark" } else { "Adwaita" }),
                Value::Text,
            )),
        ),
        (
            "icon-theme",
            icon_theme::theme_from_files(&sources.settings).map(Value::Text),
        ),
        (
            "font-name",
            typography
                .family
                .first()
                .map(|family| Value::Text(format!("{family} {points}"))),
        ),
        (
            "monospace-font-name",
            typography
                .monospace
                .as_ref()
                .map(|family| Value::Text(format!("{family} {points}"))),
        ),
        (
            "cursor-theme",
            cursor_theme
                .or_else(|| setting("gtk-cursor-theme-name"))
                .map(Value::Text),
        ),
        (
            "cursor-size",
            cursor_size
                .or_else(|| {
                    icon_theme::setting_from_files(
                        &sources.settings,
                        "gtk-cursor-theme-size",
                        |size| size.parse().is_ok_and(|size: i32| size > 0),
                    )?
                    .parse()
                    .ok()
                })
                .map(Value::Integer),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key, value?)))
    .collect()
}

/// Theme names may hold spaces but name one directory.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !matches!(name, "." | "..")
        && !name.contains(|c: char| c.is_control() || c == '/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(values: &[(&'static str, Value)], key: &str) -> Option<Value> {
        values
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, value)| value.clone())
    }
    fn text(value: &str) -> Option<Value> {
        Some(Value::Text(value.into()))
    }

    #[test]
    fn appearance_alone_sets_only_what_it_owns() {
        let values = interface(&Appearance::default(), &Sources::default());
        assert_eq!(get(&values, "color-scheme"), text("prefer-dark"));
        assert_eq!(get(&values, "gtk-theme"), text("Adwaita-dark"));
        assert_eq!(get(&values, "font-name"), text("Inter 10.5"));
        assert_eq!(values.len(), 3);
        let light = Appearance {
            color_scheme: ColorScheme::Light,
            ..Default::default()
        };
        let values = interface(&light, &Sources::default());
        assert_eq!(get(&values, "color-scheme"), text("default"));
        assert_eq!(get(&values, "gtk-theme"), text("Adwaita"));
    }

    #[test]
    fn gtk_and_compositor_files_name_themes_and_the_cursor() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("settings.ini");
        let input = root.path().join("niri-input.kdl");
        std::fs::write(
            &settings,
            "[Settings]\ngtk-theme-name=Arc Dark\ngtk-icon-theme-name=Papirus\ngtk-cursor-theme-name=../x\ngtk-cursor-theme-size=32\n",
        )
        .unwrap();
        let sources = Sources {
            settings: vec![settings],
            input: Some(input.clone()),
        };
        let values = interface(&Appearance::default(), &sources);
        assert_eq!(get(&values, "gtk-theme"), text("Arc Dark"));
        assert_eq!(get(&values, "icon-theme"), text("Papirus"));
        assert_eq!(get(&values, "cursor-theme"), None);
        assert_eq!(get(&values, "cursor-size"), Some(Value::Integer(32)));
        // The cursor the compositor draws wins.
        std::fs::write(
            &input,
            "input {}\ncursor {\n    xcursor-theme \"Bibata Ice\"\n    xcursor-size 48\n}\n",
        )
        .unwrap();
        let mut appearance = Appearance::default();
        std::sync::Arc::make_mut(&mut appearance.customization)
            .typography
            .monospace = Some("Hack".into());
        let values = interface(&appearance, &sources);
        assert_eq!(get(&values, "cursor-theme"), text("Bibata Ice"));
        assert_eq!(get(&values, "monospace-font-name"), text("Hack 10.5"));
        assert_eq!(get(&values, "cursor-size"), Some(Value::Integer(48)));
    }
}
