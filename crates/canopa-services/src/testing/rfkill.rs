//! A fake `/dev/rfkill`: a Unix socket that speaks the device's protocol, so
//! tests and harnesses switch airplane mode without touching real radios.
//! Point [`crate::rfkill::DEVICE_VARIABLE`] at [`FakeRfkill::path`].
//!
//! Like the device, each client first receives one `ADD` per radio, then a
//! `CHANGE` for each radio that a client's `CHANGE` or `CHANGE_ALL` switched.
use crate::rfkill::{ADD, CHANGE, CHANGE_ALL, Event, TYPE_ALL, TYPE_BLUETOOTH, TYPE_WLAN};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::broadcast,
};

/// Each radio: type and soft block, by index.
type Radios = Arc<Mutex<Vec<(u8, bool)>>>;

/// The fake. It serves until dropped.
pub struct FakeRfkill {
    pub path: PathBuf,
    radios: Radios,
    task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Drop for FakeRfkill {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeRfkill {
    /// One unblocked Wi-Fi and one unblocked Bluetooth radio. Needs a Tokio
    /// runtime.
    pub fn serve_demo() -> Self {
        Self::serve(&[(TYPE_WLAN, false), (TYPE_BLUETOOTH, false)])
    }

    /// Radios of these rfkill types and soft blocks, at indices from 0.
    pub(crate) fn serve(radios: &[(u8, bool)]) -> Self {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let path = dir.path().join("rfkill");
        let listener = UnixListener::bind(&path).expect("a socket");
        let radios: Radios = Arc::new(Mutex::new(radios.to_vec()));
        let (changes, _) = broadcast::channel(64);
        let task = tokio::spawn({
            let radios = radios.clone();
            async move {
                while let Ok((client, _)) = listener.accept().await {
                    tokio::spawn(serve_client(client, radios.clone(), changes.clone()));
                }
            }
        });
        Self {
            path,
            radios,
            task,
            _dir: dir,
        }
    }

    /// Each radio's soft block, by index.
    pub fn soft_blocks(&self) -> Vec<bool> {
        self.radios
            .lock()
            .unwrap()
            .iter()
            .map(|(_, soft)| *soft)
            .collect()
    }
}

fn event(index: usize, kind: u8, op: u8, soft: bool) -> [u8; Event::SIZE] {
    Event {
        index: index as u32,
        kind,
        op,
        soft,
        hard: false,
    }
    .to_bytes()
}

async fn serve_client(
    mut client: UnixStream,
    radios: Radios,
    changes: broadcast::Sender<[u8; Event::SIZE]>,
) -> std::io::Result<()> {
    let mut changed = changes.subscribe();
    let dump: Vec<u8> = radios
        .lock()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(index, (kind, soft))| event(index, *kind, ADD, *soft))
        .collect();
    // A client that only switches has often left before the dump arrives;
    // its request is still read.
    let _ = client.write_all(&dump).await;
    let mut request = [0; Event::SIZE];
    loop {
        tokio::select! {
            read = client.read_exact(&mut request) => {
                read?;
                let request = Event::parse(request);
                let switched: Vec<_> = {
                    let mut radios = radios.lock().unwrap();
                    radios
                        .iter_mut()
                        .enumerate()
                        .filter(|(index, (kind, soft))| {
                            *soft != request.soft
                                && match request.op {
                                    CHANGE_ALL => request.kind == TYPE_ALL || request.kind == *kind,
                                    CHANGE => request.index as usize == *index,
                                    _ => false,
                                }
                        })
                        .map(|(index, (kind, soft))| {
                            *soft = request.soft;
                            event(index, *kind, CHANGE, *soft)
                        })
                        .collect()
                };
                for change in switched {
                    let _ = changes.send(change);
                }
            }
            change = changed.recv() => match change {
                Ok(change) => { let _ = client.write_all(&change).await; }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            },
        }
    }
}
