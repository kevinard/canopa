//! For programs that stay for the whole session and are idle most of it.
//!
//! glibc gives busy threads their own heap arenas and keeps what they free, and
//! Tokio starts a worker per processor. Both suit a server; a bar or a
//! notification daemon keeps tens of megabytes it no longer uses.
use std::{
    future::Future,
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// Enough to keep one blocked worker from delaying the others' timers and I/O.
const WORKERS: usize = 2;
/// A closed panel is often followed by another; free memory after the last one.
const SETTLE: Duration = Duration::from_secs(2);

/// Tokio with [`WORKERS`] workers. Blocking jobs keep their own threads.
pub fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKERS)
        .enable_all()
        .build()
}

/// [`runtime`] as an Iced executor.
pub struct Executor(tokio::runtime::Runtime);

impl iced::Executor for Executor {
    fn new() -> Result<Self, io::Error> {
        runtime().map(Self)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        self.0.spawn(future);
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }
}

/// Share two heap arenas between all threads, and return large blocks to the
/// system when they are freed. Call it first in `main`: threads keep the arena
/// they started with.
pub fn limit_arenas() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only sets allocator parameters, and has no preconditions.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // Set, the threshold no longer grows to fit the largest block freed.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }
}

/// Return free heap pages to the system once nothing has asked for it for a
/// while, without blocking the caller. Only the last of several calls does.
pub async fn reclaim() {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
    tokio::time::sleep(SETTLE).await;
    if CALLS.load(Ordering::Relaxed) != call {
        return;
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let _ = tokio::task::spawn_blocking(|| {
        // SAFETY: malloc_trim is MT-safe and releases only unused pages.
        unsafe { libc::malloc_trim(0) }
    })
    .await;
}
