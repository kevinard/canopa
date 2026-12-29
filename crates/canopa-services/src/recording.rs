//! Which applications read the microphone, a camera or the screen. Behind the
//! `recording` feature, because it links libpipewire.
//!
//! - [`watch`] follows PipeWire's graph: every running stream that an input
//!   device, a camera or a screen capture feeds. Level meters and filters
//!   between a device and its reader don't count.
//! - [`watch_camera_devices`] covers programs that read `/dev/video*`
//!   themselves, without PipeWire, as browsers do by default.
//!
//! Both sleep until something changes. Neither opens a device or a stream.
//!
//! ```no_run
//! # async fn show() {
//! let mut watch = canopa_services::recording::watch();
//! while watch.changed().await.is_ok() {
//!     for recording in watch.borrow_and_update().iter() {
//!         println!("{:?}: {}", recording.kind, recording.application);
//!     }
//! }
//! # }
//! ```
mod devices;
mod graph;

pub use devices::watch_camera_devices;
pub use graph::{Watch, watch};

/// What is read, in the order indicators show it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Screen,
    Camera,
    Microphone,
}

/// One application reading one kind of source.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reader {
    /// The name it gives itself, such as `Firefox`.
    pub application: String,
    /// IDs and program names that may name its desktop entry, best first.
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recording {
    pub kind: Kind,
    pub reader: Reader,
    /// The PipeWire node it reads; `None` for a device opened directly.
    pub source: Option<u32>,
}

impl std::ops::Deref for Recording {
    type Target = Reader;
    fn deref(&self) -> &Reader {
        &self.reader
    }
}

/// The program running as `pid`: its name, and its sandbox's application ID.
/// `None` once it is gone.
pub fn program(pid: u32) -> Option<Reader> {
    let process = std::path::PathBuf::from(format!("/proc/{pid}"));
    let executable = std::fs::read_link(process.join("exe")).ok();
    let name = executable
        .as_deref()
        .and_then(|path| path.file_name())
        .map(|name| {
            name.to_string_lossy()
                .trim_end_matches(" (deleted)")
                .to_owned()
        })
        .or_else(|| {
            let name = std::fs::read_to_string(process.join("comm")).ok()?;
            Some(name.trim_end().to_owned())
        })?;
    let sandbox = std::fs::read_to_string(process.join("root/.flatpak-info"))
        .ok()
        .and_then(|info| {
            info.lines()
                .find_map(|line| line.strip_prefix("name=").map(str::to_owned))
        });
    Some(Reader {
        ids: sandbox.into_iter().chain([name.clone()]).collect(),
        application: name,
    })
}
