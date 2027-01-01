use crate::storage::{Snapshot, companion};
use anyhow::{Context, Result, ensure};
use canopa_theme::{Appearance, ColorScheme, Rgb};

#[derive(Clone, Debug)]
pub struct Personal {
    pub appearance: Appearance,
    pub lock: canopa_session_ui::settings::Settings,
    pub text_scale: u16,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    /// The lock screen's own font; `None` follows the appearance.
    pub lock_font: Option<String>,
    /// The fonts as read, so a theme's are only pinned by a choice made here.
    saved_fonts: Fonts,
}

/// The interface and fixed-width fonts of an appearance.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fonts {
    interface: Vec<String>,
    monospace: Option<String>,
}
impl Fonts {
    fn of(appearance: &Appearance) -> Self {
        let typography = appearance.typography();
        Self {
            interface: typography.family.clone(),
            monospace: typography.monospace.clone(),
        }
    }
}

impl Personal {
    pub fn from_lock(lock: canopa_session_ui::settings::Settings) -> Self {
        Self {
            saved_fonts: Fonts::of(&lock.appearance),
            // Naming the interface's font means following it.
            lock_font: Some(lock.font.clone())
                .filter(|font| lock.appearance.typography().family.first() != Some(font)),
            appearance: lock.appearance.clone(),
            text_scale: lock.appearance.text_scale(),
            reduced_motion: lock.appearance.reduced_motion(),
            high_contrast: lock.appearance.high_contrast(),
            lock,
        }
    }

    /// The family of ordinary text.
    pub fn interface_font(&self) -> &str {
        self.appearance
            .typography()
            .family
            .first()
            .map_or("sans-serif", String::as_str)
    }
    /// Put `family` first and keep the other families as fallbacks.
    pub fn set_interface_font(&mut self, family: String) {
        let families = &mut self.typography_mut().family;
        let fallbacks = std::mem::take(families).into_iter().skip(1);
        *families = std::iter::once(family.clone())
            .chain(fallbacks.filter(|known| *known != family))
            .collect();
    }
    pub fn set_monospace_font(&mut self, family: Option<String>) {
        self.typography_mut().monospace = family;
    }
    fn typography_mut(&mut self) -> &mut canopa_theme::Typography {
        &mut std::sync::Arc::make_mut(&mut self.appearance.customization).typography
    }

    pub fn load(snapshot: &Snapshot) -> Result<Self> {
        let request = if snapshot.text.is_empty() {
            canopa_config::Request::Defaults
        } else {
            canopa_config::Request::common(&snapshot.path)
        };
        let (lock, _) = canopa_session_ui::settings::Settings::load(
            &request,
            canopa_config::Component::Lockscreen,
        )?;
        Ok(Self::from_lock(lock))
    }
    pub fn text(&self, snapshot: &Snapshot) -> Result<String> {
        let mut document: kdl::KdlDocument = if snapshot.text.is_empty() {
            "schema-version 1\n".parse()?
        } else {
            snapshot.text.parse()?
        };
        let appearance = block(&mut document, "appearance")?;
        put(
            appearance,
            "color-scheme",
            Some(
                if self.appearance.color_scheme == ColorScheme::Light {
                    "light"
                } else {
                    "dark"
                }
                .into(),
            ),
        );
        put(
            appearance,
            "accent",
            self.appearance
                .accent
                .map(|Rgb(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}").into()),
        );
        if self.text_scale != 100 || appearance.get("text-scale").is_some() {
            put(
                appearance,
                "text-scale",
                Some(i128::from(self.text_scale).into()),
            );
        }
        if self.reduced_motion || appearance.get("reduced-motion").is_some() {
            put(
                appearance,
                "reduced-motion",
                Some(self.reduced_motion.into()),
            );
        }
        if self.high_contrast || appearance.get("high-contrast").is_some() {
            put(appearance, "high-contrast", Some(self.high_contrast.into()));
        }
        let fonts = Fonts::of(&self.appearance);
        if fonts != self.saved_fonts {
            let typography = block(appearance, "typography")?;
            if fonts.interface != self.saved_fonts.interface {
                put_all(
                    typography,
                    "family",
                    fonts.interface.into_iter().map(Into::into),
                );
            }
            if fonts.monospace != self.saved_fonts.monospace {
                put(typography, "monospace", fonts.monospace.map(Into::into));
            }
        }
        let lock = block(&mut document, "lockscreen")?;
        // An empty pattern is left out: the lock screen then follows the
        // language's formats (ADR 0145).
        let pattern = |format: &str| (!format.is_empty()).then(|| format.to_owned().into());
        put(lock, "clock-format", pattern(&self.lock.clock_format));
        put(lock, "date-format", pattern(&self.lock.date_format));
        put(lock, "dim", Some(i128::from(self.lock.dim).into()));
        put(lock, "font", self.lock_font.clone().map(Into::into));
        put(
            lock,
            "avatar",
            self.lock
                .avatar
                .as_ref()
                .map(|v| v.to_string_lossy().into_owned().into()),
        );
        Ok(document.to_string())
    }
    pub fn save(&self, snapshot: &Snapshot) -> Result<Snapshot> {
        save_common(snapshot, &self.text(snapshot)?)
    }
}

/// The Personalization page's draft: the shared appearance and lock screen
/// preferences, and the accent as typed.
#[derive(Clone, Debug)]
pub struct Personalization {
    pub values: Personal,
    pub accent: String,
}

/// Ask a running Settings portal to read its sources again.
pub(crate) fn reload_portal() -> Result<()> {
    crate::storage::command(
        "systemctl",
        &[
            "--user".into(),
            "try-reload-or-restart".into(),
            "xdg-desktop-portal-canopa.service".into(),
        ],
    )
    .map(drop)
}

impl crate::file_page::FileModel for Personalization {
    const DOCUMENT: crate::registry::Document = crate::registry::Document::Common;

    fn path(paths: &crate::session::Paths) -> std::path::PathBuf {
        paths.common()
    }
    fn read(source: &Snapshot) -> Result<Self> {
        Personal::load(source).map(Self::from)
    }
    fn fallback() -> Self {
        let (lock, _) = canopa_session_ui::settings::Settings::load(
            &canopa_config::Request::Defaults,
            canopa_config::Component::Lockscreen,
        )
        .expect("embedded lock settings are valid");
        Personal::from_lock(lock).into()
    }
    fn write(&self, paths: &crate::session::Paths, source: &Snapshot) -> Result<Snapshot> {
        let mut value = self.values.clone();
        value.appearance.accent = parse_accent(&self.accent)?;
        let mut saved = value.save(source)?;
        // The Settings portal owns its own explicit reload contract; a portal
        // that is not running reads the new file when it starts.
        let mut failed = Vec::new();
        if reload_portal().is_err() {
            failed.push("xdg-desktop-portal-canopa");
        }
        // Likewise, only a running Notify daemon needs to reload.
        let notify_running = canopa_notify_client::default_socket().is_ok_and(|path| path.exists());
        if notify_running
            && crate::storage::command(companion("canopa-notify"), &["ctl".into(), "reload".into()])
                .is_err()
        {
            failed.push("canopa-notify");
        }
        // The compositor reads appearance through a generated include.
        if paths.active() && !refresh_compositor_appearance(paths, &saved) {
            failed.push("niri");
        }
        if !failed.is_empty() {
            saved.reload_problem = Some(fl!(
                "settings-saved-reload-failed",
                programs = failed.join(", ")
            ));
        }
        Ok(saved)
    }
    /// Widgets writes the rest of `config.kdl`.
    fn section(text: &str) -> Result<String> {
        Ok(common_sections(text)?.0)
    }
}

/// Regenerates the compositor style from the saved appearance and
/// reloads Niri when it changed. Returns whether that succeeded.
fn refresh_compositor_appearance(paths: &crate::session::Paths, saved: &Snapshot) -> bool {
    let refreshed = Personal::load(saved).and_then(|personal| {
        crate::titlebar::refresh(paths, &personal.appearance, crate::niri::validate)
    });
    match refreshed {
        Ok(false) => true,
        Ok(true) => crate::niri::Client::discover()
            .and_then(|client| client.reload())
            .is_ok(),
        Err(_) => false,
    }
}

impl From<Personal> for Personalization {
    fn from(values: Personal) -> Self {
        let accent = values
            .appearance
            .accent
            .map(|Rgb(r, g, b)| format!("#{r:02x}{g:02x}{b:02x}"))
            .unwrap_or_default();
        Self { values, accent }
    }
}

/// An optional `#RRGGBB` accent.
pub fn parse_accent(value: &str) -> Result<Option<Rgb>> {
    if value.is_empty() {
        return Ok(None);
    }
    ensure!(
        value.len() == 7
            && value.starts_with('#')
            && value[1..].bytes().all(|v| v.is_ascii_hexdigit()),
        "accent must be #RRGGBB"
    );
    Ok(Some(Rgb(
        u8::from_str_radix(&value[1..3], 16)?,
        u8::from_str_radix(&value[3..5], 16)?,
        u8::from_str_radix(&value[5..7], 16)?,
    )))
}

/// Lockscreen fields that Personalization writes. Widgets writes the others.
const PERSONAL_LOCK_FIELDS: [&str; 5] = ["clock-format", "date-format", "dim", "font", "avatar"];

/// The parts of the shared configuration written by Personalization and by
/// Widgets, without formatting. Both pages edit `config.kdl`; each rebases its
/// pending edits on the other's save only if the save left its part unchanged.
pub(crate) fn common_sections(text: &str) -> Result<(String, String)> {
    let document: kdl::KdlDocument = if text.trim().is_empty() {
        kdl::KdlDocument::new()
    } else {
        text.parse()?
    };
    let plain = |node: &kdl::KdlNode| {
        let mut node = node.clone();
        node.clear_format_recursive();
        node.to_string().trim().to_owned()
    };
    let mut personal = document.get("appearance").map(plain).unwrap_or_default();
    let mut widgets = document.get("shell").map(plain).unwrap_or_default();
    for node in document
        .get("lockscreen")
        .and_then(kdl::KdlNode::children)
        .map(kdl::KdlDocument::nodes)
        .unwrap_or_default()
    {
        let part = if PERSONAL_LOCK_FIELDS.contains(&node.name().value()) {
            &mut personal
        } else {
            &mut widgets
        };
        part.push('\n');
        part.push_str(&plain(node));
    }
    Ok((personal, widgets))
}

pub(crate) fn save_common(snapshot: &Snapshot, text: &str) -> Result<Snapshot> {
    if snapshot.text.is_empty() {
        for component in [
            canopa_config::Component::Shell,
            canopa_config::Component::Notifications,
        ] {
            ensure!(
                !matches!(
                    canopa_config::Request::Discover.resolve(component)?,
                    canopa_config::Request::File {
                        format: canopa_config::Format::Legacy,
                        ..
                    }
                ),
                "migrate existing legacy application configuration before creating shared settings; see the configuration guide"
            );
        }
    }
    snapshot.save(text, |path| {
        crate::storage::command(
            companion("canopa"),
            &[
                "config".into(),
                "check".into(),
                "--file".into(),
                path.to_string_lossy().into_owned(),
            ],
        )?;
        Ok(())
    })
}

pub(crate) fn block<'a>(
    document: &'a mut kdl::KdlDocument,
    name: &str,
) -> Result<&'a mut kdl::KdlDocument> {
    if document.get(name).is_none() {
        document.nodes_mut().push(kdl::KdlNode::new(name));
    }
    let node = document
        .get_mut(name)
        .context("missing configuration block")?;
    if node.children().is_none() {
        node.set_children(kdl::KdlDocument::new());
    }
    Ok(node.children_mut().as_mut().expect("children installed"))
}
fn put(document: &mut kdl::KdlDocument, name: &str, value: Option<kdl::KdlValue>) {
    if let Some(value) = value {
        put_all(document, name, std::iter::once(value));
    } else {
        document
            .nodes_mut()
            .retain(|node| node.name().value() != name);
    }
}

fn put_all(
    document: &mut kdl::KdlDocument,
    name: &str,
    values: impl Iterator<Item = kdl::KdlValue>,
) {
    if document.get(name).is_none() {
        document.nodes_mut().push(kdl::KdlNode::new(name));
    }
    let node = document.get_mut(name).expect("node installed");
    node.entries_mut().clear();
    for value in values {
        node.push(value);
    }
}
