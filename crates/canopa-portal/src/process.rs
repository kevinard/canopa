//! Anonymous-pipe dialog transport. The backend owns helper executable selection.
mod child;
#[cfg(feature = "desktop")]
pub(crate) mod fd;
mod launcher;
pub(crate) use child::Child;
pub use launcher::start as start_launcher;
use rustix::pipe::{PipeFlags, pipe_with};
use std::{
    ffi::OsString,
    io,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::PathBuf,
    process::{Command, Stdio},
};

pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

#[derive(Clone)]
pub struct DialogProcess {
    pub executable: PathBuf,
    pub arguments: Vec<OsString>,
}

/// One standard stream of a worker.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
pub(crate) enum Stream {
    Null,
    /// The backend's end is in the returned [`Child`].
    Piped,
    Connected(OwnedFd),
}

impl DialogProcess {
    pub(crate) fn spawn(&self, helper: &str, activation_token: Option<&str>) -> io::Result<Child> {
        self.spawn_inheriting(helper, activation_token, &[])
    }
    /// The helper ends with the backend, or when the returned child is dropped.
    /// It receives `descriptors` under the numbers they have here.
    pub(crate) fn spawn_inheriting(
        &self,
        helper: &str,
        activation_token: Option<&str>,
        descriptors: &[BorrowedFd<'_>],
    ) -> io::Result<Child> {
        if descriptors.len() > 16 || descriptors.iter().any(|fd| fd.as_raw_fd() < 3) {
            return Err(io::Error::other("Invalid dialog descriptor set"));
        }
        let mut command = self.command(helper);
        if let Some(token) = activation_token {
            command.env("XDG_ACTIVATION_TOKEN", token);
        }
        let parent = rustix::process::getpid();
        // SAFETY: this only makes direct system calls between fork and exec. The
        // launcher thread, whose end would send the signal, lives as long as the
        // backend.
        unsafe {
            command.pre_exec(move || {
                rustix::process::set_parent_process_death_signal(Some(
                    rustix::process::Signal::KILL,
                ))?;
                if rustix::process::getppid() != Some(parent) {
                    return Err(rustix::io::Errno::CHILD.into());
                }
                Ok(())
            });
        }
        launch(command, Stream::Piped, Stream::Piped, descriptors, true)
    }
    /// The worker outlives the backend and the returned child, so that it can
    /// clean up. It has to stop when its input closes.
    pub(crate) fn spawn_worker(
        &self,
        helper: &str,
        stdin: Stream,
        stdout: Stream,
    ) -> io::Result<Child> {
        launch(self.command(helper), stdin, stdout, &[], false)
    }
    fn command(&self, helper: &str) -> Command {
        let mut command = Command::new(&self.executable);
        command
            .args(&self.arguments)
            .arg(helper)
            .env_remove("XDG_ACTIVATION_TOKEN")
            .env_remove("DESKTOP_STARTUP_ID");
        command
    }
    pub(crate) async fn exchange<T: serde::Serialize, R: serde::de::DeserializeOwned>(
        &self,
        helper: &str,
        request: T,
        cancelled: tokio::sync::watch::Receiver<bool>,
    ) -> anyhow::Result<Option<R>> {
        self.exchange_activated(helper, request, cancelled, None)
            .await
    }
    pub(crate) async fn exchange_activated<T: serde::Serialize, R: serde::de::DeserializeOwned>(
        &self,
        helper: &str,
        request: T,
        cancelled: tokio::sync::watch::Receiver<bool>,
        activation_token: Option<&str>,
    ) -> anyhow::Result<Option<R>> {
        self.exchange_inheriting(helper, request, cancelled, activation_token, &[])
            .await
    }
    pub(crate) async fn exchange_inheriting<T: serde::Serialize, R: serde::de::DeserializeOwned>(
        &self,
        helper: &str,
        request: T,
        mut cancelled: tokio::sync::watch::Receiver<bool>,
        activation_token: Option<&str>,
        descriptors: &[BorrowedFd<'_>],
    ) -> anyhow::Result<Option<R>> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if *cancelled.borrow() {
            return Ok(None);
        }
        let data = serde_json::to_vec(&request)?;
        anyhow::ensure!(data.len() <= MAX_MESSAGE_BYTES, "Dialog request too large");
        let mut child = self.spawn_inheriting(helper, activation_token, descriptors)?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let interaction = async {
            input.write_all(&data).await?;
            input.shutdown().await?;
            drop(input);
            let mut bytes = Vec::new();
            output
                .take(MAX_MESSAGE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .await?;
            anyhow::ensure!(
                bytes.len() <= MAX_MESSAGE_BYTES,
                "Dialog response too large"
            );
            Ok::<_, anyhow::Error>(bytes)
        };
        let bytes = tokio::select! {
            biased;
            _ = async { if !*cancelled.borrow() { let _ = cancelled.changed().await; } } => {
                child.kill().await?;
                return Ok(None);
            }
            result = interaction => result?,
        };
        anyhow::ensure!(child.wait().await?.success(), "Dialog stopped");
        if *cancelled.borrow() {
            return Ok(None);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
}

fn launch(
    mut command: Command,
    stdin: Stream,
    stdout: Stream,
    descriptors: &[BorrowedFd<'_>],
    kill_on_drop: bool,
) -> io::Result<Child> {
    command.stdin(Stdio::null()).stdout(Stdio::null());
    let (child_stdin, input) = match stdin {
        Stream::Null => (None, None),
        Stream::Connected(fd) => (Some(fd), None),
        Stream::Piped => {
            let (read, write) = pipe_with(PipeFlags::CLOEXEC)?;
            (Some(read), Some(write))
        }
    };
    let (child_stdout, output) = match stdout {
        Stream::Null => (None, None),
        Stream::Connected(fd) => (Some(fd), None),
        Stream::Piped => {
            let (read, write) = pipe_with(PipeFlags::CLOEXEC)?;
            (Some(write), Some(read))
        }
    };
    let child = launcher::spawn(
        command,
        child_stdin.as_ref().map(AsFd::as_fd),
        child_stdout.as_ref().map(AsFd::as_fd),
        descriptors,
    )?;
    Child::new(child, input, output, kill_on_drop)
}

/// A file an application opened. Closing it can block for good when its server
/// is gone, so that happens on a thread of its own.
#[cfg(feature = "desktop")]
pub(crate) struct ApplicationFile(Option<OwnedFd>);
#[cfg(feature = "desktop")]
impl From<OwnedFd> for ApplicationFile {
    fn from(file: OwnedFd) -> Self {
        Self(Some(file))
    }
}
#[cfg(feature = "desktop")]
impl AsFd for ApplicationFile {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_ref().expect("present until dropped").as_fd()
    }
}
#[cfg(feature = "desktop")]
impl Drop for ApplicationFile {
    fn drop(&mut self) {
        let file = self.0.take();
        // Without a thread the closure, and the file, are dropped here.
        let _ = std::thread::Builder::new()
            .name("file-close".into())
            .spawn(move || drop(file));
    }
}

#[cfg(feature = "desktop")]
pub fn read_frame<T: serde::de::DeserializeOwned>(
    reader: &mut impl std::io::BufRead,
) -> anyhow::Result<T> {
    use std::io::BufRead;
    let mut bytes = Vec::new();
    std::io::Read::take(&mut *reader, MAX_MESSAGE_BYTES as u64 + 1)
        .read_until(b'\n', &mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= MAX_MESSAGE_BYTES && bytes.last() == Some(&b'\n'),
        "Invalid dialog control frame"
    );
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;
    #[test]
    fn bounded_frames_keep_following_updates_and_reject_incomplete_messages() {
        let mut input = std::io::Cursor::new(b"[\"one.desktop\"]\n[\"two.desktop\"]\n");
        assert_eq!(
            read_frame::<Vec<String>>(&mut input).unwrap(),
            ["one.desktop"]
        );
        assert_eq!(
            read_frame::<Vec<String>>(&mut input).unwrap(),
            ["two.desktop"]
        );
        assert!(read_frame::<Vec<String>>(&mut input).is_err());
        assert!(read_frame::<Vec<String>>(&mut std::io::Cursor::new(b"[\"incomplete\"]")).is_err());
        let mut oversized = vec![b' '; MAX_MESSAGE_BYTES];
        oversized.push(b'\n');
        assert!(read_frame::<serde_json::Value>(&mut std::io::Cursor::new(oversized)).is_err());
    }
}
