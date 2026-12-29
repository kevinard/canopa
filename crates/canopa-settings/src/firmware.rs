//! Firmware updates for the About page, through fwupd's own command line tool.
//!
//! `fwupdmgr --json` lists devices and updates without asking anything. It also
//! refreshes the catalog, downloads and checks the files and hands them to the
//! fwupd daemon, which asks for authorization through polkit.
use crate::live::{LiveAction, LiveService, ServiceError};
use futures_util::{FutureExt, StreamExt, future::BoxFuture, stream::BoxStream};
use serde::Deserialize;
use std::{ffi::OsStr, path::PathBuf, process::Stdio, time::Duration};

/// The daemon starts on demand and probes the hardware first.
const READ: Duration = Duration::from_secs(60);
const DOWNLOAD: Duration = Duration::from_secs(5 * 60);
const INSTALL: Duration = Duration::from_secs(60 * 60);
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
/// `fwupdmgr` had nothing to do.
const NOTHING: i32 = 2;
/// `FWUPD_UPDATE_STATE_NEEDS_REBOOT`.
const NEEDS_REBOOT: u32 = 4;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Device {
    name: String,
    device_id: String,
    version: String,
    summary: String,
    flags: Vec<String>,
    update_state: u32,
    releases: Vec<Release>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Release {
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Devices {
    #[serde(default)]
    devices: Vec<Device>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Remotes {
    #[serde(default)]
    remotes: Vec<Remote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
struct Remote {
    kind: String,
    enabled: bool,
    mtime: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Failure {
    error: FailureText,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FailureText {
    message: String,
}

/// When an update takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Immediately,
    Restart,
    Shutdown,
}

/// A device whose firmware the catalog knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Firmware {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub version: String,
    /// The version that can be installed.
    pub update: Option<String>,
    pub finish: Finish,
    /// Installed, and waiting for a restart.
    pub waiting: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirmwareState {
    pub devices: Vec<Firmware>,
    /// When the catalog was last downloaded, in Unix seconds.
    pub checked: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirmwareAction {
    /// Download the catalog again.
    Check,
    /// Install the newest version on a device.
    Update(String),
}

impl LiveAction for FirmwareAction {
    fn control(&self) -> String {
        match self {
            Self::Check => "firmware-check".into(),
            Self::Update(id) => format!("firmware-{id}"),
        }
    }
}

#[derive(Clone)]
pub struct FirmwareService {
    program: PathBuf,
}

impl Default for FirmwareService {
    fn default() -> Self {
        Self::with("fwupdmgr".into())
    }
}

fn parse<'a, T: Deserialize<'a>>(text: &'a str) -> Result<T, ServiceError> {
    serde_json::from_str(text)
        .map_err(|_| ServiceError::Failed(fl!("settings-firmware-unexpected")))
}

/// Devices the catalog knows, with the newest version of those in `updates`.
fn listed(devices: Vec<Device>, updates: Vec<Device>) -> Vec<Firmware> {
    let mut found: Vec<_> = devices
        .into_iter()
        .filter_map(|device| {
            let has = |flag: &str| device.flags.iter().any(|name| name == flag);
            let update = updates
                .iter()
                .find(|update| update.device_id == device.device_id)
                // Newest first.
                .and_then(|update| update.releases.first())
                .map(|release| release.version.clone());
            let waiting = device.update_state == NEEDS_REBOOT;
            let finish = if has("needs-shutdown") {
                Finish::Shutdown
            } else if has("needs-reboot") {
                Finish::Restart
            } else {
                Finish::Immediately
            };
            (!device.device_id.is_empty()
                && !device.name.is_empty()
                && (update.is_some() || waiting || (has("supported") && has("updatable"))))
            .then(|| Firmware {
                update: update.filter(|_| !waiting),
                finish,
                waiting,
                id: device.device_id,
                name: device.name,
                summary: device.summary,
                version: device.version,
            })
        })
        .collect();
    found.sort_by_key(|device| (device.update.is_none(), device.name.to_lowercase()));
    found
}

impl FirmwareService {
    /// A service on another `fwupdmgr` (tests).
    pub fn with(program: PathBuf) -> Self {
        Self { program }
    }

    async fn run<I: AsRef<OsStr>>(
        &self,
        args: impl IntoIterator<Item = I>,
        deadline: Duration,
    ) -> Result<String, ServiceError> {
        // Not killed when Settings closes: an installation must finish.
        let output = tokio::process::Command::new(&self.program)
            .args(args)
            .arg("--json")
            .stdin(Stdio::null())
            .output();
        let output = tokio::time::timeout(deadline, output)
            .await
            .map_err(|_| ServiceError::Failed(fl!("settings-firmware-timed-out")))?
            .map_err(|_| ServiceError::Unavailable(fl!("settings-firmware-missing")))?;
        if output.stdout.len() > MAX_OUTPUT {
            return Err(ServiceError::Failed(fl!("settings-firmware-unexpected")));
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() || output.status.code() == Some(NOTHING) {
            return Ok(text);
        }
        let reason = serde_json::from_str::<Failure>(&text)
            .map(|failure| failure.error.message)
            .ok()
            .or_else(|| {
                String::from_utf8_lossy(&output.stderr)
                    .lines()
                    .map(str::trim)
                    .rfind(|line| !line.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        let reason: String = reason
            .chars()
            .filter(|c| !c.is_control())
            .take(300)
            .collect();
        Err(ServiceError::Failed(if reason.is_empty() {
            fl!("settings-firmware-failed")
        } else {
            reason
        }))
    }

    async fn read(&self) -> Result<FirmwareState, ServiceError> {
        let devices = self
            .run(["get-devices", "--no-metadata-check"], READ)
            .await?;
        let devices = parse::<Devices>(&devices)?.devices;
        let updates = self
            .run(
                [
                    "get-updates",
                    "--no-metadata-check",
                    "--no-remote-check",
                    "--no-unreported-check",
                ],
                READ,
            )
            .await?;
        let updates = match updates.trim() {
            "" => Vec::new(),
            text => parse::<Devices>(text)?.devices,
        };
        let remotes = self.run(["get-remotes"], READ).await?;
        let checked = parse::<Remotes>(&remotes)?
            .remotes
            .iter()
            .filter(|remote| remote.enabled && remote.kind == "download" && remote.mtime > 0)
            .map(|remote| remote.mtime)
            .max();
        Ok(FirmwareState {
            devices: listed(devices, updates),
            checked,
        })
    }
}

impl LiveService for FirmwareService {
    /// `None` when fwupd is missing or does not work, which hides the section.
    type State = Option<FirmwareState>;
    type Action = FirmwareAction;

    fn name(&self) -> String {
        "fwupd".into()
    }

    fn snapshot(&self) -> BoxFuture<'static, Result<Self::State, ServiceError>> {
        let service = self.clone();
        async move {
            Ok(match service.read().await {
                Ok(state) => Some(state),
                Err(ServiceError::Unavailable(_)) => None,
                Err(error) => {
                    eprintln!("fwupd: {error}");
                    None
                }
            })
        }
        .boxed()
    }

    /// The page reads the state when it opens and after each action.
    fn updates(&self) -> BoxStream<'static, Result<Self::State, ServiceError>> {
        futures_util::stream::pending().boxed()
    }

    fn apply(
        &self,
        action: FirmwareAction,
    ) -> BoxFuture<'static, Result<Option<Self::State>, ServiceError>> {
        let service = self.clone();
        async move {
            match action {
                // Asked for explicitly, so a catalog from today is replaced too.
                FirmwareAction::Check => service.run(["refresh", "--force"], DOWNLOAD).await?,
                FirmwareAction::Update(id) => {
                    service
                        .run(
                            [
                                "update",
                                id.as_str(),
                                "--assume-yes",
                                "--no-metadata-check",
                                "--no-remote-check",
                                "--no-unreported-check",
                                "--no-reboot-check",
                            ],
                            INSTALL,
                        )
                        .await?
                }
            };
            service.read().await.map(|state| Some(Some(state)))
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// An `fwupdmgr` that answers from files, and installs by swapping them.
    const PROGRAM: &str = r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
echo "$*" >> calls
case "$1" in
    get-devices) cat devices.json ;;
    get-updates) if [ -e updates.json ]; then cat updates.json; else exit 2; fi ;;
    get-remotes) echo '{"Remotes":[{"Kind":"directory","Enabled":true,"Mtime":9},{"Kind":"download","Enabled":true,"Mtime":1700000000},{"Kind":"download","Enabled":false,"Mtime":1800000000}]}' ;;
    update) rm updates.json; mv after.json devices.json; echo '{}' ;;
    refresh) echo '{"Error":{"Domain":"FwupdError","Code":1,"Message":"Could not resolve host"}}'; exit 1 ;;
esac
"#;

    fn device(name: &str, id: &str, version: &str, flags: &str, state: u32) -> String {
        format!(
            r#"{{"Name":"{name}","DeviceId":"{id}","Version":"{version}","Flags":[{flags}],"UpdateState":{state}}}"#
        )
    }

    #[tokio::test]
    async fn updates_are_listed_and_installed() {
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name);
        std::fs::write(at("fwupdmgr"), PROGRAM).unwrap();
        std::fs::set_permissions(at("fwupdmgr"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let known = r#""updatable","supported","needs-reboot""#;
        let list = |system: String| {
            format!(
                r#"{{"Devices":[{},{},{},{{"DeviceId":"4"}}]}}"#,
                device(
                    "Disk",
                    "2",
                    "7",
                    r#""updatable","supported","needs-shutdown""#,
                    0
                ),
                // Not in the catalog, so there is nothing to say about it.
                device("Processor", "3", "0x43b", r#""internal""#, 0),
                system,
            )
        };
        std::fs::write(
            at("devices.json"),
            list(device("System Firmware", "1", "1.8.0", known, 0)),
        )
        .unwrap();
        std::fs::write(
            at("after.json"),
            list(device("System Firmware", "1", "1.8.0", known, NEEDS_REBOOT)),
        )
        .unwrap();
        std::fs::write(
            at("updates.json"),
            r#"{"Devices":[{"Name":"System Firmware","DeviceId":"1","Releases":[{"Version":"1.9.2"},{"Version":"1.9.0"}]}]}"#,
        )
        .unwrap();
        let service = FirmwareService::with(at("fwupdmgr"));

        let state = service.snapshot().await.unwrap().unwrap();
        assert_eq!(state.checked, Some(1_700_000_000));
        let [system, disk] = state.devices.as_slice() else {
            panic!("{:?}", state.devices);
        };
        assert_eq!(system.update.as_deref(), Some("1.9.2"));
        assert_eq!(system.finish, Finish::Restart);
        assert_eq!(
            (disk.update.as_ref(), disk.finish),
            (None, Finish::Shutdown)
        );

        assert_eq!(
            service.apply(FirmwareAction::Check).await,
            Err(ServiceError::Failed("Could not resolve host".into()))
        );
        let state = service
            .apply(FirmwareAction::Update("1".into()))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let system = state
            .devices
            .iter()
            .find(|device| device.id == "1")
            .unwrap();
        assert!(system.waiting && system.update.is_none());
        let calls = std::fs::read_to_string(at("calls")).unwrap();
        assert!(calls.contains("update 1 --assume-yes") && !calls.contains("\nupdate --"));

        let missing = FirmwareService::with(at("nothing"));
        assert_eq!(missing.snapshot().await, Ok(None));
    }
}
