//! Who records right now: the bar's indicators and their panel.
//!
//! The Shell follows PipeWire, cameras opened directly and Niri's screen
//! recordings, and offers the result as `org.canopa.Shell.Privacy` so the panel
//! provider shows when each recording began. Every source reports its changes;
//! nothing is polled.
use canopa_apps::DesktopApplication;
use canopa_services::recording::{self, Reader, Recording};
use niri_ipc::{Cast, CastKind, CastTarget};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

pub use canopa_services::recording::Kind;

pub const SERVICE: &str = "org.canopa.Shell.Privacy";
pub const PATH: &str = "/org/canopa/Shell/Privacy";
pub const INTERFACE: &str = "org.canopa.Shell.Privacy";

/// One application using one kind of source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub kind: Kind,
    /// Empty when nothing names the program.
    pub application: String,
    /// The desktop entry's icon, a name or a path.
    pub icon: Option<String>,
    /// What part of the screen it sees.
    pub target: Option<Target>,
    /// Unix seconds when the Shell first saw it.
    pub since: u64,
    /// Niri's session, for a screen recording Niri can stop.
    pub cast: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A connector, such as `DP-1`.
    Output(String),
    Window,
}

/// `Microphone`, `Camera` or `Screen` in the person's language.
pub fn kind_name(kind: Kind) -> String {
    match kind {
        Kind::Screen => fl!("shell-privacy-screen"),
        Kind::Camera => fl!("shell-privacy-camera"),
        Kind::Microphone => fl!("shell-privacy-microphone"),
    }
}

impl Use {
    pub fn application_name(&self) -> String {
        if self.application.is_empty() {
            fl!("shell-privacy-unknown-application")
        } else {
            self.application.clone()
        }
    }
}

struct Service(watch::Receiver<Vec<Use>>);

#[zbus::interface(name = "org.canopa.Shell.Privacy")]
impl Service {
    /// The uses as JSON.
    #[zbus(property)]
    fn uses(&self) -> zbus::fdo::Result<String> {
        serde_json::to_string(&*self.0.borrow())
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }
}

/// Follow every source, until `sender` closes.
pub async fn run(sender: watch::Sender<Vec<Use>>) {
    let connection = async {
        zbus::connection::Builder::session()?
            .serve_at(PATH, Service(sender.subscribe()))?
            .name(SERVICE)?
            .build()
            .await
    }
    .await
    .inspect_err(|error| {
        tracing::warn!(target: "canopa_shell::privacy", %error, "recording panel unavailable");
    })
    .ok();
    let mut graph = recording::watch();
    let (cameras_sender, mut cameras) = watch::channel(Vec::new());
    let watching = async {
        if let Err(error) = recording::watch_camera_devices(cameras_sender).await {
            tracing::warn!(target: "canopa_shell::privacy", %error, "camera devices unavailable");
        }
        std::future::pending::<()>().await
    };
    tokio::pin!(watching);
    let mut events = crate::niri_events::Events::default();
    let mut casts = BTreeMap::new();
    let mut names = Names::default();
    loop {
        let mut sources = graph.borrow_and_update().clone();
        sources.extend(cameras.borrow_and_update().iter().cloned());
        let found = names
            .resolve(gather(&sources, &casts, recording::program))
            .await;
        let changed = sender.send_if_modified(|current| {
            let found = with_start(found, current, now());
            let changed = *current != found;
            *current = found;
            changed
        });
        if changed && let Some(connection) = &connection {
            announce(connection).await;
        }
        loop {
            let relevant = tokio::select! {
                () = &mut watching => false,
                () = sender.closed() => return,
                Ok(()) = graph.changed() => true,
                Ok(()) = cameras.changed() => true,
                event = events.next() => follow(&mut casts, event.as_deref()),
            };
            if relevant {
                break;
            }
        }
    }
}

async fn announce(connection: &zbus::Connection) {
    let Ok(service) = connection
        .object_server()
        .interface::<_, Service>(PATH)
        .await
    else {
        return;
    };
    let _ = service
        .get()
        .await
        .uses_changed(service.signal_emitter())
        .await;
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Apply one event of Niri; true when it concerns screen recordings.
fn follow(casts: &mut BTreeMap<u64, Cast>, event: Option<&str>) -> bool {
    let Some(event) = event else {
        let had = !casts.is_empty();
        casts.clear();
        return had;
    };
    if !event.starts_with(r#"{"Cast"#) {
        return false;
    }
    match serde_json::from_str(event) {
        Ok(niri_ipc::Event::CastsChanged { casts: all }) => {
            *casts = all.into_iter().map(|cast| (cast.stream_id, cast)).collect();
        }
        Ok(niri_ipc::Event::CastStartedOrChanged { cast }) => {
            casts.insert(cast.stream_id, cast);
        }
        Ok(niri_ipc::Event::CastStopped { stream_id }) => {
            casts.remove(&stream_id);
        }
        _ => return false,
    }
    true
}

/// A use before its application is looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    kind: Kind,
    reader: Reader,
    target: Option<Target>,
    cast: Option<u64>,
}

/// Join what the sources report. Niri knows which part of the screen is
/// recorded and can stop it; PipeWire knows who reads the stream.
fn gather(
    recordings: &[Recording],
    casts: &BTreeMap<u64, Cast>,
    program: impl Fn(u32) -> Option<Reader>,
) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut add = |new: Found| {
        if !found.iter().any(|known| {
            known.kind == new.kind && known.reader == new.reader && known.cast == new.cast
        }) {
            found.push(new);
        }
    };
    for cast in casts.values().filter(|cast| cast.is_active) {
        // A cursor stream accompanies the picture's own.
        if cast.kind == CastKind::ExtImageCopyCaptureCursor {
            continue;
        }
        let reader = match cast.pid {
            Some(pid) => u32::try_from(pid).ok().and_then(&program),
            None => recordings
                .iter()
                .find(|recording| recording.source.is_some() && recording.source == cast.pw_node_id)
                .map(|recording| recording.reader.clone()),
        }
        .unwrap_or_default();
        // The desktop's own previews of windows are no recording.
        if cast.pid.is_some() && reader.application.contains("canopa") {
            continue;
        }
        add(Found {
            kind: Kind::Screen,
            reader,
            target: match &cast.target {
                CastTarget::Output { name } => Some(Target::Output(name.clone())),
                CastTarget::Window { .. } => Some(Target::Window),
                CastTarget::Nothing {} => None,
            },
            cast: (cast.kind == CastKind::PipeWire).then_some(cast.session_id),
        });
    }
    for recording in recordings {
        let known = casts
            .values()
            .any(|cast| recording.source.is_some() && cast.pw_node_id == recording.source);
        if !known {
            add(Found {
                kind: recording.kind,
                reader: recording.reader.clone(),
                target: None,
                cast: None,
            });
        }
    }
    found.sort_by(|a, b| (a.kind, &a.reader).cmp(&(b.kind, &b.reader)));
    found
}

/// Keep when each use that goes on began.
fn with_start(mut uses: Vec<Use>, before: &[Use], now: u64) -> Vec<Use> {
    for new in &mut uses {
        new.since = before
            .iter()
            .find(|old| {
                old.kind == new.kind && old.application == new.application && old.cast == new.cast
            })
            .map_or(now, |old| old.since);
    }
    uses
}

/// Names and icons of the readers met so far, from their desktop entries.
#[derive(Default)]
struct Names(BTreeMap<Reader, (String, Option<String>)>);

impl Names {
    async fn resolve(&mut self, found: Vec<Found>) -> Vec<Use> {
        let unknown: Vec<Reader> = found
            .iter()
            .map(|found| &found.reader)
            .filter(|reader| !self.0.contains_key(reader))
            .cloned()
            .collect();
        // Desktop entries are read again only for a reader not met before.
        if !unknown.is_empty() {
            let names = tokio::task::spawn_blocking(move || {
                let installed = canopa_apps::discover_installed_applications().unwrap_or_default();
                unknown
                    .into_iter()
                    .map(|reader| {
                        let name = match entry(&reader, &installed) {
                            Some(entry) => (entry.name.clone(), entry.icon.clone()),
                            None => (reader.application.clone(), None),
                        };
                        (reader, name)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            self.0.extend(names);
        }
        found
            .into_iter()
            .map(|found| {
                let (application, icon) = self.0.get(&found.reader).cloned().unwrap_or_default();
                Use {
                    kind: found.kind,
                    application,
                    icon,
                    target: found.target,
                    since: 0,
                    cast: found.cast,
                }
            })
            .collect()
    }
}

/// The desktop entry of a reader: by its IDs, then by the program it runs.
fn entry<'a>(
    reader: &Reader,
    installed: &'a [DesktopApplication],
) -> Option<&'a DesktopApplication> {
    reader.ids.iter().find_map(|id| {
        canopa_apps::match_desktop_application_for_app_id(id, installed).or_else(|| {
            installed
                .iter()
                .find(|entry| entry.exec_program.as_deref() == Some(id.as_str()))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(name: &str) -> Reader {
        Reader {
            application: name.into(),
            ids: vec![name.into()],
        }
    }

    fn cast(stream: u64, kind: CastKind, node: Option<u32>, pid: Option<i32>) -> Cast {
        Cast {
            stream_id: stream,
            session_id: stream + 100,
            kind,
            target: CastTarget::Output {
                name: "DP-1".into(),
            },
            is_dynamic_target: false,
            is_active: true,
            pid,
            pw_node_id: node,
        }
    }

    #[test]
    fn a_screen_recording_joins_what_niri_and_pipewire_know() {
        let recordings = [
            Recording {
                kind: Kind::Screen,
                reader: reader("obs"),
                source: Some(7),
            },
            Recording {
                kind: Kind::Microphone,
                reader: reader("obs"),
                source: Some(1),
            },
        ];
        let casts = BTreeMap::from([
            (1, cast(1, CastKind::PipeWire, Some(7), None)),
            (2, cast(2, CastKind::ExtImageCopyCapture, None, Some(42))),
            (3, cast(3, CastKind::ExtImageCopyCapture, None, Some(43))),
        ]);
        let found = gather(&recordings, &casts, |pid| {
            Some(reader(if pid == 42 {
                "wf-recorder"
            } else {
                "canopa-shell"
            }))
        });
        let output = Some(Target::Output("DP-1".into()));
        assert_eq!(
            found,
            [
                Found {
                    kind: Kind::Screen,
                    reader: reader("obs"),
                    target: output.clone(),
                    cast: Some(101),
                },
                Found {
                    kind: Kind::Screen,
                    reader: reader("wf-recorder"),
                    target: output,
                    cast: None,
                },
                Found {
                    kind: Kind::Microphone,
                    reader: reader("obs"),
                    target: None,
                    cast: None,
                },
            ]
        );
    }

    #[test]
    fn a_use_keeps_its_start_while_others_come_and_go() {
        let new = |application: &str| Use {
            kind: Kind::Microphone,
            application: application.into(),
            icon: None,
            target: None,
            since: 0,
            cast: None,
        };
        let first = with_start(vec![new("Firefox")], &[], 10);
        let second = with_start(vec![new("Firefox"), new("OBS Studio")], &first, 20);
        assert_eq!([second[0].since, second[1].since], [10, 20]);
    }
}
