//! Shell-owned clipboard history and explicitly saved snippets.
//!
//! While recording is on, the Shell watches the selection through its own
//! `canopa-clipboard` worker. Each copy becomes one entry holding the
//! representations history understands ([`plan`] picks them); restoring an
//! entry republishes all of them from the same worker, so it lasts as long as
//! the Shell runs. Empty selections never change history: Wayland cannot tell a
//! deliberate clear from the copying application exiting.
use iced::futures::SinkExt;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use canopa_clipboard::{Clipboard, Error, Payload, Source};
use canopa_launcher::clipboard::{Edit, Options, Saved, TEXT_BYTES, Text};

mod image_data;
mod store;
pub use image_data::Image;

/// Plain text types, most precise first. Restores offer all of them.
const TEXT_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "STRING",
    "TEXT",
];
const HTML: &str = "text/html";
const HTML_BYTES: usize = 256 * 1024;
const URIS: &str = "text/uri-list";
const GNOME: &str = "x-special/gnome-copied-files";
const FILE_BYTES: usize = 64 * 1024;
const FILE_LIMIT: usize = 1024;
/// Password managers mark copies that history must not keep.
const SENSITIVE: &str = "x-kde-passwordManagerHint";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    CopyHistory(u64),
    CopySnippet(u64),
    Forget(u64),
    Clear,
    DraftFromHistory(u64),
    DraftFromClipboard,
    Rename(u64),
    Save(Edit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub content: Content,
    received: Instant,
    /// What the launcher searches, lowercased once rather than per keystroke.
    folded: Arc<str>,
}
impl Entry {
    fn new(id: u64, content: Content, received: Instant) -> Self {
        let folded = content.search_text().to_lowercase().into();
        Self {
            id,
            content,
            received,
            folded,
        }
    }
    /// Whether every word of `query` occurs, ignoring case.
    pub fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.folded.contains(&word.to_lowercase()))
    }
}

/// One stored representation: its MIME type and bytes.
type Part = (&'static str, Arc<[u8]>);

/// One copy, in the representations history keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// Plain text, with its HTML when the copy was formatted.
    Text {
        text: Text,
        html: Option<Arc<[u8]>>,
    },
    /// A raster image, with the plain text its source offered beside it.
    Image {
        image: Image,
        text: Option<Text>,
    },
    Files(Files),
}
impl Content {
    fn memory(&self) -> usize {
        match self {
            Self::Text { text, html } => {
                text.as_str().len() + html.as_ref().map_or(0, |html| html.len())
            }
            Self::Image { image, text } => {
                image.memory() + text.as_ref().map_or(0, |text| text.as_str().len())
            }
            Self::Files(files) => files.memory(),
        }
    }
    /// What history keeps, one representation per part, for the disk store.
    fn parts(&self) -> (Planned, Vec<Part>) {
        let plain = |text: &Text| (TEXT_TYPES[0], Arc::from(text.as_str().as_bytes()));
        match self {
            Self::Text { text, html } => (
                Planned::Text,
                std::iter::once(plain(text))
                    .chain(html.iter().map(|html| (HTML, html.clone())))
                    .collect(),
            ),
            Self::Image { image, text } => (
                Planned::Image,
                std::iter::once((image.mime(), image.bytes()))
                    .chain(text.iter().map(plain))
                    .collect(),
            ),
            Self::Files(files) => (
                Planned::Files { gnome: false },
                vec![(URIS, files.payload().get(URIS).cloned().unwrap_or_default())],
            ),
        }
    }
    /// The text the launcher matches: the text, an image's format and size in
    /// English and in the session language, or file paths.
    fn search_text(&self) -> String {
        match self {
            Self::Text { text, .. } => text.as_str().to_owned(),
            Self::Image { image, text } => {
                let description = image.description();
                let named = fl!(
                    "shell-clipboard-image-named",
                    description = description.clone()
                );
                let companion = text.as_ref().map_or("", |text| text.as_str());
                format!("Image {description}\n{named}\n{companion}")
            }
            Self::Files(files) => files.search_text(),
        }
    }
    /// The representation `clipboard decode` writes when no type is named.
    pub fn primary(&self) -> &'static str {
        match self {
            Self::Text { .. } => TEXT_TYPES[0],
            Self::Image { image, .. } => image.mime(),
            Self::Files(_) => URIS,
        }
    }
    /// Every type a paste receives, primary first.
    pub fn types(&self) -> Vec<String> {
        let primary = self.primary();
        std::iter::once(primary)
            .chain(self.payload().types().filter(|mime| *mime != primary))
            .map(str::to_owned)
            .collect()
    }
    pub fn bytes(&self, mime: &str) -> Option<Arc<[u8]>> {
        self.payload().get(mime).cloned()
    }
    /// One stable English line for scripts: collapsed text, `image/png 800x600`,
    /// or file names.
    pub fn summary(&self) -> String {
        let line = match self {
            Self::Text { text, .. } => text.preview(),
            Self::Image { image, .. } => {
                let (width, height) = image.dimensions();
                format!("{} {width}x{height}", image.mime())
            }
            Self::Files(files) => files.names().join(", "),
        };
        line.chars()
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect()
    }
    /// Every representation, in the order a paste target should prefer them.
    fn payload(&self) -> Payload {
        let text = |payload: Payload, text: &Text| {
            let bytes: Arc<[u8]> = text.as_str().as_bytes().into();
            TEXT_TYPES
                .into_iter()
                .fold(payload, |payload, mime| payload.with(mime, bytes.clone()))
        };
        match self {
            Self::Text { text: plain, html } => {
                let payload = html.iter().fold(Payload::default(), |payload, html| {
                    payload.with(HTML, html.clone())
                });
                text(payload, plain)
            }
            Self::Image { image, text: plain } => {
                let payload = Payload::default().with(image.mime(), image.bytes());
                plain.iter().fold(payload, text)
            }
            Self::Files(files) => files.payload(),
        }
    }
}

/// Copied local files, kept as the URIs their source offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    uris: Arc<[String]>,
    paths: Arc<[PathBuf]>,
}
impl Files {
    /// Reads `text/uri-list`, or `x-special/gnome-copied-files` after its action
    /// line. Lists naming anything but local files are not kept.
    fn parse(bytes: &[u8], gnome: bool) -> Option<Self> {
        let mut lines = std::str::from_utf8(bytes).ok()?.lines();
        if gnome && !matches!(lines.next(), Some("copy" | "cut")) {
            return None;
        }
        let (uris, paths): (Vec<_>, Vec<_>) = lines
            .map(|line| line.trim_end_matches('\r'))
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|uri| Some((uri.to_owned(), canopa_file::gtk_bookmarks::local_path(uri)?)))
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .unzip();
        (!uris.is_empty() && uris.len() <= FILE_LIMIT).then(|| Self {
            uris: uris.into(),
            paths: paths.into(),
        })
    }
    fn memory(&self) -> usize {
        self.uris.iter().map(String::len).sum::<usize>()
            + self
                .paths
                .iter()
                .map(|path| path.as_os_str().len())
                .sum::<usize>()
    }
    /// Restored as a copy: pasting an old Cut must not move files again.
    fn payload(&self) -> Payload {
        let list = |prefix: &str, ending: &str| {
            let mut bytes = prefix.to_owned();
            for uri in self.uris.iter() {
                bytes.push_str(uri);
                bytes.push_str(ending);
            }
            bytes.into_bytes()
        };
        Payload::default()
            .with(GNOME, list("copy\n", "\n"))
            .with(URIS, list("", "\r\n"))
    }
    fn name(path: &Path) -> String {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
    pub fn names(&self) -> Vec<String> {
        self.paths.iter().map(|path| Self::name(path)).collect()
    }
    /// The first file's name, and how many others came with it.
    pub fn label(&self) -> String {
        let name = Self::name(&self.paths[0]);
        match self.paths.len() - 1 {
            0 => name,
            more => fl!("shell-clipboard-files-named", name = name, more = more),
        }
    }
    /// The folder of the first file.
    pub fn folder(&self) -> String {
        self.paths[0]
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    /// Names and full paths, for search.
    pub fn search_text(&self) -> String {
        self.paths
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// What to read from an offer, and how to assemble the entry.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    kind: Planned,
    /// The primary representation first, then its companions.
    parts: Vec<(&'static str, usize)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Planned {
    Text,
    Image,
    Files { gnome: bool },
}

/// Chooses one entry per copy: files, then an image (when image capture is on),
/// then plain text with its HTML. HTML alone is never kept as text.
fn plan(types: &[String], images: bool) -> Option<Plan> {
    let offers = |mime: &str| types.iter().any(|offered| offered == mime);
    if offers(SENSITIVE) {
        return None;
    }
    if offers(URIS) || offers(GNOME) {
        let gnome = !offers(URIS);
        return Some(Plan {
            kind: Planned::Files { gnome },
            parts: vec![(if gnome { GNOME } else { URIS }, FILE_BYTES)],
        });
    }
    let text = TEXT_TYPES.into_iter().find(|mime| offers(mime));
    let image = types
        .iter()
        .find_map(|offered| image_data::TYPES.into_iter().find(|mime| mime == offered));
    if images && let Some(image) = image {
        let mut parts = vec![(image, image_data::MAX_BYTES)];
        parts.extend(text.map(|mime| (mime, TEXT_BYTES)));
        return Some(Plan {
            kind: Planned::Image,
            parts,
        });
    }
    let mut parts = vec![(text?, TEXT_BYTES)];
    if offers(HTML) {
        parts.push((HTML, HTML_BYTES));
    }
    Some(Plan {
        kind: Planned::Text,
        parts,
    })
}

async fn answer<T>(pending: Result<canopa_clipboard::Pending<T>, Error>) -> Result<T, Error> {
    pending?.await.unwrap_or(Err(Error::Stopped))
}

fn text(bytes: Vec<u8>) -> Option<Text> {
    String::from_utf8(bytes).ok().and_then(Text::new)
}

/// Reads the planned representations of the offer at `generation`. Companions
/// over their limit are dropped rather than losing the copy.
async fn capture(clipboard: &Clipboard, generation: u64, plan: Plan) -> Option<Content> {
    let request = |parts: &[(&str, usize)]| {
        let parts = parts
            .iter()
            .map(|(mime, limit)| ((*mime).to_owned(), *limit))
            .collect();
        answer(clipboard.read(generation, parts))
    };
    let read = match request(&plan.parts).await {
        Err(Error::TooLarge) if plan.parts.len() > 1 => request(&plan.parts[..1]).await,
        read => read,
    }
    .ok()?;
    tokio::task::spawn_blocking(move || assemble(plan.kind, read.parts))
        .await
        .ok()?
}

/// Builds an entry from a primary representation and an optional companion,
/// read from an offer or from disk. Blocking: images are decoded here.
fn assemble(kind: Planned, parts: Vec<Vec<u8>>) -> Option<Content> {
    let mut parts = parts.into_iter();
    let primary = parts.next()?;
    let companion = parts.next();
    Some(match kind {
        Planned::Text => Content::Text {
            text: text(primary)?,
            html: companion.filter(|html| !html.is_empty()).map(Arc::from),
        },
        Planned::Image => Content::Image {
            image: Image::decode(primary)?,
            text: companion.and_then(text),
        },
        Planned::Files { gnome } => Content::Files(Files::parse(&primary, gnome)?),
    })
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub saved: Arc<Saved>,
    pub loaded: bool,
    pub history: Vec<Entry>,
    pub status: Option<String>,
    pub load_error: Option<String>,
}

#[derive(Debug)]
pub struct Runtime {
    pub view: Arc<Snapshot>,
    pub saving: bool,
    saved_epoch: u64,
    /// Retires observations made under earlier recording options.
    epoch: u64,
    next_id: u64,
    capture_since: Instant,
    /// Started when recording first turns on; it also serves restored entries.
    clipboard: Option<Clipboard>,
    /// Stored history still to merge, while persistence is on.
    restore: Restore,
    /// Started when history is first stored or erased.
    writer: Option<store::Writer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restore {
    Pending,
    Done,
}

/// Whether history is kept on disk under these options.
fn persisted(options: Options) -> bool {
    options.recording && options.persist
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            view: Arc::new(Snapshot::default()),
            saving: false,
            saved_epoch: 0,
            epoch: 0,
            next_id: 0,
            capture_since: Instant::now(),
            clipboard: None,
            restore: Restore::Pending,
            writer: None,
        }
    }
}

impl Runtime {
    pub fn load(&mut self, change: SavedChange) {
        if change.epoch != self.saved_epoch {
            return;
        }
        match change.result {
            Ok(saved) => self.commit(saved),
            Err(error) => Arc::make_mut(&mut self.view).load_error = Some(error),
        }
    }

    pub fn commit_save(&mut self, saved: Saved) {
        // Restart the reader so a queued snapshot cannot undo a local save.
        self.saved_epoch = self.saved_epoch.wrapping_add(1);
        self.commit(saved);
    }

    fn commit(&mut self, saved: Saved) {
        if self.view.loaded && self.view.load_error.is_none() && *self.view.saved == saved {
            return;
        }
        let view = Arc::make_mut(&mut self.view);
        let first = !view.loaded;
        view.loaded = true;
        view.load_error = None;
        let previous = view.saved.options();
        let next = saved.options();
        if (previous.recording, previous.images) != (next.recording, next.images) {
            self.epoch = self.epoch.wrapping_add(1);
            view.status = None;
        }
        if !next.recording {
            view.history.clear();
        } else if !next.images {
            view.history
                .retain(|entry| !matches!(entry.content, Content::Image { .. }));
        }
        trim_history(&mut view.history, next);
        view.saved = Arc::new(saved);
        if next.recording && self.clipboard.is_none() {
            self.start();
        }
        if persisted(next) {
            if !first && !persisted(previous) {
                // Turned on mid-session: keep what is already recorded.
                self.restore = Restore::Done;
            }
            self.persist();
        } else {
            // Also removes a store left while the Shell was not running.
            self.restore = Restore::Done;
            if (first || persisted(previous))
                && let Some(writer) = self.writer()
            {
                writer.erase();
            }
        }
    }

    #[cfg(not(test))]
    fn writer(&mut self) -> Option<&store::Writer> {
        if self.writer.is_none() {
            let started = canopa_launcher::clipboard::history_path()
                .map_err(std::io::Error::other)
                .and_then(store::Writer::start);
            match started {
                Ok(writer) => self.writer = Some(writer),
                Err(error) => tracing::warn!(%error, "could not start the clipboard history store"),
            }
        }
        self.writer.as_ref()
    }
    /// Tests never touch the disk; the store has its own tests.
    #[cfg(test)]
    fn writer(&mut self) -> Option<&store::Writer> {
        self.writer.as_ref()
    }

    /// Stores the current history when it is kept on disk.
    fn persist(&mut self) {
        if !persisted(self.view.saved.options()) || self.restore == Restore::Pending {
            return;
        }
        let entries: Arc<[_]> = self
            .view
            .history
            .iter()
            .map(|entry| (entry.id, entry.content.clone()))
            .collect();
        if let Some(writer) = self.writer() {
            writer.save(entries);
        }
    }

    #[cfg(not(test))]
    fn start(&mut self) {
        match Clipboard::start(canopa_clipboard::Options::new("shell-clipboard")) {
            Ok(clipboard) => self.clipboard = Some(clipboard),
            Err(error) => {
                Arc::make_mut(&mut self.view).status = Some(fl!(
                    "shell-clipboard-unavailable",
                    error = error.to_string()
                ));
            }
        }
    }
    #[cfg(test)]
    fn start(&mut self) {}

    pub fn clear(&mut self) {
        Arc::make_mut(&mut self.view).history.clear();
        self.capture_since = Instant::now();
        // Stored entries not merged yet are cleared too.
        self.restore = Restore::Done;
        self.persist();
    }

    pub fn forget(&mut self, id: u64) {
        Arc::make_mut(&mut self.view)
            .history
            .retain(|entry| entry.id != id);
        self.capture_since = Instant::now();
        self.persist();
    }

    /// Restores an entry as the selection, served by the Shell, and moves it first.
    pub fn copy(&mut self, id: u64) -> Option<impl Future<Output = Result<(), String>> + use<>> {
        let view = Arc::make_mut(&mut self.view);
        let position = view.history.iter().position(|entry| entry.id == id)?;
        let mut entry = view.history.remove(position);
        entry.received = Instant::now();
        let pending = self
            .clipboard
            .as_ref()
            .ok_or(Error::Stopped)
            .and_then(|clipboard| clipboard.publish(Source::Payload(entry.content.payload())));
        view.history.insert(0, entry);
        self.persist();
        Some(async move {
            answer(pending)
                .await
                .map(drop)
                .map_err(|_| fl!("shell-clipboard-copy-failed"))
        })
    }

    pub fn observe(&mut self, event: Observation) {
        let options = self.view.saved.options();
        if !options.recording || event.epoch != self.epoch {
            return;
        }
        match event.kind {
            Observed::Content { content, received } if received >= self.capture_since => {
                let view = Arc::make_mut(&mut self.view);
                view.status = None;
                let history = &mut view.history;
                let entry = match history.iter().position(|entry| entry.content == content) {
                    Some(position) if history[position].received >= received => return,
                    Some(position) => Entry {
                        received,
                        ..history.remove(position)
                    },
                    None => {
                        self.next_id += 1;
                        Entry::new(self.next_id, content, received)
                    }
                };
                // Image decoding can finish after a newer copy was observed.
                let position = history.partition_point(|entry| entry.received > received);
                history.insert(position, entry);
                trim_history(history, options);
                self.persist();
            }
            Observed::Restored(contents) if self.restore == Restore::Pending => {
                self.restore = Restore::Done;
                self.merge(contents, options);
            }
            Observed::Status(value) if self.view.status != value => {
                Arc::make_mut(&mut self.view).status = value;
            }
            Observed::Restart => {
                // The worker stopped; a fresh one gets a fresh subscription.
                self.clipboard = None;
                self.epoch = self.epoch.wrapping_add(1);
                self.start();
            }
            _ => {}
        }
    }

    /// Adds stored entries below everything copied since the Shell started.
    fn merge(&mut self, contents: Vec<Content>, options: Options) {
        let view = Arc::make_mut(&mut self.view);
        let history = &mut view.history;
        let oldest = history
            .last()
            .map_or_else(Instant::now, |entry| entry.received);
        let mut older = oldest;
        // Stored entries are distinct; only copies made since startup can repeat them.
        let fresh = history.len();
        for content in contents {
            if (!options.images && matches!(content, Content::Image { .. }))
                || history[..fresh]
                    .iter()
                    .any(|entry| entry.content == content)
            {
                continue;
            }
            older = older.checked_sub(Duration::from_millis(1)).unwrap_or(older);
            self.next_id += 1;
            history.push(Entry::new(self.next_id, content, older));
        }
        trim_history(history, options);
        self.persist();
    }

    pub fn subscription(&self) -> iced::Subscription<Observation> {
        let options = self.view.saved.options();
        match &self.clipboard {
            Some(clipboard) if options.recording => iced::Subscription::run_with(
                Capture {
                    epoch: self.epoch,
                    images: options.images,
                    restore: persisted(options) && self.restore == Restore::Pending,
                    clipboard: clipboard.clone(),
                },
                watch,
            ),
            _ => iced::Subscription::none(),
        }
    }
}

fn trim_history(history: &mut Vec<Entry>, options: Options) {
    let mut used = 0;
    history.retain(|entry| {
        used += entry.content.memory();
        used <= options.memory_mib as usize * 1024 * 1024
    });
    history.truncate(options.max_entries);
}

/// Subscription identity: a new epoch or image option restarts capture.
#[derive(Clone)]
struct Capture {
    epoch: u64,
    images: bool,
    /// Read the stored history before watching.
    restore: bool,
    clipboard: Clipboard,
}
impl std::hash::Hash for Capture {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.epoch, self.images, self.restore).hash(state);
    }
}

#[derive(Clone, Debug)]
pub struct Observation {
    epoch: u64,
    kind: Observed,
}

#[derive(Clone, Debug)]
enum Observed {
    /// `received` is when the selection change was seen, before reading it.
    Content {
        content: Content,
        received: Instant,
    },
    Status(Option<String>),
    Restart,
    /// Stored history, newest first.
    Restored(Vec<Content>),
}

/// Reads each new selection that another client owns.
fn watch(key: &Capture) -> impl iced::futures::Stream<Item = Observation> + use<> {
    let Capture {
        epoch,
        images,
        restore,
        clipboard,
    } = key.clone();
    iced::stream::channel(
        2,
        move |mut out: iced::futures::channel::mpsc::Sender<Observation>| async move {
            let send = |kind| Observation { epoch, kind };
            if restore {
                let stored = tokio::task::spawn_blocking(|| {
                    let directory = canopa_launcher::clipboard::history_path()
                        .map_err(std::io::Error::other)?;
                    store::load(&directory)
                })
                .await
                .unwrap_or_else(|error| Err(std::io::Error::other(error)))
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "could not read the stored clipboard history");
                    Vec::new()
                });
                if out.send(send(Observed::Restored(stored))).await.is_err() {
                    return;
                }
            }
            let mut changes = clipboard.changes();
            let mut seen = None;
            loop {
                let snapshot = changes.borrow_and_update().clone();
                if let Some(error) = snapshot.error {
                    let status = fl!("shell-clipboard-unavailable", error = error.to_string());
                    if out.send(send(Observed::Status(Some(status)))).await.is_ok() {
                        tokio::time::sleep(Duration::from_secs(4)).await;
                        let _ = out.send(send(Observed::Restart)).await;
                    }
                    return;
                }
                if snapshot.ready && seen != Some(snapshot.generation) {
                    seen = Some(snapshot.generation);
                    let received = Instant::now();
                    let plan = (snapshot.owner.is_none() && !snapshot.invalid)
                        .then(|| plan(&snapshot.types, images))
                        .flatten();
                    if let Some(plan) = plan
                        && let Some(content) = capture(&clipboard, snapshot.generation, plan).await
                        && out
                            .send(send(Observed::Content { content, received }))
                            .await
                            .is_err()
                    {
                        return;
                    }
                }
                if changes.changed().await.is_err() {
                    return;
                }
            }
        },
    )
}

#[derive(Clone, Debug)]
pub struct SavedChange {
    epoch: u64,
    result: Result<Saved, String>,
}

impl Runtime {
    #[cfg(test)]
    pub fn saved_subscription(&self) -> iced::Subscription<SavedChange> {
        iced::Subscription::none()
    }

    #[cfg(not(test))]
    pub fn saved_subscription(&self) -> iced::Subscription<SavedChange> {
        iced::Subscription::run_with(self.saved_epoch, saved_changes)
    }
}

#[cfg(not(test))]
fn saved_changes(epoch: &u64) -> impl iced::futures::Stream<Item = SavedChange> + use<> {
    use std::os::unix::fs::MetadataExt;
    let epoch = *epoch;
    iced::stream::channel(
        1,
        move |mut out: iced::futures::channel::mpsc::Sender<SavedChange>| async move {
            let path = match canopa_launcher::clipboard::path() {
                Ok(path) => path,
                Err(error) => {
                    let _ = out
                        .send(SavedChange {
                            epoch,
                            result: Err(error),
                        })
                        .await;
                    return;
                }
            };
            // Watched before the first read, so no change falls between them.
            let mut files =
                canopa_shell::file_events::FileEvents::new(canopa_file::watch::entries(&path));
            let mut previous = None;
            loop {
                let path = path.clone();
                let next = tokio::task::spawn_blocking(move || {
                    let fingerprint = std::fs::symlink_metadata(&path)
                        .map(|meta| {
                            (
                                meta.dev(),
                                meta.ino(),
                                meta.len(),
                                meta.ctime(),
                                meta.ctime_nsec(),
                            )
                        })
                        .map_err(|error| error.kind());
                    if previous == Some(fingerprint) {
                        return None;
                    }
                    Some((fingerprint, Saved::load(&path)))
                })
                .await;
                match next {
                    Ok(Some((fingerprint, result))) => {
                        previous = Some(fingerprint);
                        if out.send(SavedChange { epoch, result }).await.is_err() {
                            return;
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {
                        let _ = out
                            .send(SavedChange {
                                epoch,
                                result: Err(fl!("shell-clipboard-preferences-stopped")),
                            })
                            .await;
                        return;
                    }
                }
                files.changed().await;
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Text {
        Text::new(value.to_owned()).unwrap()
    }
    fn types(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }
    fn recording(images: bool, max_entries: usize) -> (Runtime, Saved) {
        recording_with(images, max_entries, false)
    }
    fn recording_with(images: bool, max_entries: usize, persist: bool) -> (Runtime, Saved) {
        let mut runtime = Runtime::default();
        let mut saved = Saved::default();
        saved.set_options(Options {
            recording: true,
            images,
            max_entries,
            memory_mib: 64,
            persist,
        });
        runtime.commit(saved.clone());
        (runtime, saved)
    }
    fn observed(runtime: &Runtime, content: Content, received: Instant) -> Observation {
        Observation {
            epoch: runtime.epoch,
            kind: Observed::Content { content, received },
        }
    }
    fn plain(value: &str) -> Content {
        Content::Text {
            text: text(value),
            html: None,
        }
    }

    #[test]
    fn each_copy_becomes_one_entry_of_the_richest_kept_kind() {
        let browser_image = types(&["text/html", "image/png"]);
        let image = plan(&browser_image, true).unwrap();
        assert_eq!(image.kind, Planned::Image);
        assert_eq!(image.parts, [("image/png", image_data::MAX_BYTES)]);
        // HTML alone is never kept as text.
        assert_eq!(plan(&browser_image, false), None);

        let formatted = types(&["text/html", "text/plain", "text/plain;charset=utf-8"]);
        assert_eq!(
            plan(&formatted, true),
            Some(Plan {
                kind: Planned::Text,
                parts: vec![("text/plain;charset=utf-8", TEXT_BYTES), (HTML, HTML_BYTES)],
            })
        );
        let screenshot = types(&["UTF8_STRING", "image/webp"]);
        assert_eq!(
            plan(&screenshot, true).unwrap().parts,
            [
                ("image/webp", image_data::MAX_BYTES),
                ("UTF8_STRING", TEXT_BYTES)
            ]
        );
        let files = types(&["text/plain", GNOME, "image/png"]);
        assert_eq!(
            plan(&files, true).unwrap(),
            Plan {
                kind: Planned::Files { gnome: true },
                parts: vec![(GNOME, FILE_BYTES)],
            }
        );
        assert_eq!(plan(&types(&["text/plain", SENSITIVE]), true), None);
        assert_eq!(plan(&types(&["application/x-private"]), true), None);
    }

    fn restored(runtime: &Runtime, contents: Vec<Content>) -> Observation {
        Observation {
            epoch: runtime.epoch,
            kind: Observed::Restored(contents),
        }
    }
    fn texts(runtime: &Runtime) -> Vec<&str> {
        runtime
            .view
            .history
            .iter()
            .map(|entry| match &entry.content {
                Content::Text { text, .. } => text.as_str(),
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn search_ignores_case_and_finds_images_by_english_name() {
        let entry = Entry::new(1, plain("Invoice Footer"), Instant::now());
        assert!(entry.matches("invoice FOOTER"));
        assert!(entry.matches(""));
        assert!(!entry.matches("invoice header"));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(4, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = Content::Image {
            image: Image::decode(png.into_inner()).unwrap(),
            text: Text::new("Caption".into()),
        };
        let entry = Entry::new(2, image, Instant::now());
        assert!(entry.matches("image png"));
        assert!(entry.matches("caption"));
    }

    #[test]
    fn history_stops_at_its_memory_budget() {
        let (mut runtime, mut saved) = recording_with(false, 10_000, false);
        let mut options = saved.options();
        options.memory_mib = 8;
        saved.set_options(options);
        runtime.commit(saved);
        let body = "x".repeat(TEXT_BYTES - 8);
        for index in 0..600 {
            let content = plain(&format!("{index:05}{body}"));
            runtime.observe(observed(&runtime, content, Instant::now()));
        }
        let used: usize = runtime
            .view
            .history
            .iter()
            .map(|entry| entry.content.memory())
            .sum();
        assert!(runtime.view.history.len() < 600);
        assert!(used <= 8 * 1024 * 1024);
        // The newest copies are the ones kept.
        assert!(texts(&runtime)[0].starts_with("00599"));
    }

    #[test]
    fn stored_history_merges_once_below_copies_made_since_start() {
        let (mut runtime, _) = recording_with(false, 8, true);
        runtime.observe(observed(&runtime, plain("fresh"), Instant::now()));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let image = Content::Image {
            image: Image::decode(bytes.into_inner()).unwrap(),
            text: None,
        };
        let stored = vec![plain("fresh"), plain("older"), image, plain("oldest")];
        runtime.observe(restored(&runtime, stored.clone()));
        // Deduplicated, and images stay out while image capture is off.
        assert_eq!(texts(&runtime), ["fresh", "older", "oldest"]);
        let ids: std::collections::HashSet<_> =
            runtime.view.history.iter().map(|entry| entry.id).collect();
        assert_eq!(ids.len(), 3);
        runtime.observe(restored(&runtime, vec![plain("again")]));
        assert_eq!(texts(&runtime), ["fresh", "older", "oldest"]);
        // A later copy still goes first.
        runtime.observe(observed(&runtime, plain("newest"), Instant::now()));
        assert_eq!(texts(&runtime)[0], "newest");
    }

    #[test]
    fn clearing_or_not_persisting_skips_stored_history() {
        let (mut cleared, _) = recording_with(false, 8, true);
        cleared.clear();
        cleared.observe(restored(&cleared, vec![plain("stored")]));
        assert!(cleared.view.history.is_empty());

        let (mut memory_only, _) = recording(false, 8);
        memory_only.observe(restored(&memory_only, vec![plain("stored")]));
        assert!(memory_only.view.history.is_empty());
    }

    #[test]
    fn copied_files_restore_as_a_copy_with_their_original_uris() {
        let files = Files::parse(
            b"cut\nfile:///home/me/caf%C3%A9.txt\nfile:///home/me/notes\n",
            true,
        )
        .unwrap();
        assert_eq!(files.folder(), "/home/me");
        assert!(files.label().starts_with("café.txt"));
        let payload = files.payload();
        assert_eq!(
            &**payload.get(GNOME).unwrap(),
            b"copy\nfile:///home/me/caf%C3%A9.txt\nfile:///home/me/notes\n"
        );
        assert_eq!(
            &**payload.get(URIS).unwrap(),
            b"file:///home/me/caf%C3%A9.txt\r\nfile:///home/me/notes\r\n"
        );
        assert_eq!(
            Files::parse(b"# comment\r\nfile:///tmp/a\r\n", false).map(|files| files.label()),
            Some("a".into())
        );
        assert_eq!(Files::parse(b"https://example.com/a\r\n", false), None);
        assert_eq!(Files::parse(b"move\nfile:///tmp/a\n", true), None);
    }

    #[test]
    fn scripts_see_one_line_summaries_and_the_primary_type_first() {
        let formatted = Content::Text {
            text: text("bold\n\tline"),
            html: Some(Arc::from(&b"<b>bold</b>"[..])),
        };
        assert_eq!(formatted.summary(), "bold line");
        assert_eq!(formatted.types()[..2], ["text/plain;charset=utf-8", HTML]);
        assert_eq!(&*formatted.bytes(HTML).unwrap(), b"<b>bold</b>");
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(4, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = Content::Image {
            image: Image::decode(png.into_inner()).unwrap(),
            text: None,
        };
        assert_eq!(image.summary(), "image/png 4x2");
        assert_eq!(image.primary(), "image/png");
        let files =
            Content::Files(Files::parse(b"file:///tmp/a%0Ab\r\nfile:///tmp/c\r\n", false).unwrap());
        assert_eq!(files.summary(), "a b, c");
        assert_eq!(files.types(), [URIS, GNOME]);
    }

    #[test]
    fn restored_text_offers_every_text_type_after_its_html() {
        let content = Content::Text {
            text: text("bold"),
            html: Some(Arc::from(&b"<b>bold</b>"[..])),
        };
        let payload = content.payload();
        let offered: Vec<_> = payload.types().collect();
        assert_eq!(offered[0], HTML);
        assert_eq!(offered[1..], TEXT_TYPES);
        assert_eq!(&**payload.get("STRING").unwrap(), b"bold");
    }

    #[test]
    fn pending_saved_read_cannot_undo_local_save() {
        let mut runtime = Runtime::default();
        let older = SavedChange {
            epoch: runtime.saved_epoch,
            result: Ok(Saved::default()),
        };
        let mut enabled = Saved::default();
        enabled.edit(Edit::Recording(true)).unwrap();
        runtime.commit_save(enabled);
        runtime.load(older);
        assert!(runtime.view.saved.options().recording);
        runtime.load(SavedChange {
            epoch: runtime.saved_epoch,
            result: Ok(Saved::default()),
        });
        assert!(!runtime.view.saved.options().recording);
    }

    #[test]
    fn clear_and_disable_retire_pending_observations() {
        let (mut runtime, enabled) = recording(false, 8);
        let received = Instant::now();
        runtime.observe(observed(&runtime, plain("copied"), received));
        runtime.observe(observed(&runtime, plain("copied"), received));
        assert_eq!(runtime.view.history.len(), 1);
        runtime.clear();
        let before_clear = runtime
            .capture_since
            .checked_sub(Duration::from_nanos(1))
            .unwrap();
        runtime.observe(observed(&runtime, plain("copied"), before_clear));
        assert!(runtime.view.history.is_empty());
        runtime.observe(observed(&runtime, plain("copied"), Instant::now()));
        assert_eq!(runtime.view.history.len(), 1);
        let stale = observed(&runtime, plain("copied"), Instant::now());
        runtime.commit(Saved::default());
        runtime.commit(enabled);
        runtime.observe(stale);
        assert!(runtime.view.history.is_empty());
    }

    #[test]
    fn late_image_does_not_displace_newer_text_or_reappear_after_opt_out() {
        let (mut runtime, mut saved) = recording(true, 1);
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(4, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let image = Content::Image {
            image: Image::decode(bytes.into_inner()).unwrap(),
            text: None,
        };
        let image_received = Instant::now();
        runtime.observe(observed(
            &runtime,
            plain("newer text"),
            image_received + Duration::from_millis(1),
        ));
        let late_image = observed(&runtime, image, image_received);
        runtime.observe(late_image.clone());
        assert!(matches!(
            runtime.view.history[0].content,
            Content::Text { .. }
        ));
        assert_eq!(runtime.view.history.len(), 1);

        let options = saved.options();
        saved.set_options(Options {
            images: false,
            ..options
        });
        runtime.commit(saved.clone());
        saved.set_options(Options {
            max_entries: 2,
            ..options
        });
        runtime.commit(saved);
        runtime.observe(late_image);
        assert_eq!(runtime.view.history.len(), 1);
    }
}
