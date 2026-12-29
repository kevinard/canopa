use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub layouts: String,
    pub variants: String,
    pub options: String,
    pub repeat_delay: u16,
    pub repeat_rate: u8,
    pub mouse_speed: f64,
    pub mouse_left_handed: bool,
    pub mouse_natural_scroll: bool,
    pub touchpad_speed: f64,
    pub touchpad_tap: bool,
    pub touchpad_natural_scroll: bool,
    pub touchpad_disable_while_typing: bool,
    /// Leave the power button to logind's system setting instead of Niri's
    /// default (suspend). See the Power page.
    pub power_key_to_logind: bool,
    /// Niri's `cursor { xcursor-size }`; `None` keeps Niri's default (24).
    pub cursor_size: Option<u16>,
    pub sticky_keys: bool,
    /// How long a key must be held to count, in milliseconds.
    pub slow_keys: Option<u16>,
    /// For how long the same key is ignored after its release, in milliseconds.
    pub bounce_keys: Option<u16>,
    /// The magnification at login, in percent.
    pub zoom: u16,
    /// Niri's `cursor { xcursor-theme }`; `None` keeps the system's.
    pub cursor_theme: Option<String>,
}
/// The zoom levels Settings offers, in percent.
pub const ZOOMS: [u16; 5] = [100, 150, 200, 300, 400];
/// The slow and bounce keys delay to start with, in milliseconds.
pub const KEY_DELAY: u16 = 300;
/// The cursor sizes Settings offers, in pixels.
pub const CURSOR_SIZES: [u16; 5] = [24, 32, 48, 64, 96];
impl Default for Input {
    fn default() -> Self {
        Self {
            layouts: "us".into(),
            variants: String::new(),
            options: String::new(),
            repeat_delay: 600,
            repeat_rate: 25,
            mouse_speed: 0.,
            mouse_left_handed: false,
            mouse_natural_scroll: false,
            touchpad_speed: 0.,
            touchpad_tap: true,
            touchpad_natural_scroll: true,
            touchpad_disable_while_typing: true,
            power_key_to_logind: false,
            cursor_size: None,
            sticky_keys: false,
            slow_keys: None,
            bounce_keys: None,
            zoom: 100,
            cursor_theme: None,
        }
    }
}
impl Input {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.layouts.is_empty() && self.layouts.split(',').count() <= 8,
            "{}",
            fl!("settings-error-input-layouts")
        );
        for value in [&self.layouts, &self.variants, &self.options] {
            ensure!(
                value.len() <= 256
                    && value
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_,:-+".contains(&c)),
                "keyboard identifiers contain unsupported characters"
            );
        }
        ensure!(
            (100..=2000).contains(&self.repeat_delay) && (1..=100).contains(&self.repeat_rate),
            "{}",
            fl!("settings-error-input-repeat")
        );
        ensure!(
            self.cursor_size
                .is_none_or(|size| (16..=256).contains(&size)),
            "cursor size is outside its supported range"
        );
        ensure!(
            [self.slow_keys, self.bounce_keys]
                .into_iter()
                .flatten()
                .all(|delay| (1..=5000).contains(&delay)),
            "slow and bounce key delays must be from 1 to 5000 ms"
        );
        ensure!(
            (100..=1000).contains(&self.zoom),
            "zoom is outside its supported range"
        );
        ensure!(
            self.cursor_theme
                .as_deref()
                .is_none_or(canopa_file::icon_theme::valid_theme_name),
            "invalid cursor theme name"
        );
        ensure!(
            (-1.0..=1.0).contains(&self.mouse_speed) && (-1.0..=1.0).contains(&self.touchpad_speed),
            "{}",
            fl!("settings-error-input-speed")
        );
        let context = xkbcommon::xkb::Context::new(xkbcommon::xkb::CONTEXT_NO_FLAGS);
        ensure!(
            xkbcommon::xkb::Keymap::new_from_names(
                &context,
                "",
                "",
                &self.layouts,
                &self.variants,
                (!self.options.is_empty()).then(|| self.options.clone()),
                xkbcommon::xkb::KEYMAP_COMPILE_NO_FLAGS
            )
            .is_some(),
            "keyboard layouts, variants or options could not be compiled"
        );
        Ok(())
    }
    pub fn text(&self) -> Result<String> {
        use crate::storage::quote;
        self.validate()?;
        let flag = |name: &str, enabled: bool| {
            if enabled {
                format!("        {name}\n")
            } else {
                String::new()
            }
        };
        let delay = |name: &str, delay: Option<u16>| {
            delay
                .map(|delay| format!("        {name} {delay}\n"))
                .unwrap_or_default()
        };
        let zoom = if self.zoom == 100 {
            String::new()
        } else {
            format!("zoom {}\n", f64::from(self.zoom) / 100.)
        };
        Ok(format!(
            "// Managed by Canopa Settings.\ninput {{\n{}    keyboard {{\n        xkb {{ layout {}; variant {}; options {}; }}\n        repeat-delay {}\n        repeat-rate {}\n{}{}{}    }}\n    mouse {{\n        accel-speed {}\n{}{}    }}\n    touchpad {{\n        accel-speed {}\n{}{}{}    }}\n}}\n",
            if self.power_key_to_logind {
                "    disable-power-key-handling\n"
            } else {
                ""
            },
            quote(&self.layouts),
            quote(&self.variants),
            quote(&self.options),
            self.repeat_delay,
            self.repeat_rate,
            flag("sticky-keys", self.sticky_keys),
            delay("slow-keys", self.slow_keys),
            delay("bounce-keys", self.bounce_keys),
            self.mouse_speed,
            flag("left-handed", self.mouse_left_handed),
            flag("natural-scroll", self.mouse_natural_scroll),
            self.touchpad_speed,
            flag("tap", self.touchpad_tap),
            flag("natural-scroll", self.touchpad_natural_scroll),
            flag("dwt", self.touchpad_disable_while_typing)
        ) + &self.cursor_text()
            + &zoom)
    }
    /// The `cursor` block, or nothing when neither part is chosen.
    fn cursor_text(&self) -> String {
        let theme = self
            .cursor_theme
            .as_ref()
            .map(|theme| format!("    xcursor-theme {}\n", crate::storage::quote(theme)));
        let size = self
            .cursor_size
            .map(|size| format!("    xcursor-size {size}\n"));
        if theme.is_none() && size.is_none() {
            return String::new();
        }
        format!(
            "cursor {{\n{}{}}}\n",
            theme.unwrap_or_default(),
            size.unwrap_or_default()
        )
    }
    pub fn parse(text: &str) -> Result<Self> {
        let document = kdl::KdlDocument::parse_v1(text)?;
        ensure!(
            document.nodes().len() <= 3
                && document
                    .nodes()
                    .iter()
                    .all(|node| ["input", "cursor", "zoom"].contains(&node.name().value())),
            "custom input includes are read-only; keep additional options in niri-custom.kdl"
        );
        let mut result = Self::default();
        if let Some(cursor) = document.get("cursor") {
            for field in cursor.children().map(|c| c.nodes()).unwrap_or_default() {
                match field.name().value() {
                    "xcursor-size" => {
                        let size = field
                            .get(0)
                            .and_then(|value| value.as_integer())
                            .context("invalid cursor size")?;
                        result.cursor_size = Some(size.try_into()?);
                    }
                    "xcursor-theme" => {
                        let theme = field
                            .get(0)
                            .and_then(|value| value.as_string())
                            .context("invalid cursor theme")?;
                        result.cursor_theme = Some(theme.to_owned());
                    }
                    _ => anyhow::bail!("{}", fl!("settings-error-input-cursor-custom")),
                }
            }
        }
        if let Some(zoom) = document.get("zoom") {
            result.zoom = (number(zoom.get(0))? * 100.).round() as u16;
        }
        let Some(input) = document.get("input").and_then(|n| n.children()) else {
            return Ok(result);
        };
        result.touchpad_tap = false;
        result.touchpad_natural_scroll = false;
        result.touchpad_disable_while_typing = false;
        for section in input.nodes() {
            if section.name().value() == "disable-power-key-handling"
                && section.children().is_none()
            {
                result.power_key_to_logind = boolean(section.get(0))?;
                continue;
            }
            let Some(fields) = section.children() else {
                continue;
            };
            for field in fields.nodes() {
                let value = field.get(0);
                match (section.name().value(), field.name().value()) {
                    ("keyboard", "xkb") => {
                        if let Some(xkb) = field.children() {
                            ensure!(
                                xkb.nodes()
                                    .iter()
                                    .all(|node| ["layout", "variant", "options"]
                                        .contains(&node.name().value())),
                                "custom keyboard rules are read-only; keep them in niri-custom.kdl"
                            );
                            for (name, target) in [
                                ("layout", &mut result.layouts),
                                ("variant", &mut result.variants),
                                ("options", &mut result.options),
                            ] {
                                if let Some(value) = xkb
                                    .get(name)
                                    .and_then(|n| n.get(0))
                                    .and_then(|e| e.as_string())
                                {
                                    *target = value.into();
                                }
                            }
                        }
                    }
                    ("keyboard", "repeat-delay") => {
                        if let Some(value) = value.and_then(|v| v.as_integer()) {
                            result.repeat_delay = value.try_into()?;
                        }
                    }
                    ("keyboard", "repeat-rate") => {
                        if let Some(value) = value.and_then(|v| v.as_integer()) {
                            result.repeat_rate = value.try_into()?;
                        }
                    }
                    ("keyboard", "sticky-keys") => result.sticky_keys = boolean(value)?,
                    ("keyboard", "slow-keys") => result.slow_keys = delay(value)?,
                    ("keyboard", "bounce-keys") => result.bounce_keys = delay(value)?,
                    ("mouse", "accel-speed") => result.mouse_speed = number(value)?,
                    ("touchpad", "accel-speed") => result.touchpad_speed = number(value)?,
                    ("mouse", "left-handed") => result.mouse_left_handed = boolean(value)?,
                    ("mouse", "natural-scroll") => result.mouse_natural_scroll = boolean(value)?,
                    ("touchpad", "tap") => result.touchpad_tap = boolean(value)?,
                    ("touchpad", "natural-scroll") => {
                        result.touchpad_natural_scroll = boolean(value)?
                    }
                    ("touchpad", "dwt") => result.touchpad_disable_while_typing = boolean(value)?,
                    _ => anyhow::bail!("{}", fl!("settings-error-input-custom")),
                }
            }
        }
        result.validate()?;
        Ok(result)
    }
}

pub fn apply(
    paths: &crate::session::Paths,
    source: &crate::storage::Snapshot,
    input: &Input,
) -> Result<crate::storage::Snapshot> {
    ensure!(paths.active(), "{}", fl!("settings-error-input-session"));
    Input::parse(&source.text)?;
    let client = crate::niri::Client::discover()?;
    let saved = source.save(&input.text()?, |path| {
        crate::niri::validate_fragment(paths, "niri-input.kdl", path)
    })?;
    if let Err(error) = client.reload() {
        saved.save(&source.text, |_| Ok(()))?;
        return Err(error.context(fl!("settings-error-input-reload")));
    }
    Ok(saved)
}
/// Change only who handles the power button, keeping the other input
/// settings, and reload Niri. Returns the saved include.
pub fn set_power_key(
    paths: &crate::session::Paths,
    to_logind: bool,
) -> Result<crate::storage::Snapshot> {
    let source = crate::storage::Snapshot::load(paths.input())?;
    let mut input = Input::parse(&source.text)?;
    input.power_key_to_logind = to_logind;
    apply(paths, &source, &input)
}
/// A change to the cursor; `None` returns to the system's.
#[derive(Clone, Debug)]
pub enum Cursor {
    Size(Option<u16>),
    Theme(Option<String>),
}
impl Cursor {
    pub fn apply(self, input: &mut Input) {
        match self {
            Self::Size(size) => input.cursor_size = size,
            Self::Theme(theme) => input.cursor_theme = theme,
        }
    }
}
/// Change only the cursor, keeping the other input settings, and reload Niri,
/// which also passes the cursor to new applications.
pub fn set_cursor(
    paths: &crate::session::Paths,
    cursor: Cursor,
) -> Result<crate::storage::Snapshot> {
    let source = crate::storage::Snapshot::load(paths.input())?;
    let mut input = Input::parse(&source.text)?;
    cursor.apply(&mut input);
    apply(paths, &source, &input)
}
fn boolean(value: Option<&kdl::KdlValue>) -> Result<bool> {
    match value {
        None => Ok(true),
        Some(kdl::KdlValue::Bool(value)) => Ok(*value),
        _ => anyhow::bail!("invalid input flag"),
    }
}
/// A delay in milliseconds; Niri takes 0 as off.
fn delay(value: Option<&kdl::KdlValue>) -> Result<Option<u16>> {
    let delay: u16 = value
        .and_then(|value| value.as_integer())
        .context("invalid key delay")?
        .try_into()?;
    Ok((delay > 0).then_some(delay))
}
fn number(value: Option<&kdl::KdlValue>) -> Result<f64> {
    match value {
        Some(kdl::KdlValue::Float(value)) => Ok(*value),
        Some(kdl::KdlValue::Integer(value)) => Ok(*value as f64),
        _ => anyhow::bail!("invalid input number"),
    }
}

/// Keyboard & pointer is a file-backed page over the managed input include.
impl crate::file_page::FileModel for Input {
    const DOCUMENT: crate::registry::Document = crate::registry::Document::Input;

    fn path(paths: &crate::session::Paths) -> std::path::PathBuf {
        paths.input()
    }
    fn read(source: &crate::storage::Snapshot) -> Result<Self> {
        Self::parse(&source.text)
    }
    fn fallback() -> Self {
        Self::default()
    }
    fn write(
        &self,
        paths: &crate::session::Paths,
        source: &crate::storage::Snapshot,
    ) -> Result<crate::storage::Snapshot> {
        apply(paths, source, self)
    }
}
