//! `canopa-screenshot`: freeze the screens, select a part, draw on it, then
//! copy or save it. Works on compositors with wlr-layer-shell and screen capture.
#[macro_use]
mod i18n;
mod board;
mod draw;
mod edit;
mod output;
mod ui;

use anyhow::{Context, Result};
use clap::Parser;
use rustix::fs::{FlockOperation, flock};
use std::{
    fs::File,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// Select a part of the screen, draw on it, then copy or save it.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Offer the PNG on standard input on the clipboard. For this program's use.
    #[arg(long, hide = true)]
    serve: bool,
}

fn main() {
    canopa_i18n::init();
    let serve = Cli::parse().serve;
    if let Err(error) = if serve { output::serve() } else { run() } {
        eprintln!("canopa-screenshot: {error:#}");
        // The process that started the serving one tells.
        if !serve {
            output::notify(&fl!("screenshot-failed"), &error.to_string(), None);
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").context("no XDG_RUNTIME_DIR")?);
    // A second press of the key while the tool is open does nothing.
    let lock = File::create(runtime.join("canopa-screenshot.lock"))?;
    if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
        return Ok(());
    }
    let display = std::env::var_os("WAYLAND_DISPLAY").context("no Wayland display")?;
    let frames = canopa_capture::capture_outputs(
        UnixStream::connect(runtime.join(display))?,
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(5),
    )?;
    let screens = frames.into_iter().map(edit::Screen::new).collect();
    let appearance = canopa_config::SharedConfiguration::load(&canopa_config::Request::Discover)
        .map(|shared| shared.appearance)
        .unwrap_or_default();
    let kept = ui::run(screens, appearance)?;
    drop(lock);
    kept.map_or(Ok(()), |kept| output::finish(&kept))
}
