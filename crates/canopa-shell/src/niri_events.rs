//! Niri's IPC event stream, one JSON line per event, for the few states no
//! Wayland protocol carries (keyboard layouts, screen recordings).
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::UnixStream,
};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);

pub struct Events {
    socket: Option<PathBuf>,
    lines: Option<Lines<BufReader<UnixStream>>>,
    /// How long to wait before connecting; zero for the first attempt.
    retry: Duration,
}

impl Default for Events {
    /// The compositor of this session.
    fn default() -> Self {
        Self::new(std::env::var_os(niri_ipc::socket::SOCKET_PATH_ENV).map(PathBuf::from))
    }
}

impl Events {
    pub fn new(socket: Option<PathBuf>) -> Self {
        Self {
            socket,
            lines: None,
            retry: Duration::ZERO,
        }
    }

    /// The next event, or `None` once each time Niri becomes unreachable.
    /// A new connection starts with the complete state. Cancellation safe.
    pub async fn next(&mut self) -> Option<String> {
        loop {
            if let Some(lines) = &mut self.lines {
                let Ok(Some(line)) = lines.next_line().await else {
                    self.lines = None;
                    self.retry = FIRST_RETRY;
                    return None;
                };
                return Some(line);
            }
            tokio::time::sleep(self.retry).await;
            let first = self.retry.is_zero();
            self.retry = (self.retry * 2).clamp(FIRST_RETRY, LAST_RETRY);
            self.lines = match &self.socket {
                Some(socket) => connect(socket).await.ok(),
                // Another compositor: there will never be a socket.
                None if first => None,
                None => std::future::pending().await,
            };
            if first && self.lines.is_none() {
                return None;
            }
        }
    }
}

async fn connect(socket: &Path) -> std::io::Result<Lines<BufReader<UnixStream>>> {
    let mut stream = UnixStream::connect(socket).await?;
    let mut request = serde_json::to_vec(&niri_ipc::Request::EventStream)?;
    request.push(b'\n');
    stream.write_all(&request).await?;
    Ok(BufReader::new(stream).lines())
}
