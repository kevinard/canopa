//! Permission changes on one item. A change acts on the opened entry, so it
//! never follows a link and never reaches an item that replaced the one shown.
use super::*;
use rustix::fs::{FileType, Mode, OFlags};

/// The mode bits a person changes. The kernel may drop set-user-ID and
/// set-group-ID from a requested mode.
const REQUESTED: u32 = 0o1777;

/// A regular file or folder, pinned without following links.
struct Pinned {
    handle: std::os::fd::OwnedFd,
    mode: u32,
}

impl Pinned {
    fn open(path: &Path, identity: Identity) -> io::Result<Self> {
        let handle = rustix::fs::open(
            path,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let stat = rustix::fs::fstat(&handle)?;
        let found = Identity {
            device: stat.st_dev,
            inode: stat.st_ino,
        };
        let kind = FileType::from_raw_mode(stat.st_mode);
        if found != identity || !matches!(kind, FileType::RegularFile | FileType::Directory) {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                fl!("files-properties-access-changed"),
            ));
        }
        Ok(Self {
            handle,
            mode: stat.st_mode & 0o7777,
        })
    }

    fn set(&self, mode: u32) -> io::Result<()> {
        // An O_PATH descriptor cannot be fchmod'ed; its /proc link names
        // exactly this inode without resolving the pathname again.
        let pinned = format!(
            "/proc/self/fd/{}",
            std::os::fd::AsRawFd::as_raw_fd(&self.handle)
        );
        Ok(rustix::fs::chmod(
            pinned.as_str(),
            Mode::from_raw_mode(mode),
        )?)
    }
}

/// The change to `mode`, from the access the item has now.
pub(super) fn prepare(path: PathBuf, identity: (u64, u64), mode: u32) -> io::Result<Change> {
    let identity = Identity {
        device: identity.0,
        inode: identity.1,
    };
    let before = Pinned::open(&path, identity)?.mode;
    Ok(Change::Access {
        path,
        identity,
        before,
        after: mode,
    })
}

/// Give the item `to`, unless its access is no longer `from`.
pub(super) fn apply(path: &Path, identity: Identity, from: u32, to: u32) -> io::Result<()> {
    let item = Pinned::open(path, identity)?;
    if item.mode != from {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            fl!("files-properties-access-changed"),
        ));
    }
    item.set(to)
}

/// The item's current mode, while it is still the recorded item.
pub(super) fn current(path: &Path, identity: Identity) -> io::Result<u32> {
    Pinned::open(path, identity).map(|item| item.mode)
}

/// Whether the item left `from` for `to`.
pub(super) fn reached(path: &Path, identity: Identity, from: u32, to: u32) -> bool {
    current(path, identity).is_ok_and(|mode| mode != from && mode & REQUESTED == to & REQUESTED)
}

/// Make a changed mode durable. An item its owner can no longer read cannot be
/// synced itself, so its filesystem is.
pub(super) fn sync(path: &Path) -> io::Result<()> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match rustix::fs::open(path, flags, Mode::empty()) {
        Ok(file) => durability::sync_now(&fs::File::from(file)),
        Err(rustix::io::Errno::ACCESS) => {
            let parent = path
                .parent()
                .ok_or_else(|| invalid("missing parent folder"))?;
            Ok(rustix::fs::syncfs(fs::File::open(parent)?)?)
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Interrupt a change, and its Undo, before or after the filesystem took
    /// it. The next start keeps history and the actual mode in agreement.
    #[test]
    fn interrupted_changes_are_settled_from_the_items_actual_access() {
        for undo in [false, true] {
            for applied in [false, true] {
                let root = tempfile::tempdir().unwrap();
                let state = root.path().join("state/operations.sqlite3");
                let file = root.path().join("notes.txt");
                fs::write(&file, b"x").unwrap();
                let set = |mode| {
                    fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
                };
                set(0o644);
                let engine = OperationEngine::open(&state).unwrap();
                let shown = Identity::read(&file).unwrap();
                let change = prepare(file.clone(), (shown.device, shown.inode), 0o600).unwrap();
                {
                    let mut store = engine.state.lock().unwrap();
                    let id = store.begin("change permissions of notes.txt").unwrap();
                    if undo {
                        commit_forward(&mut store, id, change.clone(), None, |_| {
                            apply(&file, shown, 0o644, 0o600)
                        })
                        .unwrap();
                        store
                            .intent(&Pending::Undo {
                                id,
                                ordinal: 0,
                                change,
                                stage: None,
                                relocation: None,
                                displaced: None,
                                return_provable: false,
                            })
                            .unwrap();
                    } else {
                        store
                            .intent(&Pending::Forward {
                                id,
                                ordinal: 0,
                                change,
                                stage: None,
                            })
                            .unwrap();
                    }
                }
                if applied {
                    set(if undo { 0o644 } else { 0o600 });
                }
                drop(engine);
                let engine = OperationEngine::open(&state).unwrap();
                let recorded = undo != applied;
                assert_eq!(engine.latest_undo_id().is_some(), recorded);
                if recorded {
                    engine.undo(&Cancellation::default()).unwrap();
                }
                assert_eq!(current(&file, shown).unwrap(), 0o644);
            }
        }
    }
}
