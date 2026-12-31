//! `canopa-session` with stand-ins for systemd, D-Bus and Settings that record each call.
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const PROGRAMS: [&str; 4] = [
    "systemctl",
    "busctl",
    "dbus-update-activation-environment",
    "canopa-settings",
];
const STUB: &str = r#"#!/bin/sh
echo "${0##*/} $* [$XDG_CURRENT_DESKTOP $NIRI_CONFIG $CANOPA_SESSION_PID $GREETD_SOCK]" >> "$TEST_CALLS"
case "$*" in
*is-active*) [ -n "$TEST_ACTIVE" ] ;;
*list-units*) [ -z "$TEST_FAILED" ] || echo "$TEST_FAILED loaded failed failed Fixture" ;;
*--wait*) [ -z "$TEST_WAIT" ] || exec sleep 60; exit "${TEST_STATUS:-0}" ;;
esac
"#;

struct Fixture {
    root: tempfile::TempDir,
    command: Command,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let tools = root.path().join("tools");
        fs::create_dir(&tools).unwrap();
        for name in PROGRAMS {
            let path = tools.join(name);
            fs::write(&path, STUB).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let service = root.path().join("org.freedesktop.Notifications.service");
        fs::write(&service, "").unwrap();

        // Nothing here may reach the session that runs the tests.
        let mut command = Command::new(env!("CARGO_BIN_EXE_canopa-session"));
        command
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env("XDG_RUNTIME_DIR", root.path().join("runtime"))
            .env("GREETD_SOCK", "greeter")
            .env("TEST_CALLS", root.path().join("calls"))
            .arg("--compositor")
            .arg(&service)
            .arg("--notifications")
            .arg(&service)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self { root, command }
    }

    fn env(mut self, name: &str, value: &str) -> Self {
        self.command.env(name, value);
        self
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn activation(&self) -> PathBuf {
        self.root
            .path()
            .join("runtime/dbus-1/services/org.freedesktop.Notifications.service")
    }

    fn run(&mut self) -> (ExitStatus, String) {
        let output = self.command.output().unwrap();
        (output.status, String::from_utf8(output.stderr).unwrap())
    }
}

fn position(calls: &[String], part: &str) -> usize {
    calls
        .iter()
        .position(|call| call.contains(part))
        .unwrap_or_else(|| panic!("no {part} in {calls:#?}"))
}

#[test]
fn a_session_is_prepared_started_and_cleaned_up_with_its_exit_code() {
    let mut fixture = Fixture::new().env("TEST_STATUS", "27");
    let (status, _) = fixture.run();
    assert_eq!(status.code(), Some(27));

    let calls = fixture.calls();
    let config = fixture.root.path().join("config/canopa/niri.kdl");
    let settings = &calls[position(&calls, "canopa-settings init-session")];
    assert!(settings.contains(&format!("[canopa:niri {} ", config.display())));
    // The login manager's socket stays out of the session.
    assert!(settings.ends_with(" ]"), "{settings}");

    let order = [
        "canopa-settings init-session",
        "systemctl --user unset-environment",
        "systemctl --user import-environment",
        "dbus-update-activation-environment --all",
        "systemctl --user stop xdg-desktop-portal.service xdg-desktop-portal-canopa.service",
        "busctl",
        "systemctl --user --wait start canopa-compositor.service",
        "systemctl --user start --job-mode=replace-irreversibly canopa-shutdown.target",
        "dbus-update-activation-environment WAYLAND_DISPLAY= ",
    ]
    .map(|part| position(&calls, part));
    assert!(order.is_sorted(), "{calls:#?}");

    let imported = &calls[order[2]];
    for name in ["CANOPA_SESSION_PID", "QT_QPA_PLATFORMTHEME", "HOME"] {
        assert!(imported.contains(name), "{name} in {imported}");
    }
    assert!(!imported.contains("GREETD_SOCK"));
    let cleared = &calls[calls.len() - 2];
    assert!(cleared.contains("unset-environment") && cleared.contains("QT_QPA_PLATFORMTHEME"));
    assert!(!calls.iter().any(|call| call.contains("reset-failed")));
}

#[test]
fn only_units_that_failed_are_reset() {
    let unit = "canopa-compositor.service";
    let mut fixture = Fixture::new().env("TEST_FAILED", unit);
    assert!(fixture.run().0.success());
    let calls = fixture.calls();
    let reset = position(&calls, &format!("systemctl --user reset-failed {unit} ["));
    assert!(reset < position(&calls, "--wait"));
}

#[test]
fn a_second_session_is_refused_before_any_change() {
    let mut fixture = Fixture::new().env("TEST_ACTIVE", "1");
    let (status, error) = fixture.run();
    assert_eq!(status.code(), Some(1));
    assert!(error.contains("already running"), "{error}");
    assert_eq!(fixture.calls().len(), 1);
}

#[test]
fn a_chosen_qt_theme_is_kept() {
    let mut fixture = Fixture::new().env("QT_QPA_PLATFORMTHEME", "qt6ct");
    assert!(fixture.run().0.success());
    let calls = fixture.calls();
    assert!(!calls[calls.len() - 2].contains("QT_QPA_PLATFORMTHEME"));
}

#[test]
fn printing_the_contract_changes_nothing() {
    let mut fixture = Fixture::new();
    let output = fixture.command.arg("--print-command").output().unwrap();
    assert!(output.status.success());
    let contract: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(contract["command"][4], "canopa-compositor.service");
    assert_eq!(
        contract["environment"]["XDG_CURRENT_DESKTOP"],
        "canopa:niri"
    );
    assert!(fixture.calls().is_empty());
}

#[test]
fn a_signal_stops_the_session_and_clears_the_environment() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        let mut fixture = Fixture::new().env("TEST_WAIT", "1");
        let mut process = fixture.command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !fixture.calls().iter().any(|call| call.contains("--wait")) {
            assert!(Instant::now() < deadline, "{:#?}", fixture.calls());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(fixture.activation().is_symlink());

        // SAFETY: the child was not waited for, so the ID is still its own.
        unsafe { libc::kill(process.id() as i32, signal) };
        assert_eq!(process.wait().unwrap().code(), Some(128 + signal));

        assert!(!fixture.activation().is_symlink());
        let calls = fixture.calls();
        let after = &calls[position(&calls, "--wait") + 1..];
        // Notify's activation goes first, so nothing restarts it while stopping.
        assert!(position(after, "busctl") < position(after, "canopa-shutdown.target"));
        assert!(after[after.len() - 2].contains("unset-environment"));
        assert!(after[after.len() - 1].starts_with("dbus-update-activation-environment"));
    }
}
