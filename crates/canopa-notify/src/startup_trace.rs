//! Startup phases of debug builds, for `scripts/stress-configuration.py`.

/// Append `PID SECONDS PHASE` to the file named by `CANOPA_NOTIFY_STARTUP_TRACE`.
///
/// Written at once and unbuffered, so a process killed at a test deadline keeps
/// the phases it reached. Seconds count from boot in
/// hundredths, like a process's start time in `/proc`. Release builds record nothing.
pub fn phase(name: &str) {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os("CANOPA_NOTIFY_STARTUP_TRACE")
        && let Ok(uptime) = std::fs::read_to_string("/proc/uptime")
        && let Some(now) = uptime.split_ascii_whitespace().next()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let line = format!("{} {now} {name}\n", std::process::id());
        // One write per line keeps concurrent processes' lines whole.
        let _ = std::io::Write::write_all(&mut file, line.as_bytes());
    }
}

/// Record when the kernel started this process, then that `main` was reached.
/// The difference is time spent loading the executable.
pub fn process_started() {
    if !cfg!(debug_assertions) || std::env::var_os("CANOPA_NOTIFY_STARTUP_TRACE").is_none() {
        return;
    }
    if let Some(ticks) = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .as_deref()
        // The command name may contain spaces; `starttime` is the 20th field after it.
        .and_then(|stat| stat.rsplit_once(')')?.1.split_ascii_whitespace().nth(19))
    {
        phase(&format!("exec {ticks}"));
    }
    phase("main");
}
