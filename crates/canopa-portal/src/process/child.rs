//! A helper started by the launcher thread, with the interface of
//! `tokio::process::Child`. Tokio itself can only start processes from a thread
//! that shares its descriptor table.
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use std::{io, os::fd::OwnedFd, process::ExitStatus};
use tokio::{
    io::{Interest, unix::AsyncFd},
    process::{ChildStdin, ChildStdout},
};

pub(crate) struct Child {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    /// Present until this is dropped.
    process: Option<Process>,
    kill_on_drop: bool,
}
struct Process {
    child: std::process::Child,
    /// A pidfd: readable once the process has exited.
    exit: AsyncFd<OwnedFd>,
}

impl Child {
    /// `stdin` and `stdout` are the backend's ends of the helper's pipes.
    pub(super) fn new(
        mut child: std::process::Child,
        stdin: Option<OwnedFd>,
        stdout: Option<OwnedFd>,
        kill_on_drop: bool,
    ) -> io::Result<Self> {
        let connect = || {
            let pidfd = pidfd_open(Pid::from_child(&child), PidfdFlags::empty())?;
            // SAFETY: the OwnedFd keeps the pidfd open until the AsyncFd is dropped.
            let exit = unsafe { AsyncFd::register_with_interest(pidfd, Interest::READABLE) }
                .map_err(io::Error::from)?;
            let stdin = stdin
                .map(|fd| ChildStdin::from_std(fd.into()))
                .transpose()?;
            let stdout = stdout
                .map(|fd| ChildStdout::from_std(fd.into()))
                .transpose()?;
            Ok((exit, stdin, stdout))
        };
        match connect() {
            Ok((exit, stdin, stdout)) => Ok(Self {
                stdin,
                stdout,
                process: Some(Process { child, exit }),
                kill_on_drop,
            }),
            Err(error) => {
                let _ = child.kill();
                Err(error)
            }
        }
    }
    fn process(&mut self) -> &mut Process {
        self.process.as_mut().expect("present until dropped")
    }
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    pub fn id(&self) -> Option<u32> {
        self.process.as_ref().map(|process| process.child.id())
    }
    /// Closes the helper's input first. Cancelling this loses nothing.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        drop(self.stdin.take());
        self.process().wait().await
    }
    pub fn start_kill(&mut self) -> io::Result<()> {
        self.process().child.kill()
    }
    pub async fn kill(&mut self) -> io::Result<()> {
        self.start_kill()?;
        self.wait().await?;
        Ok(())
    }
}

impl Process {
    async fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            self.exit.readable().await?.clear_ready();
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let Some(mut process) = self.process.take() else {
            return;
        };
        if matches!(process.child.try_wait(), Ok(Some(_))) {
            return;
        }
        if self.kill_on_drop {
            let _ = process.child.kill();
        }
        // Someone has to collect the exit status, or a zombie stays.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { process.wait().await });
        }
    }
}
