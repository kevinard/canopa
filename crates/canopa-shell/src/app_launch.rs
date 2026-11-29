//! Starting applications for the desktop session, shared by Canopa Shell and
//! its panel providers. Application lifetime belongs to the session, never to
//! the process that asked.
use std::io;
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

/// Start `argv` as an application of the desktop session: Niri spawns it
/// when it runs (with an activation token of its own), otherwise a systemd
/// user scope. Its lifetime never belongs to the caller: not its process
/// group, which Shell panel providers lose when their panel closes, nor its
/// service. The program is resolved against the caller's PATH first.
pub async fn launch(argv: &[String]) -> io::Result<()> {
    let program = argv
        .first()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| io::Error::other("application launch requires a program"))?;
    let executable = executable_path(program).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "application executable is unavailable",
        )
    })?;
    // Resolve against this launcher's cwd/PATH before handing off to niri,
    // whose working directory and PATH can differ.
    let mut argv = argv.to_vec();
    argv[0] = executable
        .to_str()
        .ok_or_else(|| io::Error::other("application executable path is not UTF-8"))?
        .into();
    if let Some(path) = std::env::var_os(niri_ipc::socket::SOCKET_PATH_ENV) {
        // A failed/ambiguous handoff must not be retried through a second launcher.
        launch_through_niri(Path::new(&path), &argv).await?;
    } else {
        // --scope moves the launcher out of canopa-shell.service before it execs the app.
        // Scope mode also preserves the caller's graphical-session environment.
        // A process group of its own, and its output on stderr: a panel
        // provider's stdout is its protocol.
        let mut child = std::process::Command::new("systemd-run")
            .args(["--user", "--scope", "--collect", "--quiet", "--"])
            .args(argv)
            .process_group(0)
            .stdin(std::process::Stdio::null())
            .stdout(std::io::stderr().as_fd().try_clone_to_owned()?)
            .spawn()?;
        std::thread::spawn(move || match child.wait() {
            Ok(status) if status.success() => {}
            result => {
                tracing::warn!(target: "canopa_shell::launcher", ?result, "application scope exited unsuccessfully; see launcher stderr")
            }
        });
    }
    Ok(())
}

pub fn executable_path(program: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let executable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return executable(Path::new(program))
            .then(|| std::path::absolute(program).ok())
            .flatten();
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|path| path.join(program))
        .find(|path| executable(path))
        .and_then(|path| std::path::absolute(path).ok())
}

pub async fn launch_through_niri(path: &Path, argv: &[String]) -> io::Result<()> {
    niri_action(
        path,
        niri_ipc::Action::Spawn {
            command: argv.to_vec(),
        },
    )
    .await
}
/// Ask Niri to perform `action`.
pub async fn run_niri_action(action: niri_ipc::Action) -> io::Result<()> {
    let path = std::env::var_os(niri_ipc::socket::SOCKET_PATH_ENV)
        .ok_or_else(|| io::Error::other("Niri is unavailable"))?;
    niri_action(Path::new(&path), action).await
}
pub async fn niri_action(path: &Path, action: niri_ipc::Action) -> io::Result<()> {
    tokio::time::timeout(Duration::from_secs(2), async {
        let mut stream = tokio::net::UnixStream::connect(path).await?;
        let request = niri_ipc::Request::Action(action);
        let mut request = serde_json::to_vec(&request)?;
        request.push(b'\n');
        stream.write_all(&request).await?;
        let mut line = String::new();
        tokio::io::BufReader::new(stream)
            .take(65537)
            .read_line(&mut line)
            .await?;
        if line.len() > 65536 {
            return Err(io::Error::other("oversized niri launch response"));
        }
        match serde_json::from_str::<niri_ipc::Reply>(&line)
            .map_err(|_| io::Error::other("invalid niri launch response"))?
        {
            Ok(niri_ipc::Response::Handled) => Ok(()),
            _ => Err(io::Error::other("niri rejected application launch")),
        }
    })
    .await
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "niri application handoff timed out",
        )
    })?
}
