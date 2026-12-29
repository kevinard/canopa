//! Programs holding `/dev/video*` open. The kernel reports each open and close
//! of a watched device, so nothing is polled.
use super::{Kind, Recording, program};
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use std::{
    collections::BTreeSet,
    io,
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{io::unix::AsyncFd, sync::watch};

/// A program looking for cameras opens each of them for a moment.
const SETTLE: Duration = Duration::from_millis(300);

/// These serve cameras to others; [`super::watch`] names their readers.
const SERVERS: [&str; 2] = ["pipewire", "wireplumber"];

/// Report the programs reading a camera without PipeWire, until `sender` closes.
pub async fn watch_camera_devices(sender: watch::Sender<Vec<Recording>>) -> io::Result<()> {
    follow(PathBuf::from("/dev"), sender).await
}

async fn follow(directory: PathBuf, sender: watch::Sender<Vec<Recording>>) -> io::Result<()> {
    let watcher = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
    // SAFETY: the descriptor is owned here and never replaced.
    let watcher = unsafe { AsyncFd::register(watcher) }?;
    // A new camera appears, then udev lets the user read it.
    inotify::add_watch(
        watcher.get_ref(),
        &directory,
        WatchFlags::CREATE | WatchFlags::ATTRIB,
    )?;
    observe(watcher.get_ref(), &directory);
    loop {
        let scanned = directory.clone();
        let mut found = tokio::task::spawn_blocking(move || holders(&scanned)).await?;
        found.sort();
        found.dedup();
        sender.send_if_modified(|current| {
            let changed = *current != found;
            *current = found;
            changed
        });
        // Our scan opens no device, so it does not wake this loop.
        tokio::select! {
            () = sender.closed() => return Ok(()),
            changed = next(&watcher) => if changed? { observe(watcher.get_ref(), &directory) },
        }
        while let Ok(changed) = tokio::time::timeout(SETTLE, next(&watcher)).await {
            if changed? {
                observe(watcher.get_ref(), &directory);
            }
        }
    }
}

fn is_camera(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix("video"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Watch every camera the user may read; adding one twice changes nothing.
fn observe(watcher: &OwnedFd, directory: &Path) {
    for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        if is_camera(&entry.file_name()) {
            let _ = inotify::add_watch(
                watcher,
                entry.path(),
                WatchFlags::OPEN | WatchFlags::CLOSE_WRITE | WatchFlags::CLOSE_NOWRITE,
            );
        }
    }
}

/// Wait for a camera to be opened, closed or added; true when one was added.
async fn next(watcher: &AsyncFd<OwnedFd>) -> io::Result<bool> {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    loop {
        let mut ready = watcher.readable().await?;
        let mut relevant = false;
        let mut added = false;
        let mut events = inotify::Reader::new(watcher.get_ref(), &mut buffer);
        loop {
            match events.next() {
                // Only events of the directory carry a name.
                Ok(event) => match event.file_name() {
                    Some(name) => {
                        added |=
                            is_camera(std::os::unix::ffi::OsStrExt::from_bytes(name.to_bytes()))
                    }
                    None => relevant = true,
                },
                Err(rustix::io::Errno::AGAIN) => break,
                Err(error) => return Err(error.into()),
            }
        }
        ready.clear_ready();
        if relevant || added {
            return Ok(added);
        }
    }
}

/// The user's programs that have a camera of `directory` open.
fn holders(directory: &Path) -> Vec<Recording> {
    let user = rustix::process::getuid().as_raw();
    let own = |path: &Path| path.metadata().is_ok_and(|found| found.uid() == user);
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|process| process.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| own(Path::new(&format!("/proc/{pid}"))))
        .filter(|pid| {
            std::fs::read_dir(format!("/proc/{pid}/fd"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|descriptor| std::fs::read_link(descriptor.path()).ok())
                .any(|open| {
                    open.parent() == Some(directory) && open.file_name().is_some_and(is_camera)
                })
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(program)
        .filter(|reader| !SERVERS.contains(&reader.application.as_str()))
        .map(|reader| Recording {
            kind: Kind::Camera,
            reader,
            source: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_program_counts_while_it_holds_a_camera_open() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        std::fs::write(path.join("video0"), "").unwrap();
        std::fs::write(path.join("video-note"), "").unwrap();
        let (sender, mut found) = watch::channel(Vec::new());
        let task = tokio::spawn(follow(path.clone(), sender));
        let mut next = async || {
            tokio::time::timeout(Duration::from_secs(5), found.changed())
                .await
                .expect("a change is reported")
                .unwrap();
            found.borrow_and_update().len()
        };
        let camera = async |name: &str| {
            // The watch starts before the first report, which is empty here.
            tokio::time::sleep(Duration::from_millis(100)).await;
            std::fs::File::open(path.join(name)).unwrap()
        };
        let _other = camera("video-note").await;
        let first = camera("video0").await;
        assert_eq!(next().await, 1);
        drop(first);
        assert_eq!(next().await, 0);
        // A camera plugged in later is followed too.
        std::fs::write(path.join("video1"), "").unwrap();
        let _second = camera("video1").await;
        assert_eq!(next().await, 1);
        task.abort();
    }
}
