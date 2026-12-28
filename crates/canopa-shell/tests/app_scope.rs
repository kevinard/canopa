//! The `--app-scope --watch` helper against real processes.
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Runs `script` as a watched launch and returns what the Shell hears about it.
fn ending(script: &str) -> Option<serde_json::Value> {
    let dir = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(dir.path().join("canopa-shell.sock")).unwrap();
    let mut helper = Command::new(env!("CARGO_BIN_EXE_canopa-shell"))
        .args(["--app-scope", "org.example.App.desktop", "--watch", "ab12"])
        .args(["--", "sh", "-c", script])
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    listener.set_nonblocking(true).unwrap();
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(_) if helper.try_wait().unwrap().is_some() => return None,
            Err(_) => {
                assert!(std::time::Instant::now() < deadline, "the helper hangs");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    socket.set_nonblocking(false).unwrap();
    let mut request = Vec::new();
    socket.read_to_end(&mut request).unwrap();
    let response = br#"{"type":"accepted"}"#;
    socket.write_all(b"NIRIBAR_IPC_JSON_V1\n").unwrap();
    socket
        .write_all(&(response.len() as u64).to_be_bytes())
        .unwrap();
    socket.write_all(response).unwrap();
    drop(socket);
    helper.wait().unwrap();
    Some(serde_json::from_slice(&request[b"NIRIBAR_IPC_JSON_V1\n".len() + 8..]).unwrap())
}

fn report(ending: &str) -> Option<serde_json::Value> {
    Some(serde_json::json!({"type": "launch-ended", "launch": "ab12", "ending": ending}))
}

#[test]
fn the_helper_reports_how_an_application_ended() {
    // `gio launch` exits once the application runs, leaving it to the helper.
    assert_eq!(ending("(sleep 0.3; exit 3) & exit 0"), report("failed"));
    assert_eq!(
        ending("(sleep 0.3; kill -SEGV $BASHPID) & exit 0"),
        report("failed")
    );
    assert_eq!(ending("(sleep 0.3) & exit 0"), report("finished"));
    // The launcher itself fails, for example on an invalid desktop entry.
    assert_eq!(ending("exit 2"), report("failed"));
}

#[test]
fn the_helper_leaves_a_running_application_alone() {
    assert_eq!(ending("sleep 12 & exit 0"), None);
    // Nor is a wrapper that starts the real program and exits the end of it.
    assert_eq!(ending("(sleep 0.3; sleep 2 & exit 0) & exit 0"), None);
}
