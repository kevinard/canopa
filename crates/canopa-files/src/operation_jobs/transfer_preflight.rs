//! Checks a transfer against its destination before the first file is written:
//! free space, and FAT's file size limit.
use super::transfer_progress::Contents;
use crate::transfers::{TransferKind, TransferRequest};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// FAT stores file sizes in 32 bits.
pub const FAT_FILE_LIMIT: u64 = u32::MAX as u64;
const MSDOS_SUPER_MAGIC: u32 = 0x4d44;

/// Why a transfer cannot complete on its destination as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shortage {
    Space { needed: u64, available: u64 },
    FileSize { path: PathBuf, size: u64 },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Capacity {
    /// `None` when the filesystem does not report its size.
    available: Option<u64>,
    fat: bool,
}

impl Capacity {
    pub(super) fn of(destination: &Path) -> Option<Self> {
        #[cfg(test)]
        if let Some(capacity) = tests::fixed(destination) {
            return Some(capacity);
        }
        let status = rustix::fs::statfs(destination).ok()?;
        let space = rustix::fs::statvfs(destination).ok()?;
        Some(Self {
            available: (space.f_blocks > 0).then(|| space.f_bavail.saturating_mul(space.f_frsize)),
            fat: status.f_type as u32 == MSDOS_SUPER_MAGIC,
        })
    }

    /// `contents` may still be counting: its numbers only grow.
    pub(super) fn shortage(&self, contents: &Contents) -> Option<Shortage> {
        if self.fat
            && let Some((size, path)) = &contents.largest
            && *size > FAT_FILE_LIMIT
        {
            return Some(Shortage::FileSize {
                path: path.clone(),
                size: *size,
            });
        }
        let available = self.available?;
        (contents.stored > available).then_some(Shortage::Space {
            needed: contents.stored,
            available,
        })
    }
}

/// Whether every source has to be written again at the destination. A Move
/// within a filesystem renames, and btrfs clones within one drive.
pub(super) fn writes_content(request: &TransferRequest) -> bool {
    let Ok(destination) = fs::File::open(&request.destination) else {
        return false;
    };
    let Ok(device) = destination.metadata().map(|metadata| metadata.dev()) else {
        return false;
    };
    let btrfs = crate::btrfs::filesystem(&destination);
    request.sources.iter().all(|source| {
        let Ok(metadata) = fs::symlink_metadata(source) else {
            return false;
        };
        let renamed = request.kind == TransferKind::Move && metadata.dev() == device;
        let cloned = || {
            btrfs.is_some()
                && source
                    .parent()
                    .and_then(|parent| fs::File::open(parent).ok())
                    .is_some_and(|parent| crate::btrfs::filesystem(&parent) == btrfs)
        };
        !renamed && !cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        operation_jobs::{OperationJobs, Phase, Question, Request, TransferQuestion},
        transfers::TransferReply,
    };
    use std::{
        collections::HashMap,
        sync::Mutex,
        time::{Duration, Instant},
    };

    static FIXED: Mutex<Option<HashMap<PathBuf, Capacity>>> = Mutex::new(None);

    pub(super) fn fixed(destination: &Path) -> Option<Capacity> {
        FIXED.lock().unwrap().as_ref()?.get(destination).copied()
    }
    fn fix(destination: &Path, available: u64) {
        FIXED.lock().unwrap().get_or_insert_default().insert(
            destination.into(),
            Capacity {
                available: Some(available),
                fat: false,
            },
        );
    }

    fn wait_for<T>(mut probe: impl FnMut() -> Option<T>) -> T {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(value) = probe() {
                return value;
            }
            assert!(Instant::now() < until, "the transfer did not get there");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn fat_refuses_large_files_even_with_space_left() {
        let contents = Contents {
            stored: 5 << 30,
            largest: Some((5 << 30, "/film.mkv".into())),
        };
        let capacity = |available, fat| Capacity { available, fat };
        assert_eq!(
            capacity(Some(8 << 30), true).shortage(&contents),
            Some(Shortage::FileSize {
                path: "/film.mkv".into(),
                size: 5 << 30
            })
        );
        assert_eq!(capacity(Some(8 << 30), false).shortage(&contents), None);
        assert_eq!(capacity(None, false).shortage(&contents), None);
        assert_eq!(
            capacity(Some(4 << 30), false).shortage(&contents),
            Some(Shortage::Space {
                needed: 5 << 30,
                available: 4 << 30
            })
        );
    }

    #[test]
    fn a_transfer_that_does_not_fit_asks_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let Some(other) = ["/dev/shm", env!("CARGO_MANIFEST_DIR")]
            .into_iter()
            .find(|path| {
                fs::metadata(path).unwrap().dev() != root.path().metadata().unwrap().dev()
            })
        else {
            return;
        };
        let other = tempfile::Builder::new()
            .prefix(".canopa-preflight-")
            .tempdir_in(other)
            .unwrap();
        let destination = other.path().to_owned();
        let source = root.path().join("film");
        fs::write(&source, vec![7; 64 * 1024]).unwrap();
        // Blocks may be allocated only when the data is written out.
        fs::File::open(&source).unwrap().sync_all().unwrap();
        let jobs =
            OperationJobs::start(root.path().join("history"), root.path().join("volumes")).unwrap();
        wait_for(|| (!jobs.snapshot().initializing).then_some(()));
        let start = |kind| {
            let request = Request::Transfer(TransferRequest {
                kind,
                sources: vec![source.clone()],
                destination: destination.clone(),
            });
            let mut reply = jobs.submit(request, None).unwrap();
            wait_for(|| reply.try_recv().unwrap()).unwrap()
        };
        let job = |id| {
            jobs.snapshot()
                .jobs
                .into_iter()
                .find(|job| job.id == id)
                .unwrap()
        };
        let asked = |id| {
            let decision = wait_for(|| job(id).decision);
            assert!(matches!(
                decision.question,
                Question::Transfer(TransferQuestion::Shortage {
                    shortage: Shortage::Space {
                        needed: 65_536,
                        available: 1000
                    },
                    ..
                })
            ));
            assert!(!destination.join("film").exists());
            decision.generation
        };

        fix(&destination, 1000);
        let id = start(TransferKind::Move);
        jobs.resolve_transfer(id, asked(id), TransferReply::Cancel)
            .unwrap();
        wait_for(|| (job(id).phase == Phase::Stopped).then_some(()));
        assert!(source.exists() && !destination.join("film").exists());

        // Retry measures again; the answer stands for the whole transfer.
        let id = start(TransferKind::Copy);
        let first = asked(id);
        jobs.resolve_transfer(id, first, TransferReply::Retry)
            .unwrap();
        let second = wait_for(|| {
            job(id)
                .decision
                .map(|decision| decision.generation)
                .filter(|generation| *generation != first)
        });
        jobs.resolve_transfer(id, second, TransferReply::Continue)
            .unwrap();
        wait_for(|| (job(id).phase == Phase::Finished).then_some(()));
        assert_eq!(fs::read(destination.join("film")).unwrap().len(), 65_536);
    }
}
