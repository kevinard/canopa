//! Limits print workers across backend processes and restarts.
//!
//! A worker inherits the lock on one slot file and passes it to its converters.
//! The kernel drops the lock when the last of them has exited, however they
//! ended, so a restarted backend still counts workers it did not start. The file
//! names the process that supervises the worker; without one, or after it, the
//! worker is stuck.
use crate::print::file_target::Process;
use rustix::fs::{FlockOperation, Mode, OFlags, flock, openat};
use std::{
    fs::File,
    io::{self, Read},
    os::{
        fd::OwnedFd,
        unix::fs::{DirBuilderExt, FileExt},
    },
    path::PathBuf,
    time::{Duration, Instant},
};

/// Workers of every client together, such as the portal and its review windows.
const SLOTS: usize = 8;
/// Once one worker is stuck, no more than this many may exist.
const STUCK_LIMIT: usize = 2;
const SETTLE: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub(super) struct Slots(Option<PathBuf>);

/// One worker's place. `lock` goes to the worker; the supervisor keeps `owner`.
pub(super) struct Lease {
    pub lock: OwnedFd,
    pub owner: Supervision,
}
pub(super) struct Supervision(File);
impl Supervision {
    /// The worker did not exit when told to, so it counts as stuck from now on.
    pub fn abandon(&self) -> io::Result<()> {
        self.0.set_len(0)
    }
}

/// Serializes admission. Unlocking explicitly also covers a copy of the
/// descriptor in a child that was started without the helper launcher and has
/// not reached exec.
struct Admission(File);
impl Drop for Admission {
    fn drop(&mut self) {
        let _ = flock(&self.0, FlockOperation::Unlock);
    }
}

impl Slots {
    /// The runtime directory is local storage that never stalls and is emptied
    /// at boot, when no worker can be left.
    pub fn configured() -> Self {
        if cfg!(test) {
            return Self(None);
        }
        Self(
            std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join("canopa/print-workers")),
        )
    }
    #[cfg(test)]
    pub fn at(directory: PathBuf) -> Self {
        Self(Some(directory))
    }

    /// Such a child also briefly keeps a released slot, so a refusal only counts
    /// once it has lasted.
    pub async fn reserve(&self) -> anyhow::Result<Option<Lease>> {
        let deadline = Instant::now() + SETTLE;
        loop {
            match self.admit() {
                Err(_) if Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                result => return result,
            }
        }
    }

    /// `None` without a runtime directory, where only this process's limits hold.
    fn admit(&self) -> anyhow::Result<Option<Lease>> {
        let Some(path) = &self.0 else {
            return Ok(None);
        };
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
        let directory = File::from(rustix::fs::open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        // Locks reach untrusted converters, so only the owner record is writable.
        let open = |name: &str, access: OFlags| -> io::Result<File> {
            Ok(File::from(openat(
                &directory,
                name,
                access | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?))
        };
        let admission = Admission(open("admission", OFlags::RDONLY)?);
        anyhow::ensure!(try_lock(&admission.0)?, "Print worker limits are busy");

        let (mut free, mut held, mut stuck) = (None, 0, 0);
        for index in 0..SLOTS {
            let name = format!("slot-{index}");
            let file = open(&name, OFlags::RDONLY)?;
            if !try_lock(&file)? {
                held += 1;
                stuck += usize::from(!supervised(&file));
            } else if free.is_none() {
                free = Some((file, name));
            }
        }
        anyhow::ensure!(
            stuck == 0 || held < STUCK_LIMIT,
            "Printing is paused: {stuck} earlier print worker(s) are stuck on a file or printer \
             that does not respond. It resumes when they exit"
        );
        let (lock, name) =
            free.ok_or_else(|| anyhow::anyhow!("Too many print workers are running"))?;
        // A separate description, so that keeping it does not keep the lock.
        let owner = open(&name, OFlags::RDWR)?;
        owner.set_len(0)?;
        owner.write_all_at(&serde_json::to_vec(&Process::read(std::process::id())?)?, 0)?;
        Ok(Some(Lease {
            lock: rustix::io::fcntl_dupfd_cloexec(&lock, 3)?,
            owner: Supervision(owner),
        }))
    }
}

fn try_lock(file: &File) -> io::Result<bool> {
    match flock(file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(true),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
/// Anything unreadable counts as unsupervised, which only refuses more work.
fn supervised(file: &File) -> bool {
    let mut record = Vec::new();
    file.take(4096).read_to_end(&mut record).is_ok()
        && serde_json::from_slice::<Process>(&record)
            .is_ok_and(|owner| owner.alive().unwrap_or(false))
}

#[cfg(test)]
mod tests;
