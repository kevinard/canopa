//! Clipboard access through `ext-data-control-v1` on a private Wayland connection.
//!
//! One worker thread owns the connection, the current offer, every source this
//! process published and every transfer pipe. Callers queue requests through
//! [`Clipboard`] and observe the selection through [`Snapshot`]s.
//!
//! Each published source also offers a private marker type, so a caller can tell
//! its own selection from one set by any other client, including another Canopa
//! process. Markers never appear in [`Snapshot::types`].
//!
//! Sources either serve in-memory [`Payload`]s, or forward every paste request to
//! the caller as a [`Transfer`] (the portal streams them from a remote peer).
use std::{
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::sync::mpsc as asynchronous;
pub use tokio::sync::watch;

mod transfer;
mod worker;

/// Prefix of the private ownership marker every source offers.
pub const MARKER_PREFIX: &str = "application/x-canopa-owner-";
/// Offers with more types, or with longer or malformed names, are [`Snapshot::invalid`].
pub const MAX_TYPES: usize = 128;
pub const MAX_MIME_BYTES: usize = 256;
/// Concurrent pipes (reads, streams and writes) per worker.
pub const MAX_TRANSFERS: usize = 16;
/// Deadline for startup, publication and every in-memory transfer.
pub const DEADLINE: Duration = Duration::from_secs(5);

/// Clipboard failures. Consumers map them to their own localized messages.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("The compositor supports neither ext-data-control-v1 nor wlr-data-control")]
    Unsupported,
    #[error("No Wayland input seat is available")]
    NoSeat,
    #[error("The clipboard requires an unambiguous Wayland seat")]
    AmbiguousSeat,
    #[error("The clipboard's Wayland seat or manager disappeared")]
    Removed,
    #[error("The clipboard display belongs to another compositor")]
    ForeignCompositor,
    #[error("The compositor did not respond while starting the clipboard")]
    Silent,
    #[error("The Wayland clipboard was disconnected")]
    Disconnected,
    #[error("The clipboard is starting")]
    Starting,
    #[error("The clipboard stopped")]
    Stopped,
    #[error("The clipboard is busy")]
    Busy,
    #[error("The clipboard changed")]
    Changed,
    #[error("The clipboard format is unavailable")]
    Unavailable,
    #[error("The clipboard owner did not respond")]
    OwnerSilent,
    #[error("The clipboard data is too large")]
    TooLarge,
    #[error("The compositor did not accept the selection")]
    NotAccepted,
    #[error("The clipboard was replaced")]
    Replaced,
    #[error("Invalid clipboard metadata")]
    InvalidMetadata,
    #[error("Unknown or expired clipboard transfer")]
    UnknownTransfer,
    #[error("Clipboard identities exhausted")]
    Exhausted,
    #[error("{0}")]
    Io(String),
}
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
impl From<rustix::io::Errno> for Error {
    fn from(error: rustix::io::Errno) -> Self {
        io::Error::from(error).into()
    }
}

/// A source published by one worker. Unique across workers and processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId {
    nonce: u128,
    sequence: u64,
}
impl SourceId {
    fn marker(self) -> String {
        format!("{MARKER_PREFIX}{:032x}-{}", self.nonce, self.sequence)
    }
}

/// Representations served from memory, in the order they are offered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Payload(Vec<(String, Arc<[u8]>)>);
impl Payload {
    /// Adds a representation; a type already present keeps its first bytes.
    pub fn with(mut self, mime: impl Into<String>, bytes: impl Into<Arc<[u8]>>) -> Self {
        let mime = mime.into();
        if self.get(&mime).is_none() {
            self.0.push((mime, bytes.into()));
        }
        self
    }
    pub fn get(&self, mime: &str) -> Option<&Arc<[u8]>> {
        self.0
            .iter()
            .find_map(|(offered, bytes)| (offered == mime).then_some(bytes))
    }
    pub fn types(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(mime, _)| mime.as_str())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a published source serves.
#[derive(Clone, Debug)]
pub enum Source {
    Payload(Payload),
    /// Offers these types and hands each paste request to the caller as a [`Transfer`].
    Forwarded(Vec<String>),
}
impl Source {
    fn types(&self) -> Vec<String> {
        match self {
            Self::Payload(payload) => payload.types().map(str::to_owned).collect(),
            Self::Forwarded(types) => types.clone(),
        }
    }
}

/// The current selection as the worker last saw it.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ready: bool,
    /// Increases on every selection change.
    pub generation: u64,
    /// Whether any client holds the selection.
    pub offered: bool,
    /// Offered types in offer order, without ownership markers. Empty when invalid.
    pub types: Arc<[String]>,
    /// The offer exceeded the metadata limits.
    pub invalid: bool,
    /// This worker's source, while it is the selection.
    pub owner: Option<SourceId>,
    pub error: Option<Error>,
}
impl Snapshot {
    pub fn offers(&self, mime: &str) -> bool {
        self.types.iter().any(|offered| offered == mime)
    }
}

/// Bytes read from one offer: one part per requested type, in request order.
#[derive(Clone, Debug)]
pub struct Read {
    pub generation: u64,
    /// This worker's source, if it still held the selection when the read finished.
    pub owner: Option<SourceId>,
    pub parts: Vec<Vec<u8>>,
}

/// A paste request for a [`Source::Forwarded`] source.
#[derive(Debug)]
pub struct Transfer {
    pub generation: u64,
    pub serial: u32,
    pub mime: String,
}

/// Forwarded-transfer serials. Workers that share them never reuse a serial,
/// so a replacement worker cannot alias a transfer of the one it replaced.
#[derive(Clone)]
pub struct Serials(Arc<AtomicU32>);
impl Default for Serials {
    /// The process-wide sequence.
    fn default() -> Self {
        static SEQUENCE: std::sync::OnceLock<Arc<AtomicU32>> = std::sync::OnceLock::new();
        Self(SEQUENCE.get_or_init(|| Arc::new(AtomicU32::new(0))).clone())
    }
}
impl Serials {
    /// A private sequence starting after `last`.
    pub fn starting_after(last: u32) -> Self {
        Self(Arc::new(AtomicU32::new(last)))
    }
    fn next(&self) -> Option<u32> {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                value.checked_add(1)
            })
            .ok()
            .map(|value| value + 1)
    }
}

pub struct Options {
    /// Worker thread name.
    pub name: &'static str,
    /// Only connect to a display served by this process.
    pub compositor_pid: Option<u32>,
    pub serials: Serials,
}
impl Options {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            compositor_pid: None,
            serials: Serials::default(),
        }
    }
}

/// Resolves with the worker's answer; the worker always answers before stopping.
pub type Pending<T> = futures_channel::oneshot::Receiver<Result<T, Error>>;
type Reply<T> = futures_channel::oneshot::Sender<Result<T, Error>>;

enum Request {
    Publish(Source, Reply<SourceId>),
    Clear(Reply<()>),
    Read {
        generation: u64,
        parts: Vec<(String, usize)>,
        reply: Reply<Read>,
    },
    Stream {
        generation: u64,
        mime: String,
        reply: Reply<OwnedFd>,
    },
    Replace {
        id: SourceId,
        payload: Option<Payload>,
        reply: Reply<bool>,
    },
    Write {
        serial: u32,
        reply: Reply<OwnedFd>,
    },
    Done {
        serial: u32,
        success: bool,
        reply: Reply<()>,
    },
}
impl Request {
    fn reject(self, error: Error) {
        match self {
            Self::Publish(_, reply) => drop(reply.send(Err(error))),
            Self::Clear(reply) | Self::Done { reply, .. } => drop(reply.send(Err(error))),
            Self::Read { reply, .. } => drop(reply.send(Err(error))),
            Self::Stream { reply, .. } | Self::Write { reply, .. } => drop(reply.send(Err(error))),
            Self::Replace { reply, .. } => drop(reply.send(Err(error))),
        }
    }
}

/// Stops a worker from any thread, closing every pipe it still owns.
pub struct Revoker {
    closing: Arc<AtomicBool>,
    wake: UnixStream,
}
impl Revoker {
    pub fn revoke(&self) {
        self.closing.store(true, Ordering::Release);
        let _ = (&self.wake).write(&[1]);
    }
}

struct Handle {
    sender: mpsc::SyncSender<Request>,
    revoker: Revoker,
    snapshots: watch::Receiver<Snapshot>,
    transfers: Mutex<Option<asynchronous::Receiver<Transfer>>>,
    finished: Mutex<Option<futures_channel::oneshot::Receiver<Result<(), Error>>>>,
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.revoker.revoke();
    }
}

/// A clipboard worker. Clones share it; it stops when the last clone is dropped.
#[derive(Clone)]
pub struct Clipboard(Arc<Handle>);
impl std::fmt::Debug for Clipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clipboard").finish_non_exhaustive()
    }
}
impl Clipboard {
    /// Spawns the worker without performing display I/O on the caller. Never
    /// consumes `WAYLAND_SOCKET`, which may belong to the caller's toolkit.
    pub fn start(options: Options) -> io::Result<Self> {
        let (wake, reader) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        reader.set_nonblocking(true)?;
        let (sender, receiver) = mpsc::sync_channel(16);
        let (snapshots, changes) = watch::channel(Snapshot::default());
        let (events, transfers) = asynchronous::channel(MAX_TRANSFERS);
        let (finished, completion) = futures_channel::oneshot::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let stopping = closing.clone();
        std::thread::Builder::new()
            .name(options.name.into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker::run(&options, &receiver, reader, &snapshots, events, &stopping)
                }))
                .unwrap_or(Err(Error::Stopped));
                let error = result.as_ref().err().cloned().unwrap_or(Error::Stopped);
                snapshots.send_modify(|snapshot| {
                    snapshot.ready = false;
                    snapshot.owner = None;
                    snapshot.error = Some(error.clone());
                });
                for request in receiver.try_iter() {
                    request.reject(error.clone());
                }
                let _ = finished.send(result);
            })?;
        Ok(Self(Arc::new(Handle {
            sender,
            revoker: Revoker { closing, wake },
            snapshots: changes,
            transfers: Mutex::new(Some(transfers)),
            finished: Mutex::new(Some(completion)),
        })))
    }

    pub fn snapshot(&self) -> Snapshot {
        self.0.snapshots.borrow().clone()
    }
    /// Marks every new snapshot as changed.
    pub fn changes(&self) -> watch::Receiver<Snapshot> {
        self.0.snapshots.clone()
    }
    /// Paste requests for forwarded sources. Available once.
    pub fn take_transfers(&self) -> Option<asynchronous::Receiver<Transfer>> {
        self.0
            .transfers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
    pub fn revoker(&self) -> io::Result<Revoker> {
        Ok(Revoker {
            closing: self.0.revoker.closing.clone(),
            wake: self.0.revoker.wake.try_clone()?,
        })
    }

    fn request<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Result<Pending<T>, Error> {
        if self.0.revoker.closing.load(Ordering::Acquire) {
            return Err(Error::Stopped);
        }
        let (reply, pending) = futures_channel::oneshot::channel();
        self.0
            .sender
            .try_send(request(reply))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => Error::Busy,
                mpsc::TrySendError::Disconnected(_) => Error::Stopped,
            })?;
        let _ = (&self.0.revoker.wake).write(&[1]);
        Ok(pending)
    }

    /// Takes the selection. Resolves once the compositor shows this source as
    /// the selection, or with [`Error::Replaced`] if another selection won.
    pub fn publish(&self, source: Source) -> Result<Pending<SourceId>, Error> {
        self.request(|reply| Request::Publish(source, reply))
    }
    /// Empties the selection.
    pub fn clear(&self) -> Result<Pending<()>, Error> {
        self.request(Request::Clear)
    }
    /// Reads each `(type, limit)` of the offer seen at `generation`. Fails with
    /// [`Error::Changed`] if the selection changes before every part arrives.
    pub fn read(
        &self,
        generation: u64,
        parts: Vec<(String, usize)>,
    ) -> Result<Pending<Read>, Error> {
        self.request(|reply| Request::Read {
            generation,
            parts,
            reply,
        })
    }
    /// Streams one type of the offer seen at `generation` into the returned pipe.
    /// The stream is revoked when the selection changes.
    pub fn stream(&self, generation: u64, mime: String) -> Result<Pending<OwnedFd>, Error> {
        self.request(|reply| Request::Stream {
            generation,
            mime,
            reply,
        })
    }
    /// Replaces the data of a payload source that still holds the selection, or
    /// destroys it with `None`. Never sets a new selection, so it cannot replace
    /// a newer owner. Resolves `false` if `id` no longer holds the selection.
    pub fn replace(&self, id: SourceId, payload: Option<Payload>) -> Result<Pending<bool>, Error> {
        self.request(|reply| Request::Replace { id, payload, reply })
    }
    /// Claims a forwarded transfer: write its bytes into the returned pipe.
    pub fn write(&self, serial: u32) -> Result<Pending<OwnedFd>, Error> {
        self.request(|reply| Request::Write { serial, reply })
    }
    /// Ends a claimed transfer. The peer sees end of file only after `success`.
    pub fn write_done(&self, serial: u32, success: bool) -> Result<Pending<()>, Error> {
        self.request(|reply| Request::Done {
            serial,
            success,
            reply,
        })
    }
    /// Stops the worker and waits for it to close the connection.
    pub async fn stop(self) -> Result<(), Error> {
        self.0.revoker.revoke();
        let finished = self
            .0
            .finished
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        match finished {
            Some(finished) => finished.await.unwrap_or(Err(Error::Stopped)),
            None => Ok(()),
        }
    }
}
