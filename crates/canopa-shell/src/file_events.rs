//! Sleeping until a path changes, for subscriptions that would otherwise poll.
use std::{path::PathBuf, time::Duration};

use canopa_file::watch::{Target, Watcher};
use tokio::io::unix::AsyncFd;

/// How often callers look again when inotify cannot observe their paths, because
/// the user's instance or watch budget is exhausted.
const UNWATCHED_INTERVAL: Duration = Duration::from_secs(2);

pub(crate) struct FileEvents(Option<AsyncFd<Watcher>>);

impl FileEvents {
    pub(crate) fn new(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let watcher = Watcher::new(targets(paths)).ok().and_then(|watcher| {
            // SAFETY: Watcher owns its inotify descriptor and never replaces it.
            unsafe { AsyncFd::register(watcher) }.ok()
        });
        Self(watcher)
    }

    /// Watch `paths` instead. Changes already queued are still reported.
    pub(crate) fn watch(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        if let Some(watcher) = &mut self.0
            && watcher.get_mut().set_targets(targets(paths)).is_err()
        {
            self.0 = None;
        }
    }

    /// Wait until a watched path may have changed. Callers compare what they read
    /// before and after: a wakeup is a hint, not proof of a difference.
    pub(crate) async fn changed(&mut self) {
        if let Some(watcher) = &mut self.0
            && !watcher.get_ref().limited()
        {
            while let Ok(mut ready) = watcher.readable_mut().await {
                let Ok(changed) = ready.get_inner_mut().changed() else {
                    break;
                };
                if ready.get_inner().drained() {
                    ready.clear_ready();
                }
                if changed {
                    return;
                }
            }
        }
        tokio::time::sleep(UNWATCHED_INTERVAL).await;
    }
}

fn targets(paths: impl IntoIterator<Item = PathBuf>) -> Vec<Target> {
    paths.into_iter().map(Target::File).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_socket_created_later_wakes_its_waiter_and_its_neighbours_do_not() {
        let runtime = tempfile::tempdir().unwrap();
        let path = runtime.path().join("canopa/notify.sock");
        let mut events = FileEvents::new([path.clone()]);
        let quiet = Duration::from_millis(50);
        std::fs::write(runtime.path().join("other"), "").unwrap();
        assert!(tokio::time::timeout(quiet, events.changed()).await.is_err());

        std::fs::create_dir(path.parent().unwrap()).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(&path).unwrap();
        tokio::time::timeout(Duration::from_secs(1), events.changed())
            .await
            .unwrap();
        assert!(tokio::time::timeout(quiet, events.changed()).await.is_err());
    }
}
