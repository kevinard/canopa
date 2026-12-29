//! Local processes that ask for authentication, for display only.
//!
//! A process chooses its own name, so [`program_name`] is only what it calls
//! itself. [`program`] reports the file it runs, which it cannot choose.
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

/// The file a process runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// Only an administrator can change this file.
    Installed(PathBuf),
    /// The installed file was replaced or removed after the process started.
    Replaced(PathBuf),
    /// Somebody else can change this file, or it is not where the process says.
    Other(PathBuf),
    /// The process is gone or does not allow a look.
    Unknown,
}

/// Whether root owns `path` and every folder above it, and nobody else may
/// write to them.
fn protected(path: &Path) -> bool {
    path.is_absolute()
        && path.ancestors().all(|part| {
            std::fs::symlink_metadata(part)
                .is_ok_and(|meta| meta.uid() == 0 && meta.mode() & 0o022 == 0)
        })
}

/// The file process `pid` runs.
///
/// A process may live in its own mount namespace, where any file can appear at
/// any path. The path counts only when it leads to the same file here.
pub fn program(pid: u32) -> Program {
    let exe = PathBuf::from(format!("/proc/{pid}/exe"));
    let (Ok(path), Ok(running)) = (std::fs::read_link(&exe), std::fs::metadata(&exe)) else {
        return Program::Unknown;
    };
    if std::fs::metadata(&path)
        .is_ok_and(|here| (here.dev(), here.ino()) == (running.dev(), running.ino()))
    {
        return if protected(&path) {
            Program::Installed(path)
        } else {
            Program::Other(path)
        };
    }
    match path
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
    {
        Some(before) if running.nlink() == 0 && running.uid() == 0 => {
            Program::Replaced(before.into())
        }
        _ => Program::Other(path),
    }
}

/// Whether the program at `path` runs whatever script it is given, so its own
/// file says little about who asked.
pub fn runs_scripts(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    // `python3.14` is `python`.
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    [
        "bash",
        "bun",
        "busybox",
        "dash",
        "deno",
        "env",
        "fish",
        "gjs",
        "gjs-console",
        "java",
        "ksh",
        "lua",
        "luajit",
        "node",
        "nodejs",
        "nu",
        "perl",
        "php",
        "pwsh",
        "python",
        "ruby",
        "sh",
        "tclsh",
        "zsh",
    ]
    .contains(&name)
        || name.starts_with("ld-linux")
}

/// The package that installed `path`, from Canopa's or Arch's package manager.
/// Takes up to two seconds, so call it from a worker.
pub fn package(path: &Path) -> Option<String> {
    [
        ("/usr/bin/cps", &["owner"][..]),
        ("/usr/bin/pacman", &["-Qqo", "--"][..]),
    ]
    .into_iter()
    .filter(|(tool, _)| Path::new(tool).is_file())
    .find_map(|(tool, args)| {
        let mut child = std::process::Command::new(tool)
            .args(args)
            .arg(path)
            .env_clear()
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        let mut output = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(child.stdout.take()?, 4096),
            &mut output,
        )
        .ok()?;
        let name: String = output
            .split_whitespace()
            .next()?
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        (status.success() && !name.is_empty()).then_some(name)
    })
}

/// The program name from the command line, or the kernel's short name.
pub fn program_name(pid: u32) -> Option<String> {
    let clean = |name: &str| {
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect::<String>()
            .trim()
            .to_owned();
        (!name.is_empty()).then_some(name)
    };
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .ok()
        .and_then(|line| {
            let first = line.split(|byte| *byte == 0).next()?.to_vec();
            let first = String::from_utf8_lossy(&first).into_owned();
            clean(first.rsplit('/').next()?)
        })
        .or_else(|| {
            std::fs::read_to_string(format!("/proc/{pid}/comm"))
                .ok()
                .and_then(|name| clean(&name))
        })
}

/// The parent process ID, from `/proc/PID/stat`.
pub fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may contain spaces and parentheses; fields follow the last ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// This host's name, to tell local requesters from forwarded ones.
pub fn hostname() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer outlives the call and its length is passed.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
        return None;
    }
    let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
    std::str::from_utf8(&buffer[..end]).ok().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_installed_only_when_nobody_else_can_change_its_file() {
        let run = |path: &Path| {
            let mut child = std::process::Command::new(path).arg("30").spawn().unwrap();
            // The kernel swaps the file in when the child has started it.
            let started = std::fs::canonicalize(path).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while std::fs::read_link(format!("/proc/{}/exe", child.id())).ok()
                != Some(started.clone())
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            let found = program(child.id());
            child.kill().unwrap();
            child.wait().unwrap();
            found
        };
        let sleep = std::fs::canonicalize("/usr/bin/sleep").unwrap();
        // A build sandbox may own its system files itself.
        if protected(&sleep) {
            assert_eq!(run(&sleep), Program::Installed(sleep.clone()));
        }
        let root = tempfile::tempdir().unwrap();
        let copy = root.path().canonicalize().unwrap().join("sleep");
        std::fs::copy(&sleep, &copy).unwrap();
        assert_eq!(run(&copy), Program::Other(copy.clone()));
        assert_eq!(program(u32::MAX), Program::Unknown);
        assert!(runs_scripts(Path::new("/usr/bin/python3.14")));
        assert!(runs_scripts(Path::new("/usr/bin/bash")));
        assert!(!runs_scripts(Path::new("/usr/bin/bashtop")));
        assert!(!runs_scripts(Path::new("/usr/bin/nm-connection-editor")));
    }

    #[test]
    fn this_process_is_named_and_has_a_parent() {
        let pid = std::process::id();
        assert!(super::program_name(pid).is_some());
        assert!(super::parent(pid).is_some_and(|parent| parent != pid));
        assert!(super::program_name(u32::MAX).is_none());
    }
}
