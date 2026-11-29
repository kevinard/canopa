//! File clipboard transport on Canopa's Wayland compositor, independent of Iced's
//! text clipboard. A `canopa-clipboard` worker owns the protocol and every pipe;
//! this layer encodes selections, keeps Cut remainders consistent and words errors.
use super::{GNOME, KDE, LIMIT, Selection, URIS};
use crate::transfers::TransferKind;
use canopa_clipboard::{Error, Options, Payload, Pending, Source, watch};
use std::{
    collections::BTreeSet,
    future::Future,
    io,
    sync::{Arc, Mutex},
};

/// A file selection this process published.
pub type Intent = canopa_clipboard::SourceId;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ready: bool,
    pub revision: u64,
    pub owned: Option<Intent>,
    pub has_files: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Received {
    pub selection: Selection,
    pub owned: Option<Intent>,
}

/// Resolves on every clipboard change while the worker runs.
pub struct Notices(watch::Receiver<canopa_clipboard::Snapshot>);
impl Notices {
    pub async fn next(&mut self) -> Option<()> {
        self.0.changed().await.ok()
    }
}

fn message(error: &Error) -> String {
    match error {
        Error::Unsupported => fl!("files-clipboard-unsupported"),
        Error::NoSeat => fl!("files-clipboard-no-seat"),
        Error::Silent => fl!("files-clipboard-compositor-silent"),
        Error::Disconnected => fl!("files-clipboard-disconnected"),
        Error::Starting => fl!("files-clipboard-starting"),
        Error::Stopped => fl!("files-clipboard-worker-stopped"),
        Error::Busy => fl!("files-clipboard-busy"),
        Error::Changed => fl!("files-clipboard-changed"),
        Error::Unavailable => fl!("files-clipboard-no-files"),
        Error::OwnerSilent => fl!("files-clipboard-owner-silent"),
        Error::TooLarge => fl!("files-clipboard-too-large"),
        Error::NotAccepted => fl!("files-clipboard-not-accepted-compositor"),
        Error::Replaced => fl!("files-clipboard-replaced"),
        other => other.to_string(),
    }
}

/// Queue failures are reported immediately; answers arrive through the future.
fn queued<T>(pending: Result<Pending<T>, Error>) -> io::Result<Pending<T>> {
    pending.map_err(|error| match error {
        Error::Busy => io::Error::other(fl!("files-clipboard-busy-unavailable")),
        error => io::Error::other(message(&error)),
    })
}
async fn answer<T>(pending: Pending<T>) -> Result<T, Error> {
    pending.await.unwrap_or(Err(Error::Stopped))
}

fn payload(selection: &Selection) -> io::Result<Payload> {
    Ok(Payload::default()
        .with(GNOME, selection.encode(GNOME)?)
        .with(URIS, selection.encode(URIS)?)
        .with(KDE, selection.encode(KDE)?))
}

#[derive(Clone)]
pub struct Clipboard {
    clipboard: canopa_clipboard::Clipboard,
    /// The last selection this process published, with Cut remainders applied.
    /// Reads of our own selection answer with it, preserving exact paths.
    published: Arc<Mutex<Option<(Intent, Selection)>>>,
}
impl Clipboard {
    /// Starts without performing display or filesystem I/O on the caller.
    pub fn start() -> io::Result<Self> {
        Ok(Self {
            clipboard: canopa_clipboard::Clipboard::start(Options::new("files-clipboard"))?,
            published: Arc::default(),
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        let snapshot = self.clipboard.snapshot();
        Snapshot {
            ready: snapshot.ready,
            revision: snapshot.generation,
            owned: snapshot.owner,
            has_files: snapshot.offers(GNOME) || snapshot.offers(URIS),
            error: snapshot.error.as_ref().map(message),
        }
    }
    pub fn take_notices(&self) -> Option<Notices> {
        Some(Notices(self.clipboard.changes()))
    }

    pub fn publish(
        &self,
        selection: Selection,
    ) -> io::Result<impl Future<Output = Result<Intent, String>> + Send + 'static> {
        let pending = queued(
            self.clipboard
                .publish(Source::Payload(payload(&selection)?)),
        )?;
        let published = self.published.clone();
        Ok(async move {
            let intent = answer(pending).await.map_err(|error| message(&error))?;
            *published.lock().unwrap_or_else(|e| e.into_inner()) = Some((intent, selection));
            Ok(intent)
        })
    }

    pub fn read(
        &self,
    ) -> io::Result<impl Future<Output = Result<Received, String>> + Send + 'static> {
        let snapshot = self.clipboard.snapshot();
        let parts = if !snapshot.ready {
            Err(Error::Starting)
        } else if snapshot.offers(GNOME) {
            Ok(vec![(GNOME.to_owned(), LIMIT)])
        } else if snapshot.offers(URIS) {
            let mut parts = vec![(URIS.to_owned(), LIMIT)];
            if snapshot.offers(KDE) {
                parts.push((KDE.to_owned(), 1));
            }
            Ok(parts)
        } else {
            Err(Error::Unavailable)
        };
        // Queue failures surface now; everything else answers through the future.
        let request = match parts {
            Ok(parts) => {
                let mime = parts[0].0.clone();
                Ok((
                    mime,
                    queued(self.clipboard.read(snapshot.generation, parts))?,
                ))
            }
            Err(error) => Err(error),
        };
        let published = self.published.clone();
        Ok(async move {
            let (mime, pending) = request.map_err(|error| message(&error))?;
            let read = answer(pending).await.map_err(|error| match error {
                Error::Busy => fl!("files-clipboard-busy-paste"),
                error => message(&error),
            })?;
            let own = published
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .filter(|(intent, _)| read.owner == Some(*intent));
            let selection = match own {
                Some((_, selection)) => selection,
                None => {
                    Selection::decode(&mime, &read.parts[0], read.parts.get(1).map(Vec::as_slice))
                        .map_err(|error| error.to_string())?
                }
            };
            Ok(Received {
                selection,
                owned: read.owner,
            })
        })
    }

    /// Updates data served by the original source, or destroys that source when
    /// empty. It never sets a new selection, so a newer owner cannot be replaced.
    /// Remainders intersect the currently served files: late partial results
    /// cannot reintroduce files already removed by another confirmed result.
    pub fn replace_cut(
        &self,
        intent: Intent,
        remaining: Option<Selection>,
    ) -> io::Result<impl Future<Output = Result<bool, String>> + Send + 'static> {
        enum Plan {
            Unowned,
            Unchanged,
            Update(Pending<bool>),
        }
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        let plan = match published
            .as_ref()
            .filter(|(owner, current)| *owner == intent && current.kind() == TransferKind::Move)
        {
            None => Plan::Unowned,
            Some((_, current)) => {
                let kept = match remaining {
                    Some(selection) if selection.kind() != TransferKind::Move => {
                        return Err(io::Error::other(
                            "Remaining Cut files must retain the Move action",
                        ));
                    }
                    Some(selection) => {
                        let proposed: BTreeSet<_> = selection.paths().iter().cloned().collect();
                        current.retaining(&proposed)
                    }
                    None => None,
                };
                if kept
                    .as_ref()
                    .is_some_and(|kept| kept.paths() == current.paths())
                {
                    Plan::Unchanged
                } else {
                    let update = kept.as_ref().map(payload).transpose()?;
                    // Queued under the lock, so concurrent remainders apply in order.
                    let pending = queued(self.clipboard.replace(intent, update))?;
                    *published = kept.map(|selection| (intent, selection));
                    Plan::Update(pending)
                }
            }
        };
        drop(published);
        Ok(async move {
            match plan {
                Plan::Unowned => Ok(false),
                Plan::Unchanged => Ok(true),
                Plan::Update(pending) => answer(pending).await.map_err(|error| message(&error)),
            }
        })
    }
}
