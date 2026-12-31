//! Starts a Canopa desktop session for the login manager and waits for its end.
//!
//! The process lives as long as the session, because the login manager takes its
//! exit for a logout. It only prepares and cleans up: systemd runs the session.
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs, io,
    os::unix::{
        fs::{DirBuilderExt, symlink},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::Duration,
};
use tokio::signal::unix::{Signal, SignalKind, signal};

/// Variables of an earlier desktop, removed before and after the session.
const VARIABLES: [&str; 9] = [
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "NIRI_SOCKET",
    "NIRI_CONFIG",
    "CANOPA_SESSION",
    "CANOPA_SESSION_PID",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
];
/// Variables of the login manager that the session must not inherit.
const GREETER_VARIABLES: [&str; 6] = [
    "GREETD_SOCK",
    "NOTIFY_SOCKET",
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "NIRI_SOCKET",
    "SYSTEMD_EXEC_PID",
];
const QT_PLATFORM_THEME: &str = "QT_QPA_PLATFORMTHEME";
const START: [&str; 4] = ["--user", "--wait", "start", "canopa-compositor.service"];
/// Units whose earlier failure must not stop this session from starting them.
const UNITS: [&str; 10] = [
    "canopa-compositor.service",
    "canopa-session.target",
    "canopa-setup.service",
    "canopa-shell.service",
    "canopa-notify.service",
    "canopa-wallpaper.service",
    "canopa-lock.service",
    "canopa-polkit.service",
    "canopa-idle.service",
    "canopa-display-profiles.service",
];

/// Installed files the session needs.
pub struct Installation {
    pub compositor: PathBuf,
    /// Starts Notify for a notification sent before it is ready or while it restarts.
    pub notifications: PathBuf,
}

/// The variables that make a session a Canopa session.
fn session_variables() -> Result<BTreeMap<&'static str, OsString>> {
    let config = canopa_config::config_home()?.join("canopa/niri.kdl");
    let mut variables = BTreeMap::from([
        ("CANOPA_SESSION", "1".into()),
        ("NIRI_CONFIG", config.into()),
        ("XDG_CURRENT_DESKTOP", "canopa:niri".into()),
        ("XDG_SESSION_DESKTOP", "canopa".into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
    ]);
    // Qt applications reach Canopa's file chooser and other portal dialogs through
    // this theme (ADR 0154). One the user already chose (qt6ct, kvantum, …) is kept.
    if std::env::var_os(QT_PLATFORM_THEME).is_none_or(|theme| theme.is_empty()) {
        variables.insert(QT_PLATFORM_THEME, "xdgdesktopportal".into());
    }
    Ok(variables)
}

/// The session's variables and command as JSON.
pub fn contract() -> Result<String> {
    let environment: BTreeMap<_, _> = session_variables()?
        .into_iter()
        .map(|(name, value)| (name, value.to_string_lossy().into_owned()))
        .collect();
    let command: Vec<_> = ["systemctl"].into_iter().chain(START).collect();
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "environment": environment,
        "command": command,
    }))?)
}

fn systemctl(arguments: &[&str]) -> Command {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(arguments);
    command
}

fn check(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("{:?}", command.get_program()))?;
    ensure!(status.success(), "{:?}: {status}", command.get_program());
    Ok(())
}

/// Runs a step that the ones after it must not depend on.
fn attempt(command: &mut Command) {
    if let Err(error) = command.status() {
        eprintln!("canopa-session: {:?}: {error}", command.get_program());
    }
}

/// Runs the session until it ends, and returns the exit code to report.
pub async fn run(installation: &Installation) -> Result<u8> {
    for unit in [
        "canopa-compositor.service",
        "niri.service",
        "graphical-session.target",
    ] {
        if systemctl(&["--quiet", "is-active", unit])
            .status()?
            .success()
        {
            bail!(fl!("session-already-running"));
        }
    }
    ensure!(
        installation.compositor.is_file(),
        fl!("session-not-installed")
    );

    let mut variables = session_variables()?;
    variables.insert("CANOPA_SESSION_PID", std::process::id().to_string().into());
    match in_session(&mut Command::new("canopa-settings"), &variables)
        .arg("init-session")
        .status()
    {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!(fl!("session-not-installed"))
        }
        status => ensure!(status?.success(), "canopa-settings init-session failed"),
    }

    // From here on, a signal ends the session in order instead of this process.
    let mut termination = Termination::new()?;
    let mut waiter = None;
    let result = async {
        prepare(&variables)?;
        // Waiting is what lets the runtime see a signal that arrived meanwhile.
        if let Ok(code) = tokio::time::timeout(Duration::from_millis(1), termination.recv()).await {
            return Ok(code);
        }
        activate_notifications(installation, true);
        let mut start = Command::new("systemctl");
        in_session(start.args(START), &variables);
        let waiter = waiter.insert(tokio::process::Command::from(start).spawn()?);
        tokio::select! {
            status = waiter.wait() => Ok(exit_code(status?)),
            code = termination.recv() => Ok(code),
        }
    }
    .await;

    // First, so that a notification sent while stopping cannot restart Notify.
    activate_notifications(installation, false);
    if let Some(waiter) = &mut waiter {
        attempt(&mut systemctl(&[
            "start",
            "--job-mode=replace-irreversibly",
            "canopa-shutdown.target",
        ]));
        stop(waiter).await;
    }
    let mut names = VARIABLES.to_vec();
    if variables.contains_key(QT_PLATFORM_THEME) {
        names.push(QT_PLATFORM_THEME);
    }
    attempt(systemctl(&["unset-environment"]).args(&names));
    attempt(
        Command::new("dbus-update-activation-environment")
            .args(names.iter().map(|name| format!("{name}="))),
    );
    result
}

/// Gives `command` the environment of the session.
fn in_session<'a>(
    command: &'a mut Command,
    variables: &BTreeMap<&str, OsString>,
) -> &'a mut Command {
    for name in GREETER_VARIABLES {
        command.env_remove(name);
    }
    command.envs(variables)
}

/// Passes the environment to the services and clears what an earlier desktop left.
fn prepare(variables: &BTreeMap<&str, OsString>) -> Result<()> {
    let inherited = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| !GREETER_VARIABLES.iter().any(|greeter| name == greeter));
    check(systemctl(&["unset-environment"]).args(VARIABLES))?;
    check(
        in_session(&mut systemctl(&["import-environment"]), variables)
            .args(inherited)
            .args(variables.keys()),
    )?;
    check(
        in_session(
            &mut Command::new("dbus-update-activation-environment"),
            variables,
        )
        .arg("--all"),
    )?;
    // Discard frontend and backend instances carrying the previous desktop environment.
    check(&mut systemctl(&[
        "stop",
        "xdg-desktop-portal.service",
        "xdg-desktop-portal-canopa.service",
    ]))?;

    // A fresh user manager has not loaded these units and refuses to reset them.
    let output = systemctl(&[
        "list-units",
        "--state=failed",
        "--plain",
        "--no-legend",
        "--no-pager",
    ])
    .args(UNITS)
    .stderr(Stdio::inherit())
    .output()?;
    ensure!(
        output.status.success(),
        "systemctl list-units: {}",
        output.status
    );
    let list = String::from_utf8(output.stdout)?;
    let mut failed = list
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .peekable();
    if failed.peek().is_some() {
        check(systemctl(&["reset-failed"]).args(failed))?;
    }
    Ok(())
}

fn exit_code(status: ExitStatus) -> u8 {
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default());
    code as u8
}

/// Offers Notify's activation file to D-Bus for this session only.
///
/// The runtime directory is searched before the installed services, so Notify wins
/// over another notification daemon's activation file, and other desktops never see
/// it. The session works without it.
fn activate_notifications(installation: &Installation, enabled: bool) {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").filter(|path| !path.is_empty()) else {
        return;
    };
    let service = &installation.notifications;
    let Some(name) = service.file_name().filter(|_| service.is_file()) else {
        return;
    };
    let directory = Path::new(&runtime).join("dbus-1/services");
    if let Err(error) = replace_link(
        &directory,
        &directory.join(name),
        enabled.then_some(service),
    ) {
        eprintln!("canopa-session: notification activation: {error}");
        return;
    }
    attempt(Command::new("busctl").args([
        "--user",
        "--quiet",
        "call",
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ReloadConfig",
    ]));
}

fn replace_link(directory: &Path, link: &Path, target: Option<&PathBuf>) -> io::Result<()> {
    match fs::remove_file(link) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if let Some(target) = target {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)?;
        symlink(target, link)?;
    }
    Ok(())
}

/// Asks `child` to end, and insists after five seconds.
async fn stop(child: &mut tokio::process::Child) {
    // It has no ID once it ended and was waited for.
    let Some(id) = child.id() else { return };
    // SAFETY: the child was not waited for, so the ID is still its own.
    unsafe { libc::kill(id as i32, libc::SIGTERM) };
    if tokio::time::timeout(Duration::from_secs(5), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
}

/// The signals that end the session.
struct Termination {
    interrupt: Signal,
    terminate: Signal,
    hangup: Signal,
}

impl Termination {
    fn new() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    /// Waits for one of them, and returns the exit code that names it.
    async fn recv(&mut self) -> u8 {
        let signal = tokio::select! {
            _ = self.interrupt.recv() => libc::SIGINT,
            _ = self.terminate.recv() => libc::SIGTERM,
            _ = self.hangup.recv() => libc::SIGHUP,
        };
        128 + signal as u8
    }
}
