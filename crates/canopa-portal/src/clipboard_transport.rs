//! Private clipboard transport for a consented session. This module does not
//! authorize access or expose a portal interface: the owning session must do so.
//! One `canopa-clipboard` worker owns the privileged connection and every
//! revocable transfer pipe; remote sources are forwarded transfer by transfer.
use crate::clipboard::{validate_mime, validate_types};
use canopa_clipboard::{Clipboard, Error, Options, Pending, Source};
use std::{os::fd::OwnedFd, time::Duration};
use tokio::sync::{mpsc as asynchronous, watch};

pub(crate) use canopa_clipboard::{Revoker, Serials, Snapshot, Transfer};

#[cfg(test)]
mod tests;

const STARTUP: Duration = canopa_clipboard::DEADLINE;

async fn answer<T>(pending: Result<Pending<T>, Error>) -> anyhow::Result<T> {
    Ok(pending?.await.unwrap_or(Err(Error::Stopped))?)
}

/// Non-clonable ownership of one consented session's clipboard connection.
pub struct Bridge {
    clipboard: Clipboard,
    revoker: Revoker,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.revoker.revoke();
    }
}
impl Bridge {
    /// Open a separate named display connection, pinned to the compositor PID
    /// already verified by the owning portal. Never consumes WAYLAND_SOCKET.
    pub(crate) async fn start_scoped(
        compositor_pid: u32,
        serials: Serials,
        mut cancelled: watch::Receiver<bool>,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(!*cancelled.borrow(), "Clipboard startup cancelled");
        anyhow::ensure!(compositor_pid != 0, "Invalid clipboard compositor PID");
        let clipboard = Clipboard::start(Options {
            compositor_pid: Some(compositor_pid),
            serials,
            ..Options::new("portal-clipboard")
        })?;
        let bridge = Self {
            revoker: clipboard.revoker()?,
            clipboard,
        };
        let mut snapshots = bridge.clipboard.changes();
        let opening = tokio::time::timeout(STARTUP + Duration::from_secs(1), async {
            loop {
                let current = snapshots.borrow_and_update().clone();
                if let Some(error) = current.error {
                    return Err(anyhow::Error::from(error));
                }
                if current.ready {
                    return Ok(());
                }
                snapshots.changed().await?;
            }
        });
        let result = tokio::select! {biased;
            _=async {while !*cancelled.borrow() {if cancelled.changed().await.is_err() {break;}}}=>Err(anyhow::anyhow!("Clipboard startup cancelled")),
            result=opening=>result.map_err(anyhow::Error::from).and_then(|value|value),
        };
        if let Err(error) = result {
            bridge.stop().await?;
            return Err(error);
        }
        Ok(bridge)
    }
    pub(crate) fn revoker(&self) -> std::io::Result<Revoker> {
        self.clipboard.revoker()
    }
    /// An offer beyond the metadata limits ends the session: its consumer
    /// treats an invalid snapshot like a closed one.
    pub fn snapshots(&self) -> watch::Receiver<Snapshot> {
        self.clipboard.changes()
    }
    pub fn take_transfers(&mut self) -> Option<asynchronous::Receiver<Transfer>> {
        self.clipboard.take_transfers()
    }
    /// Publishes the remote peer's types; an empty list clears the selection.
    pub async fn publish(&self, mime_types: Vec<String>) -> anyhow::Result<()> {
        validate_types(&mime_types)?;
        let result = if mime_types.is_empty() {
            answer(self.clipboard.clear()).await
        } else {
            answer(self.clipboard.publish(Source::Forwarded(mime_types)))
                .await
                .map(drop)
        };
        // An unresponsive compositor ends the session rather than leaving a
        // selection in an unknown state.
        if let Err(error) = &result
            && error.downcast_ref::<Error>() == Some(&Error::NotAccepted)
        {
            self.revoker.revoke();
        }
        result
    }
    /// The caller must pass the generation it authorized; replacement is an error.
    pub async fn read(&self, generation: u64, mime_type: String) -> anyhow::Result<OwnedFd> {
        validate_mime(&mime_type)?;
        answer(self.clipboard.stream(generation, mime_type)).await
    }
    pub async fn write(&self, serial: u32) -> anyhow::Result<OwnedFd> {
        answer(self.clipboard.write(serial)).await
    }
    pub async fn write_done(&self, serial: u32, success: bool) -> anyhow::Result<()> {
        answer(self.clipboard.write_done(serial, success)).await
    }
    pub async fn stop(self) -> anyhow::Result<()> {
        let clipboard = self.clipboard.clone();
        drop(self);
        Ok(tokio::time::timeout(Duration::from_secs(2), clipboard.stop()).await??)
    }
}
