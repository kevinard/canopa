use anyhow::{Context, Result, bail, ensure};
use niri_ipc::{Output, Request, Response};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct Client {
    pub path: PathBuf,
    identity: (u64, u64),
}
impl Client {
    pub fn discover() -> Result<Self> {
        Self::connect(
            std::env::var_os("NIRI_SOCKET")
                .context("Niri is unavailable in this session")?
                .into(),
        )
    }
    pub fn connect(path: PathBuf) -> Result<Self> {
        let metadata = std::fs::symlink_metadata(&path)?;
        ensure!(
            metadata.file_type().is_socket()
                && metadata.uid() == rustix::process::geteuid().as_raw(),
            "invalid compositor socket"
        );
        Ok(Self {
            path,
            identity: (metadata.dev(), metadata.ino()),
        })
    }
    pub fn stream(&self) -> Result<UnixStream> {
        let metadata = std::fs::symlink_metadata(&self.path)?;
        ensure!(
            (metadata.dev(), metadata.ino()) == self.identity,
            "the compositor restarted; reload settings"
        );
        let stream = UnixStream::connect(&self.path)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        Ok(stream)
    }
    pub fn request(&self, request: Request) -> Result<Response> {
        let mut stream = self.stream()?;
        serde_json::to_writer(&mut stream, &request)?;
        stream.write_all(b"\n")?;
        let mut bytes = Vec::new();
        BufReader::new(stream)
            .take(256 * 1024 + 1)
            .read_until(b'\n', &mut bytes)?;
        ensure!(bytes.len() <= 256 * 1024, "compositor reply exceeds budget");
        let reply: niri_ipc::Reply = serde_json::from_slice(&bytes)?;
        reply.map_err(anyhow::Error::msg)
    }
    pub fn outputs(&self) -> Result<HashMap<String, Output>> {
        match self.request(Request::Outputs)? {
            Response::Outputs(outputs) => {
                ensure!(outputs.len() <= 32, "too many outputs");
                Ok(outputs)
            }
            _ => bail!("unexpected compositor output reply"),
        }
    }
    /// Focus the window this process mapped with `app_id`.
    pub fn focus_own_window(&self, app_id: &str) -> Result<()> {
        let Response::Windows(windows) = self.request(Request::Windows)? else {
            bail!("unexpected compositor window reply");
        };
        let pid = i32::try_from(std::process::id())?;
        let window = windows
            .iter()
            .find(|window| window.pid == Some(pid) && window.app_id.as_deref() == Some(app_id))
            .context("the window is not mapped yet")?;
        ensure!(
            matches!(
                self.request(Request::Action(niri_ipc::Action::FocusWindow {
                    id: window.id
                }))?,
                Response::Handled
            ),
            "compositor focus was not acknowledged"
        );
        Ok(())
    }
    pub fn reload(&self) -> Result<()> {
        ensure!(
            matches!(
                self.request(Request::Action(niri_ipc::Action::LoadConfigFile {
                    path: None
                }))?,
                Response::Handled
            ),
            "compositor reload was not acknowledged"
        );
        Ok(())
    }
}

/// The Canopa compositor that validates configuration: `CANOPA_NIRI_BIN`,
/// else the bundled build. Settings never uses another Niri (ADR 0164).
pub fn program() -> PathBuf {
    std::env::var_os("CANOPA_NIRI_BIN")
        .map_or_else(|| PathBuf::from("/usr/lib/canopa/niri"), PathBuf::from)
}
pub fn validate(path: &Path) -> Result<()> {
    crate::storage::command(
        program(),
        &[
            "validate".into(),
            "--config".into(),
            path.to_string_lossy().into_owned(),
        ],
    )?;
    Ok(())
}

#[cfg(feature = "desktop")]
const MOTION_OVERRIDE: &str =
    "\n// Canopa Settings: reduce window and workspace motion.\nanimations { off; }\n";

#[cfg(feature = "desktop")]
const MOTION_MARKER: &str = "// Canopa Settings: reduce window and workspace motion.";

/// The text without Settings' reduced-motion block, and whether it was there.
/// The block is recognized wherever it sits, so text appended after it does not
/// lock the control; only a marker without its exact block (or two blocks) is
/// an outside edit.
#[cfg(feature = "desktop")]
fn split_motion(text: &str) -> Result<(String, bool)> {
    let blocks = text.matches(MOTION_OVERRIDE).count();
    ensure!(
        blocks <= 1 && text.matches(MOTION_MARKER).count() == blocks,
        "{}",
        fl!("settings-error-motion-edited")
    );
    Ok((text.replacen(MOTION_OVERRIDE, "", 1), blocks == 1))
}

#[cfg(feature = "desktop")]
pub(crate) fn reduced_motion(source: &crate::storage::Snapshot) -> Result<bool> {
    split_motion(&source.text).map(|(_, enabled)| enabled)
}

#[cfg(feature = "desktop")]
pub(crate) fn set_reduced_motion(paths: &crate::session::Paths, enabled: bool) -> Result<()> {
    ensure!(paths.active(), "{}", fl!("settings-error-motion-session"));
    let source = crate::storage::Snapshot::load(paths.niri())?;
    let (without, current) = split_motion(&source.text)?;
    if current == enabled {
        return Ok(());
    }
    let text = if enabled {
        format!("{without}{MOTION_OVERRIDE}")
    } else {
        without
    };
    save_main(&source, &text, || Ok(()))?;
    Ok(())
}

/// Window layout choices Settings writes over the shipped Niri defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowLayout {
    /// Space around and between windows, in logical pixels.
    pub gaps: u8,
    pub center: CenterColumn,
    pub width: ColumnWidth,
    pub bar: WindowBar,
}

/// When the compositor's window bar shows above the scrolling columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowBar {
    Always,
    /// Revealed from the top edge or with a shortcut, over the windows.
    OnDemand,
    Off,
}

impl WindowBar {
    pub const ALL: [Self; 3] = [Self::Always, Self::OnDemand, Self::Off];
    /// The line Settings writes; the shipped default (on demand) writes none.
    fn kdl(self) -> &'static str {
        match self {
            Self::Always => "    window-bar \"always\"\n",
            Self::OnDemand => "",
            Self::Off => "    window-bar \"off\"\n",
        }
    }
}

/// Niri's `center-focused-column`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterColumn {
    Never,
    OnOverflow,
    Always,
}

/// The width new columns open at, as a share of the working area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnWidth {
    Third,
    Half,
    TwoThirds,
    Full,
}

impl CenterColumn {
    pub const ALL: [Self; 3] = [Self::Never, Self::OnOverflow, Self::Always];
    fn kdl(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OnOverflow => "on-overflow",
            Self::Always => "always",
        }
    }
}

impl ColumnWidth {
    pub const ALL: [Self; 4] = [Self::Third, Self::Half, Self::TwoThirds, Self::Full];
    fn kdl(self) -> &'static str {
        match self {
            Self::Third => "0.33333",
            Self::Half => "0.5",
            Self::TwoThirds => "0.66667",
            Self::Full => "1.0",
        }
    }
}

impl WindowLayout {
    /// Gap sizes offered by Settings.
    pub const GAPS: [u8; 5] = [0, 6, 12, 16, 20];
    /// The values in `packaging/niri/defaults.kdl`.
    pub const SHIPPED: Self = Self {
        gaps: 16,
        // Half-width columns pair up exactly, so the view only scrolls as far as needed.
        center: CenterColumn::Never,
        width: ColumnWidth::Half,
        bar: WindowBar::OnDemand,
    };

    fn kdl(self) -> String {
        format!(
            "{LAYOUT_MARKER}\nlayout {{\n    gaps {}\n    center-focused-column \"{}\"\n    default-column-width {{ proportion {}; }}\n{}}}\n",
            self.gaps,
            self.center.kdl(),
            self.width.kdl(),
            self.bar.kdl()
        )
    }

    /// Every layout Settings can write; the block is recognised only when it
    /// is exactly one of them.
    fn all() -> impl Iterator<Item = Self> {
        Self::GAPS.into_iter().flat_map(|gaps| {
            CenterColumn::ALL.into_iter().flat_map(move |center| {
                ColumnWidth::ALL.into_iter().flat_map(move |width| {
                    WindowBar::ALL.into_iter().map(move |bar| Self {
                        gaps,
                        center,
                        width,
                        bar,
                    })
                })
            })
        })
    }
}

const LAYOUT_MARKER: &str = "\n// Canopa Settings: window layout.";

/// `niri.kdl` as Settings sees its tail: the person's text, then an optional
/// window layout block, then the optional reduced-motion block.
#[cfg(feature = "desktop")]
fn split_layout(text: &str) -> Result<(String, Option<WindowLayout>, &'static str)> {
    let (mut rest, enabled) = split_motion(text)?;
    let motion = if enabled { MOTION_OVERRIDE } else { "" };
    let Some(start) = rest.rfind(LAYOUT_MARKER) else {
        return Ok((rest, None, motion));
    };
    let layout = WindowLayout::all()
        .find(|layout| layout.kdl() == rest[start..])
        .with_context(|| fl!("settings-error-window-layout-edited"))?;
    rest.truncate(start);
    Ok((rest, Some(layout), motion))
}

/// The window layout Settings wrote, or `None` for the shipped defaults.
#[cfg(feature = "desktop")]
pub(crate) fn window_layout(source: &crate::storage::Snapshot) -> Result<Option<WindowLayout>> {
    split_layout(&source.text).map(|(_, layout, _)| layout)
}

/// Write `layout` over the shipped defaults, or remove Settings' block for
/// `None`. The block stays before the reduced-motion block, which must end
/// the file.
#[cfg(feature = "desktop")]
pub(crate) fn set_window_layout(
    paths: &crate::session::Paths,
    layout: Option<WindowLayout>,
) -> Result<()> {
    ensure!(paths.active(), "{}", fl!("settings-error-motion-session"));
    let source = crate::storage::Snapshot::load(paths.niri())?;
    let text = with_window_layout(&source.text, layout)?;
    if text == source.text {
        return Ok(());
    }
    save_main(&source, &text, || Ok(()))?;
    Ok(())
}

#[cfg(feature = "desktop")]
fn with_window_layout(text: &str, layout: Option<WindowLayout>) -> Result<String> {
    let (base, _, motion) = split_layout(text)?;
    let block = layout.map(WindowLayout::kdl).unwrap_or_default();
    Ok(format!("{base}{block}{motion}"))
}

/// How an application's windows open instead of at the width of new windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    Third,
    Half,
    TwoThirds,
    Maximized,
    Floating,
}

impl Opening {
    pub const ALL: [Self; 5] = [
        Self::Third,
        Self::Half,
        Self::TwoThirds,
        Self::Maximized,
        Self::Floating,
    ];
    fn kdl(self) -> &'static str {
        match self {
            Self::Third => "default-column-width { proportion 0.33333; }",
            Self::Half => "default-column-width { proportion 0.5; }",
            Self::TwoThirds => "default-column-width { proportion 0.66667; }",
            Self::Maximized => "open-maximized true",
            Self::Floating => "open-floating true",
        }
    }
}

/// One managed `window-rule`: how the windows of one application open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationRule {
    /// The app ids its windows can have, matched whole and ignoring case.
    pub ids: Vec<String>,
    pub opening: Opening,
}

#[cfg(feature = "desktop")]
const APPLICATIONS_MARKER: &str = "\n// Canopa Settings: how applications open.\n";

#[cfg(feature = "desktop")]
impl ApplicationRule {
    const PATTERN: (&str, &str) = ("(?i)^(?:", ")$");
    const LINES: usize = 4;

    fn kdl(&self) -> String {
        let mut pattern = Self::PATTERN.0.to_owned();
        for (index, id) in self.ids.iter().enumerate() {
            if index > 0 {
                pattern.push('|');
            }
            for c in id.chars() {
                if c.is_ascii_punctuation() && !matches!(c, '-' | '_' | '<' | '>') {
                    pattern.push('\\');
                }
                pattern.push(c);
            }
        }
        pattern.push_str(Self::PATTERN.1);
        format!(
            "window-rule {{\n    match app-id={}\n    {}\n}}\n",
            crate::storage::quote(&pattern),
            self.opening.kdl()
        )
    }

    /// The rule `text` is, when Settings wrote it.
    fn parse(text: &str) -> Option<Self> {
        let document = kdl::KdlDocument::parse_v1(text).ok()?;
        let children = document.get("window-rule")?.children()?;
        let pattern = children
            .get("match")?
            .get("app-id")?
            .as_string()?
            .strip_prefix(Self::PATTERN.0)?
            .strip_suffix(Self::PATTERN.1)?;
        let mut ids = vec![String::new()];
        let mut characters = pattern.chars();
        while let Some(c) = characters.next() {
            match c {
                '|' => ids.push(String::new()),
                '\\' => ids.last_mut()?.push(characters.next()?),
                c => ids.last_mut()?.push(c),
            }
        }
        Opening::ALL
            .into_iter()
            .map(|opening| Self {
                ids: ids.clone(),
                opening,
            })
            .find(|rule| rule.kdl() == text)
    }
}

/// `niri.kdl` before Settings' application rules, the rules, and what follows.
/// A rule edited by hand no longer reads as one of Settings': it and those
/// after it stay in the file as the person's own.
#[cfg(feature = "desktop")]
fn split_applications(text: &str) -> (&str, Vec<ApplicationRule>, &str) {
    let Some((before, mut after)) = text.split_once(APPLICATIONS_MARKER) else {
        // New rules go before the blocks that must stay last.
        let end = [LAYOUT_MARKER, MOTION_OVERRIDE]
            .into_iter()
            .filter_map(|marker| text.find(marker))
            .min()
            .unwrap_or(text.len());
        return (&text[..end], Vec::new(), &text[end..]);
    };
    let mut rules = Vec::new();
    while let Some(end) = after
        .match_indices('\n')
        .nth(ApplicationRule::LINES - 1)
        .map(|(index, _)| index + 1)
        && let Some(rule) = ApplicationRule::parse(&after[..end])
    {
        rules.push(rule);
        after = &after[end..];
    }
    (before, rules, after)
}

/// The applications whose windows open in their own way, as Settings wrote them.
#[cfg(feature = "desktop")]
pub(crate) fn application_rules(source: &crate::storage::Snapshot) -> Vec<ApplicationRule> {
    split_applications(&source.text).1
}

/// Choose how the windows with these app ids open, or for `None` leave them to
/// the window layout again. Returns the rules now in place.
#[cfg(feature = "desktop")]
pub(crate) fn set_application_rule(
    paths: &crate::session::Paths,
    ids: Vec<String>,
    opening: Option<Opening>,
) -> Result<Vec<ApplicationRule>> {
    ensure!(paths.active(), "{}", fl!("settings-error-motion-session"));
    let source = crate::storage::Snapshot::load(paths.niri())?;
    let (text, rules) = with_application_rule(&source.text, ids, opening);
    if text != source.text {
        save_main(&source, &text, || Ok(()))?;
    }
    Ok(rules)
}

/// `text` with the rule for these app ids replaced, added or removed.
#[cfg(feature = "desktop")]
pub fn with_application_rule(
    text: &str,
    ids: Vec<String>,
    opening: Option<Opening>,
) -> (String, Vec<ApplicationRule>) {
    let (before, mut rules, after) = split_applications(text);
    let known = rules.iter().position(|rule| rule.ids == ids);
    match (known, opening) {
        (Some(index), Some(opening)) => rules[index].opening = opening,
        (Some(index), None) => {
            rules.remove(index);
        }
        (None, Some(opening)) => rules.push(ApplicationRule { ids, opening }),
        (None, None) => {}
    }
    let mut text = before.to_owned();
    if !rules.is_empty() {
        text.push_str(APPLICATIONS_MARKER);
        text.extend(rules.iter().map(ApplicationRule::kdl));
    }
    text.push_str(after);
    (text, rules)
}

pub(crate) fn save_main(
    source: &crate::storage::Snapshot,
    text: &str,
    check_includes: impl Fn() -> Result<()>,
) -> Result<crate::storage::Snapshot> {
    let client = Client::discover()?;
    let saved = source.save(text, |candidate| {
        check_includes()?;
        validate(candidate)?;
        check_includes()
    })?;
    if let Err(error) = client.reload() {
        saved.save(&source.text, validate)?;
        let _ = client.reload();
        return Err(error.context(fl!("settings-error-compositor-reload")));
    }
    Ok(saved)
}

pub fn validate_fragment(
    paths: &crate::session::Paths,
    name: &str,
    candidate: &Path,
) -> Result<()> {
    let snapshot = crate::storage::Snapshot::load(paths.niri())?;
    let mut document = kdl::KdlDocument::parse_v1(&snapshot.text)?;
    let mut matches = 0;
    for node in document.nodes_mut() {
        if node.name().value() == "include"
            && node.get(0).and_then(|entry| entry.as_string()) == Some(name)
        {
            let entry = node
                .entries_mut()
                .iter_mut()
                .find(|entry| entry.name().is_none())
                .context("include needs a filename")?;
            // Replacing only KdlValue would retain its old source representation.
            // Replace the entry so validation reads the candidate, not the old file.
            *entry = kdl::KdlEntry::new(
                candidate
                    .to_str()
                    .context("settings path must be UTF-8")?
                    .to_owned(),
            );
            matches += 1;
        }
    }
    ensure!(
        matches == 1,
        "the Canopa session configuration no longer includes these settings"
    );
    document.ensure_v1();
    let mut wrapper = tempfile::NamedTempFile::new_in(&paths.directory)?;
    wrapper.write_all(document.to_string().as_bytes())?;
    validate(wrapper.path())?;
    snapshot.unchanged()
}

#[cfg(all(test, feature = "desktop"))]
mod application_rule_tests {
    use super::*;

    const BASE: &str = "include \"/usr/share/canopa/niri-defaults.kdl\"\n";

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn rules_are_added_changed_and_removed_beside_the_other_blocks() {
        let original =
            with_window_layout(BASE, Some(WindowLayout::SHIPPED)).unwrap() + MOTION_OVERRIDE;
        let editor = ids(&["org.gnu.C++|(x)", "emacs"]);
        let (text, _) =
            with_application_rule(&original, ids(&["firefox"]), Some(Opening::TwoThirds));
        let (text, rules) = with_application_rule(&text, editor.clone(), Some(Opening::Floating));
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].ids, editor);
        assert_eq!(split_applications(&text).1, rules);
        assert!(kdl::KdlDocument::parse_v1(&text).is_ok(), "{text}");
        // The other controls still find their blocks.
        assert_eq!(split_layout(&text).unwrap().1, Some(WindowLayout::SHIPPED));
        assert!(split_motion(&text).unwrap().1);

        let (text, rules) = with_application_rule(&text, editor.clone(), Some(Opening::Maximized));
        assert_eq!(rules[1].opening, Opening::Maximized);
        let (text, _) = with_application_rule(&text, editor, None);
        let (text, rules) = with_application_rule(&text, ids(&["firefox"]), None);
        assert_eq!((text, rules), (original, Vec::new()));
    }

    #[test]
    fn a_rule_edited_by_hand_becomes_the_persons_own() {
        let (text, _) = with_application_rule(BASE, ids(&["firefox"]), Some(Opening::Half));
        let edited = text.replace("0.5", "0.4");
        assert!(split_applications(&edited).1.is_empty());
        let (added, rules) = with_application_rule(&edited, ids(&["mpv"]), Some(Opening::Half));
        assert_eq!(rules.len(), 1);
        assert!(added.contains("proportion 0.4;"));
    }
}

#[cfg(all(test, feature = "desktop"))]
mod window_layout_tests {
    use super::*;

    const BASE: &str = "include \"/usr/share/canopa/niri-defaults.kdl\"\n";

    #[test]
    fn the_layout_block_sits_before_reduced_motion_and_round_trips() {
        let layout = WindowLayout {
            gaps: 6,
            center: CenterColumn::Always,
            width: ColumnWidth::TwoThirds,
            bar: WindowBar::Always,
        };
        let with_motion = format!("{BASE}{MOTION_OVERRIDE}");
        let written = with_window_layout(&with_motion, Some(layout)).unwrap();
        assert!(written.starts_with(BASE));
        assert!(written.ends_with(MOTION_OVERRIDE));
        assert!(written.contains("default-column-width { proportion 0.66667; }"));
        assert!(written.contains("window-bar \"always\""));
        assert_eq!(split_layout(&written).unwrap().1, Some(layout));
        assert_eq!(with_window_layout(&written, None).unwrap(), with_motion);

        let without_motion = with_window_layout(BASE, Some(layout)).unwrap();
        assert_eq!(
            split_layout(&without_motion).unwrap(),
            (BASE.to_owned(), Some(layout), "")
        );
    }

    #[test]
    fn reduced_motion_is_recognized_with_text_after_it() {
        let appended = format!("{BASE}{MOTION_OVERRIDE}// a later note\n");
        let (without, enabled) = split_motion(&appended).unwrap();
        assert!(enabled);
        assert_eq!(without, format!("{BASE}// a later note\n"));
        assert_eq!(split_motion(BASE).unwrap(), (BASE.to_owned(), false));
        // The marker without its exact block, or the block twice, is an outside edit.
        let edited = format!("{BASE}{}", MOTION_OVERRIDE.replace("off;", "slowdown 2.0;"));
        assert!(split_motion(&edited).is_err());
        let twice = format!("{BASE}{MOTION_OVERRIDE}{MOTION_OVERRIDE}");
        assert!(split_motion(&twice).is_err());
    }

    #[test]
    fn blocks_without_a_window_bar_line_use_the_shipped_bar() {
        let earlier = format!(
            "{BASE}{LAYOUT_MARKER}\nlayout {{\n    gaps 6\n    center-focused-column \"never\"\n    default-column-width {{ proportion 0.5; }}\n}}\n"
        );
        let layout = split_layout(&earlier).unwrap().1.unwrap();
        assert_eq!(layout.bar, WindowBar::OnDemand);
        assert_eq!(layout.gaps, 6);
    }

    #[test]
    fn an_edited_block_is_refused() {
        let written = with_window_layout(BASE, Some(WindowLayout::SHIPPED)).unwrap();
        let edited = written.replace("gaps 16", "gaps 13");
        assert!(split_layout(&edited).is_err());
    }

    #[test]
    fn every_layout_is_valid_niri_configuration() {
        for layout in WindowLayout::all() {
            let document = kdl::KdlDocument::parse_v1(&layout.kdl()).unwrap();
            assert_eq!(document.nodes().len(), 1);
        }
    }

    #[test]
    fn the_shipped_values_match_the_packaged_defaults() {
        let defaults = include_str!("../../../packaging/niri/defaults.kdl");
        let layout = WindowLayout::SHIPPED;
        assert!(defaults.contains(&format!("    gaps {}\n", layout.gaps)));
        assert!(defaults.contains(&format!(
            "    center-focused-column \"{}\"\n",
            layout.center.kdl()
        )));
        assert!(defaults.contains(&format!(
            "    default-column-width {{ proportion {}; }}\n",
            layout.width.kdl()
        )));
        assert_eq!(layout.bar, WindowBar::OnDemand);
        assert!(defaults.contains("    window-bar \"on-demand\"\n"));
    }
}
