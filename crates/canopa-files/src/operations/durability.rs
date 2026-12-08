//! Batched durability barriers for new-item Copy (ADR0165).
//!
//! A Copy transfer opens one [`Session`]. Inside [`Store::deferred`] spans, the
//! plain new-item Copy steps keep their exact journal/filesystem order but skip
//! their per-step barriers: journal commits use SQLite `synchronous=NORMAL`,
//! and payload/folder syncs only remember the destination filesystem. The
//! session's [`Session::flush`] then runs one `syncfs` per destination filesystem
//! followed by one journal sync. Every other step, and every span outside a
//! session, still syncs immediately with `synchronous=FULL`.
//!
//! Process interruption is unaffected: every write still reaches the kernel in
//! the original order before the next step. Only power loss or a kernel crash
//! inside an unflushed batch can lose that batch's new copies or history rows;
//! sources and existing destination data are never part of a deferred step.
//!
//! State is thread-local because one transfer runs synchronously on its
//! worker thread; nested or concurrent sessions on other threads are separate.
use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rustix::{
    fd::AsFd,
    fs::{AtFlags, RenameFlags},
    io::Errno,
    path::Arg as PathArg,
};

/// Flush at least this often, bounding the power-loss window and keeping
/// reported progress close to what the device has actually accepted.
const MAX_AGE: Duration = Duration::from_secs(1);
/// Unsynced content bytes before a flush. Also the in-file write-behind window.
pub(super) const MAX_BYTES: u64 = 32 * 1024 * 1024;

thread_local! {
    static SESSION: RefCell<Option<Batch>> = const { RefCell::new(None) };
    static DEFERRING: Cell<bool> = const { Cell::new(false) };
    /// Deferred syncs and batch barriers on this thread, for tests.
    #[cfg(test)]
    static COUNTS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

#[derive(Default)]
struct Batch {
    journal: Vec<PathBuf>,
    /// One open descriptor per destination filesystem, by device number.
    filesystems: Vec<(u64, fs::File)>,
    items: usize,
    bytes: u64,
    since: Option<Instant>,
}

/// One Copy transfer's barrier batch. Dropping without [`Session::flush`]
/// still syncs on a best-effort basis; callers flush to observe errors.
pub(super) struct Session {
    active: bool,
}

impl Session {
    /// Begin batching on this thread. `journal` lists the history files whose
    /// deferred commits the final barrier must sync. A nested call is inert.
    pub(super) fn begin(journal: Vec<PathBuf>) -> Self {
        SESSION.with(|session| {
            let mut session = session.borrow_mut();
            if session.is_some() {
                return Self { active: false };
            }
            *session = Some(Batch {
                journal,
                ..Batch::default()
            });
            Self { active: true }
        })
    }

    /// Make every deferred step so far durable. Ends the session.
    pub(super) fn flush(mut self) -> io::Result<()> {
        let result = if self.active { flush() } else { Ok(()) };
        self.end();
        result
    }

    fn end(&mut self) {
        if std::mem::take(&mut self.active) {
            SESSION.with(|session| session.borrow_mut().take());
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.active {
            let _ = flush();
            self.end();
        }
    }
}

/// Whether a session is batching on this thread.
pub(super) fn batching() -> bool {
    SESSION.with(|session| session.borrow().is_some())
}

/// Whether the current step may defer its barrier.
pub(super) fn deferring() -> bool {
    DEFERRING.get()
}

/// Mark the current thread as inside a deferred span until the guard drops.
pub(super) fn enter() -> Option<impl Drop> {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            DEFERRING.set(false);
        }
    }
    if !batching() || DEFERRING.get() {
        return None;
    }
    DEFERRING.set(true);
    // A span's commits are unsynced until the next barrier.
    SESSION.with(|session| {
        if let Some(batch) = session.borrow_mut().as_mut() {
            batch.since.get_or_insert_with(Instant::now);
        }
    });
    Some(Leave)
}

/// Whether a sync syscall error means the filesystem does not implement
/// `fsync`/`fsyncdir`/`fdatasync`/`syncfs` (common on minimal FUSE and network
/// mounts), rather than a writeback or storage failure.
pub(super) fn is_unsupported_sync_error(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::NOSYS | Errno::OPNOTSUPP | Errno::INVAL)
    )
}

fn ignore_unsupported_sync(result: io::Result<()>) -> io::Result<()> {
    match result {
        Ok(()) => Ok(()),
        Err(error) if is_unsupported_sync_error(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Immediately sync a file or directory descriptor, tolerating filesystems that
/// do not implement `fsync`/`fsyncdir` while keeping writeback failures fatal.
pub(super) fn sync_now(file: &fs::File) -> io::Result<()> {
    ignore_unsupported_sync(file.sync_all())
}

/// Immediately flush file data (`fdatasync`), tolerating unsupported mounts.
pub(super) fn sync_data(file: &fs::File) -> io::Result<()> {
    ignore_unsupported_sync(rustix::fs::fdatasync(file).map_err(io::Error::from))
}

/// `sync_all`, or remember the file's filesystem for the batch barrier.
pub(super) fn sync(file: &fs::File) -> io::Result<()> {
    if !deferring() {
        return sync_now(file);
    }
    remember(file)
}

/// Sync a path's parent folder, or defer it like [`sync`].
pub(super) fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent"))?;
    sync(&fs::File::open(parent)?)
}

/// Immediately sync a directory at `path` without deferring.
pub(super) fn sync_dir_now(path: &Path) -> io::Result<()> {
    sync_now(&fs::File::open(path)?)
}

fn is_unsupported_noreplace_errno(errno: Errno) -> bool {
    matches!(errno, Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)
}

fn is_unsupported_link_errno(errno: Errno) -> bool {
    matches!(
        errno,
        Errno::PERM | Errno::ISDIR | Errno::NOSYS | Errno::OPNOTSUPP | Errno::INVAL | Errno::ACCESS
    )
}

/// Rename without replacing an existing destination entry.
///
/// Uses kernel-enforced `renameat2(..., RENAME_NOREPLACE)` first so local and
/// compliant FUSE3 filesystems keep atomic no-clobber guarantees. On mounts
/// that reject `RENAME_NOREPLACE` (`EINVAL`/`ENOSYS`/`EOPNOTSUPP`, e.g. older
/// FUSE2/sshfs/gvfsd-fuse/cifs), verifies the target does not exist, prefers
/// atomic `linkat` + `unlinkat` for non-directories, and falls back to checked
/// `renameat` when hardlinks are also unsupported.
pub(super) fn rename_noreplace<OldPath: PathArg, NewPath: PathArg>(
    old_dir: impl AsFd,
    old_name: OldPath,
    new_dir: impl AsFd,
    new_name: NewPath,
) -> rustix::io::Result<()> {
    let old_dir = old_dir.as_fd();
    let new_dir = new_dir.as_fd();
    old_name.into_with_c_str(|old_c| {
        new_name.into_with_c_str(|new_c| {
            rename_noreplace_with(
                || {
                    rustix::fs::renameat_with(
                        old_dir,
                        old_c,
                        new_dir,
                        new_c,
                        RenameFlags::NOREPLACE,
                    )
                },
                || match rustix::fs::statat(new_dir, new_c, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(_) => Ok(true),
                    Err(Errno::NOENT) => Ok(false),
                    Err(error) => Err(error),
                },
                || {
                    rustix::fs::linkat(old_dir, old_c, new_dir, new_c, AtFlags::empty())?;
                    rustix::fs::unlinkat(old_dir, old_c, AtFlags::empty())
                },
                || rustix::fs::renameat(old_dir, old_c, new_dir, new_c),
            )
        })
    })
}

fn rename_noreplace_with(
    primary: impl FnOnce() -> rustix::io::Result<()>,
    target_exists: impl Fn() -> rustix::io::Result<bool>,
    link_and_unlink: impl FnOnce() -> rustix::io::Result<()>,
    plain_rename: impl FnOnce() -> rustix::io::Result<()>,
) -> rustix::io::Result<()> {
    match primary() {
        Ok(()) => Ok(()),
        Err(error) if is_unsupported_noreplace_errno(error) => {
            if target_exists()? {
                return Err(Errno::EXIST);
            }
            match link_and_unlink() {
                Ok(()) => Ok(()),
                Err(Errno::EXIST) => Err(Errno::EXIST),
                Err(link_err) if is_unsupported_link_errno(link_err) => {
                    if target_exists()? {
                        return Err(Errno::EXIST);
                    }
                    plain_rename()
                }
                Err(link_err) => Err(link_err),
            }
        }
        Err(error) => Err(error),
    }
}

fn remember(file: &fs::File) -> io::Result<()> {
    #[cfg(test)]
    COUNTS.set((COUNTS.get().0 + 1, COUNTS.get().1));
    let device = file.metadata()?.dev();
    SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let batch = session
            .as_mut()
            .ok_or_else(|| io::Error::other("a deferred sync needs its batch"))?;
        batch.since.get_or_insert_with(Instant::now);
        if !batch.filesystems.iter().any(|(known, _)| *known == device) {
            // A descriptor opened now samples the filesystem's error sequence,
            // so syncfs reports writeback failures of the data written after it.
            batch.filesystems.push((device, file.try_clone()?));
        }
        Ok(())
    })
}

/// Account one completed deferred item and flush when the batch is due.
pub(super) fn completed(bytes: u64) -> io::Result<()> {
    let due = SESSION.with(|session| {
        let mut session = session.borrow_mut();
        let Some(batch) = session.as_mut() else {
            return false;
        };
        batch.items += 1;
        batch.bytes = batch.bytes.saturating_add(bytes);
        batch.bytes >= MAX_BYTES || batch.since.is_some_and(|since| since.elapsed() >= MAX_AGE)
    });
    if due { flush() } else { Ok(()) }
}

/// Make every deferred step so far durable: filesystems first, then the
/// journal, so a durable history row never precedes its own barrier.
pub(super) fn flush() -> io::Result<()> {
    // A batch with nothing deferred since its last barrier is already durable.
    let taken = SESSION.with(|session| {
        let mut session = session.borrow_mut();
        session
            .as_mut()
            .filter(|batch| batch.since.is_some())
            .map(|batch| {
                batch.items = 0;
                batch.bytes = 0;
                batch.since = None;
                (
                    std::mem::take(&mut batch.filesystems),
                    batch.journal.clone(),
                )
            })
    });
    let Some((filesystems, journal)) = taken else {
        return Ok(());
    };
    #[cfg(test)]
    COUNTS.set((COUNTS.get().0, COUNTS.get().1 + 1));
    let synced = filesystems
        .iter()
        .try_for_each(|(_, file)| {
            ignore_unsupported_sync(rustix::fs::syncfs(file).map_err(io::Error::from))
        })
        .and_then(|()| {
            journal
                .iter()
                .try_for_each(|path| match fs::File::open(path) {
                    Ok(file) => file.sync_all(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(error),
                })
        });
    if synced.is_err() {
        // Stay pending: a later barrier, at the latest the transfer's final
        // one, retries and reports the failure instead of forgetting it.
        SESSION.with(|session| {
            if let Some(batch) = session.borrow_mut().as_mut() {
                batch.since.get_or_insert_with(Instant::now);
                for entry in filesystems {
                    if !batch.filesystems.iter().any(|(known, _)| *known == entry.0) {
                        batch.filesystems.push(entry);
                    }
                }
            }
        });
    }
    synced
}

/// Deferred syncs and batch barriers on this thread since the last call.
#[cfg(test)]
pub(super) fn take_counts() -> (usize, usize) {
    COUNTS.replace((0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_defer_only_inside_a_session_and_flush_on_demand() {
        take_counts();
        let root = tempfile::tempdir().unwrap();
        let file = fs::File::create(root.path().join("payload")).unwrap();
        assert!(enter().is_none());
        sync(&file).unwrap();
        let session = Session::begin(vec![root.path().join("missing-wal")]);
        assert!(Session::begin(Vec::new()).flush().is_ok());
        assert!(batching());
        {
            let _span = enter().unwrap();
            assert!(deferring());
            assert!(enter().is_none());
            sync(&file).unwrap();
            sync_parent(&root.path().join("payload")).unwrap();
            completed(1).unwrap();
        }
        assert!(!deferring());
        assert_eq!(take_counts(), (2, 0));
        completed(MAX_BYTES).unwrap();
        assert_eq!(take_counts(), (0, 1));
        session.flush().unwrap();
        assert!(!batching());
        assert_eq!(take_counts(), (0, 0), "nothing was deferred since");
    }

    #[test]
    fn a_failed_barrier_stays_pending_until_it_succeeds() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let journal = root.path().join("history-wal");
        fs::write(&journal, b"").unwrap();
        fs::set_permissions(&journal, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&journal).is_ok() {
            return; // Privileged runners can open any file.
        }
        let file = fs::File::create(root.path().join("payload")).unwrap();
        let session = Session::begin(vec![journal.clone()]);
        {
            let _span = enter().unwrap();
            sync(&file).unwrap();
        }
        take_counts();
        assert!(flush().is_err());
        assert!(flush().is_err(), "the failure is not forgotten");
        fs::set_permissions(&journal, fs::Permissions::from_mode(0o600)).unwrap();
        flush().unwrap();
        assert_eq!(take_counts(), (0, 3));
        flush().unwrap();
        assert_eq!(take_counts(), (0, 0), "nothing is pending afterwards");
        session.flush().unwrap();
    }

    #[test]
    fn copy_batches_its_barriers_and_move_keeps_per_step_syncs() {
        use crate::{
            Cancellation,
            operations::OperationEngine,
            transfers::{TransferKind, TransferReply, TransferRequest},
        };
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        fs::create_dir_all(source.join("nested")).unwrap();
        for n in 0..20 {
            fs::write(source.join(format!("{n:02}")), [n as u8; 100]).unwrap();
        }
        fs::write(source.join("nested/leaf"), b"leaf").unwrap();
        let output = root.path().join("output");
        let moved = root.path().join("moved");
        fs::create_dir(&output).unwrap();
        fs::create_dir(&moved).unwrap();
        let engine = OperationEngine::open(root.path().join("history")).unwrap();
        let transfer = |kind, sources, destination: &Path| {
            engine
                .transfer(
                    &TransferRequest {
                        kind,
                        sources,
                        destination: destination.to_owned(),
                    },
                    &Cancellation::default(),
                    |_| TransferReply::Continue,
                )
                .unwrap()
        };
        take_counts();
        let copied = transfer(TransferKind::Copy, vec![source.clone()], &output);
        assert_eq!(copied.completed, 23);
        let (deferred, barriers) = take_counts();
        // A payload sync for each of the 21 files. The 20 plain files of one
        // folder share one batch (ADR0180) and its stage and parent syncs.
        assert!(deferred >= 21, "{deferred} deferred syncs");
        assert!((1..=3).contains(&barriers), "{barriers} barriers");
        assert!(!batching() && !deferring());
        assert_eq!(
            fs::read(output.join("source/nested/leaf")).unwrap(),
            b"leaf"
        );
        let moved_result = transfer(TransferKind::Move, vec![output.join("source")], &moved);
        assert_eq!(moved_result.completed, 1);
        assert_eq!(take_counts(), (0, 0), "Move never defers");
        engine.undo(&Cancellation::default()).unwrap();
        engine.undo(&Cancellation::default()).unwrap();
        assert!(fs::read_dir(&output).unwrap().next().is_none());
        assert_eq!(fs::read_dir(&source).unwrap().count(), 21);
    }

    #[test]
    fn unsupported_sync_errors_are_ignored_while_real_io_errors_stay_fatal() {
        for errno in [Errno::NOSYS, Errno::OPNOTSUPP, Errno::INVAL] {
            let err = io::Error::from(errno);
            assert!(is_unsupported_sync_error(&err), "{errno:?}");
            assert!(ignore_unsupported_sync(Err(err)).is_ok(), "{errno:?}");
        }
        for errno in [
            Errno::IO,
            Errno::NOSPC,
            Errno::DQUOT,
            Errno::ROFS,
            Errno::ACCESS,
        ] {
            let err = io::Error::from(errno);
            assert!(!is_unsupported_sync_error(&err), "{errno:?}");
            assert_eq!(
                Errno::from_io_error(&ignore_unsupported_sync(Err(err)).unwrap_err()),
                Some(errno)
            );
        }
    }

    #[test]
    fn rename_noreplace_uses_native_flag_and_safely_falls_back_when_unsupported() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("src"), b"payload").unwrap();
        fs::write(root.path().join("taken"), b"existing").unwrap();
        let dir = fs::File::open(root.path()).unwrap();

        // Native RENAME_NOREPLACE refuses existing target and succeeds for free target.
        assert_eq!(
            rename_noreplace(&dir, "src", &dir, "taken").unwrap_err(),
            Errno::EXIST
        );
        rename_noreplace(&dir, "src", &dir, "dst").unwrap();
        assert!(!root.path().join("src").exists());
        assert_eq!(fs::read(root.path().join("dst")).unwrap(), b"payload");
        assert_eq!(fs::read(root.path().join("taken")).unwrap(), b"existing");

        // Unsupported primary flag refuses clobbering when destination exists.
        for errno in [Errno::INVAL, Errno::NOSYS, Errno::OPNOTSUPP] {
            let err = rename_noreplace_with(
                || Err(errno),
                || Ok(true),
                || panic!("must not link when target exists"),
                || panic!("must not rename when target exists"),
            )
            .unwrap_err();
            assert_eq!(err, Errno::EXIST);
        }

        // Unsupported primary flag uses link+unlink when supported.
        let mut linked = false;
        rename_noreplace_with(
            || Err(Errno::NOSYS),
            || Ok(false),
            || {
                linked = true;
                Ok(())
            },
            || panic!("must not fall back to plain rename when link succeeds"),
        )
        .unwrap();
        assert!(linked);

        // Unsupported primary + unsupported hardlink (e.g. directory or FUSE without link)
        // falls back to checked plain rename.
        let mut renamed = false;
        rename_noreplace_with(
            || Err(Errno::OPNOTSUPP),
            || Ok(false),
            || Err(Errno::PERM),
            || {
                renamed = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(renamed);

        // Real errors propagate immediately without running fallback.
        assert_eq!(
            rename_noreplace_with(
                || Err(Errno::XDEV),
                || panic!("must not stat on EXDEV"),
                || panic!("must not link on EXDEV"),
                || panic!("must not rename on EXDEV"),
            )
            .unwrap_err(),
            Errno::XDEV
        );
    }
}
