//! Canopa Cloud (`org.canopa.Sync1`) session D-Bus client and Direction C UI surfaces:
//! sidebar Spaces, context-menu actions, Inspector Cloud/Conflicts/History section, and status bar.
//!
//! All D-Bus calls run asynchronously off the UI thread; when `canopa-syncd` is not running,
//! every surface stays quietly absent with zero errors or polling overhead.
use super::accessibility_ui::{Node, semantic};
use super::{chrome::Icon, *};
use canopa_theme::ColorRole;
use iced::{
    Alignment, Length, Subscription, Task,
    font::Weight,
    widget::{column, container, row, rule, text},
};
use serde::Deserialize;
use std::collections::HashMap;

const BUS_NAME: &str = "org.canopa.Sync1";
const OBJECT_PATH: &str = "/org/canopa/Sync1";
const INTERFACE_NAME: &str = "org.canopa.Sync1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct SpaceStatus {
    pub space_id: String,
    pub name: String,
    #[serde(default)]
    pub mode: String,
    pub target: PathBuf,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub is_vault: bool,
    #[serde(default)]
    pub conflict_count: usize,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub(super) struct CacheStats {
    #[serde(default)]
    pub chunk_count: usize,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub pending_count: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct RevisionSummary {
    pub revision_id: String,
    pub device_id: String,
    pub updated_at_ms: u64,
    pub total_size: u64,
    #[serde(default)]
    pub chunk_count: usize,
    #[serde(default)]
    pub hydrated_chunks: usize,
    #[serde(default)]
    pub conflict_filename: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct PathDetails {
    pub space_id: String,
    pub space_name: String,
    #[serde(default)]
    pub is_vault: bool,
    #[serde(default)]
    pub rel_path: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub node_peer: Option<u64>,
    #[serde(default)]
    pub node_counter: Option<i32>,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub cached_bytes: u64,
    #[serde(default)]
    pub total_chunks: usize,
    #[serde(default)]
    pub cached_chunks: usize,
    #[serde(default)]
    pub primary: Option<RevisionSummary>,
    #[serde(default)]
    pub conflicts: Vec<RevisionSummary>,
    #[serde(default)]
    pub history: Vec<RevisionSummary>,
}

#[derive(Clone, Debug)]
pub(super) enum Event {
    Snapshot {
        spaces: Vec<SpaceStatus>,
        cache: Option<CacheStats>,
        changed_target: Option<PathBuf>,
    },
    Inspected(PathBuf, Option<Box<PathDetails>>),
    Hydrate(PathBuf),
    Dehydrate(PathBuf),
    SyncSpace(String),
    ResolveConflict {
        space_id: String,
        node_peer: u64,
        node_counter: i32,
        keep_revision_id: String,
        path: PathBuf,
    },
    KeepBoth {
        path: PathBuf,
        conflict_revision_id: String,
    },
    DismissConflicts(PathBuf),
    RestoreRevision {
        path: PathBuf,
        revision_id: String,
    },
    OpenRevision {
        window: window::Id,
        path: PathBuf,
        revision_id: String,
        conflict_filename: Option<String>,
        preview: bool,
    },
    CompareConflict {
        window: window::Id,
        primary_path: PathBuf,
        conflict_path: PathBuf,
    },
    ActionFinished {
        path: Option<PathBuf>,
        error: Option<String>,
    },
    Materialized {
        window: window::Id,
        materialized: Result<PathBuf, String>,
        preview: bool,
    },
}

#[derive(Default)]
pub(super) struct State {
    enabled: bool,
    pub spaces: Vec<SpaceStatus>,
    pub cache: Option<CacheStats>,
    pub inspected: HashMap<PathBuf, Option<PathDetails>>,
    pub busy: bool,
    pub error: Option<String>,
}

impl State {
    pub fn start() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }

    pub fn space_for_path(&self, path: &Path) -> Option<&SpaceStatus> {
        self.spaces
            .iter()
            .filter(|space| path.starts_with(&space.target))
            .max_by_key(|space| space.target.as_os_str().len())
    }

    pub fn details_for(&self, path: &Path) -> Option<&PathDetails> {
        self.inspected.get(path).and_then(Option::as_ref)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if !self.enabled {
            return Subscription::none();
        }
        Subscription::run(dbus_watch_stream)
    }
}

fn dbus_watch_stream() -> impl iced::futures::Stream<Item = Message> {
    use iced::futures::{SinkExt, StreamExt, channel::mpsc};

    iced::stream::channel(16, |mut output: mpsc::Sender<Message>| async move {
        let Ok(conn) = zbus::Connection::session().await else {
            std::future::pending::<()>().await;
            return;
        };

        // Initial snapshot if `canopa-syncd` is already running.
        let (spaces, cache) = fetch_snapshot(&conn).await;
        if !spaces.is_empty() || cache.is_some() {
            let _ = output
                .send(Message::Cloud(Event::Snapshot {
                    spaces,
                    cache,
                    changed_target: None,
                }))
                .await;
        }

        // Listen for `SpaceChanged` signals from `org.canopa.Sync1` and bus name owner changes
        // so starting/stopping `canopa-syncd` updates the sidebar automatically.
        let Ok(rule_space) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(INTERFACE_NAME)
            .and_then(|b| b.member("SpaceChanged"))
            .map(|b| b.build())
        else {
            std::future::pending::<()>().await;
            return;
        };
        let Ok(rule_owner) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .and_then(|b| b.arg(0, BUS_NAME))
            .map(|b| b.build())
        else {
            std::future::pending::<()>().await;
            return;
        };

        let Ok(mut stream_space) =
            zbus::MessageStream::for_match_rule(rule_space, &conn, Some(32)).await
        else {
            std::future::pending::<()>().await;
            return;
        };
        let Ok(mut stream_owner) =
            zbus::MessageStream::for_match_rule(rule_owner, &conn, Some(8)).await
        else {
            std::future::pending::<()>().await;
            return;
        };

        loop {
            let changed_target = tokio::select! {
                msg = stream_space.next() => {
                    let Some(Ok(msg)) = msg else { break; };
                    msg.body()
                        .deserialize::<(String, String, u64)>()
                        .ok()
                        .map(|(_, target, _)| PathBuf::from(target))
                }
                msg = stream_owner.next() => {
                    if msg.is_none() {
                        break;
                    }
                    None
                }
            };
            let (spaces, cache) = fetch_snapshot(&conn).await;
            if output
                .send(Message::Cloud(Event::Snapshot {
                    spaces,
                    cache,
                    changed_target,
                }))
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

async fn fetch_snapshot(conn: &zbus::Connection) -> (Vec<SpaceStatus>, Option<CacheStats>) {
    let spaces = call_string(conn, "ListSpaces", &())
        .await
        .ok()
        .and_then(|json| serde_json::from_str::<Vec<SpaceStatus>>(&json).ok())
        .unwrap_or_default();
    let cache = if spaces.is_empty() {
        None
    } else {
        call_string(conn, "CacheStats", &())
            .await
            .ok()
            .and_then(|json| serde_json::from_str::<CacheStats>(&json).ok())
    };
    (spaces, cache)
}

async fn call_string<B: serde::Serialize + zbus::zvariant::DynamicType>(
    conn: &zbus::Connection,
    method: &str,
    body: &B,
) -> Result<String, String> {
    let reply = conn
        .call_method(
            Some(BUS_NAME),
            OBJECT_PATH,
            Some(INTERFACE_NAME),
            method,
            body,
        )
        .await
        .map_err(|e| e.to_string())?;
    reply
        .body()
        .deserialize::<String>()
        .map_err(|e| e.to_string())
}

async fn call_unit<B: serde::Serialize + zbus::zvariant::DynamicType>(
    conn: &zbus::Connection,
    method: &str,
    body: &B,
) -> Result<(), String> {
    conn.call_method(
        Some(BUS_NAME),
        OBJECT_PATH,
        Some(INTERFACE_NAME),
        method,
        body,
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl Desktop {
    /// Request async cloud metadata inspection for `path` when it lives inside a Canopa Space.
    pub(super) fn cloud_inspect_path(&self, path: &Path) -> Task<Message> {
        if !self.cloud.enabled || self.cloud.space_for_path(path).is_none() {
            return Task::none();
        }
        let path = path.to_owned();
        Task::perform(
            async move {
                let Ok(conn) = zbus::Connection::session().await else {
                    return (path, None);
                };
                let arg = path.to_string_lossy().into_owned();
                let details = call_string(&conn, "InspectLocalPath", &(arg,))
                    .await
                    .ok()
                    .and_then(|json| serde_json::from_str::<Option<PathDetails>>(&json).ok())
                    .flatten();
                (path, details)
            },
            |(path, details)| Message::Cloud(Event::Inspected(path, details.map(Box::new))),
        )
    }

    pub(super) fn cloud_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Snapshot {
                spaces,
                cache,
                changed_target,
            } => {
                self.cloud.spaces = spaces;
                self.cloud.cache = cache;
                let mut tasks = Vec::new();
                if let Some(target) = changed_target {
                    // Refresh any open tab viewing inside `target` and re-inspect open side panels.
                    let to_refresh: Vec<(window::Id, PathBuf)> = self
                        .windows
                        .iter()
                        .filter_map(|(win_id, window)| {
                            let tab = window.tabs.get(window.active)?;
                            let path = tab.path().to_owned();
                            path.starts_with(&target).then_some((*win_id, path))
                        })
                        .collect();
                    for (win_id, path) in to_refresh {
                        tasks.push(self.navigate(win_id, path, Navigation::Refresh, None));
                    }
                }
                let panel_paths: Vec<PathBuf> = self
                    .windows
                    .values()
                    .filter_map(|w| w.properties.as_ref())
                    .filter(|p| p.paths.len() == 1)
                    .map(|p| p.paths[0].clone())
                    .collect();
                for path in panel_paths {
                    tasks.push(self.cloud_inspect_path(&path));
                }
                Task::batch(tasks)
            }
            Event::Inspected(path, details) => {
                self.cloud.inspected.insert(path, details.map(|d| *d));
                Task::none()
            }
            Event::Hydrate(path) => {
                self.cloud.busy = true;
                self.cloud.error = None;
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            conn.call_method(
                                Some(BUS_NAME),
                                OBJECT_PATH,
                                Some(INTERFACE_NAME),
                                "HydrateLocalPath",
                                &(arg,),
                            )
                            .await
                            .map_err(|e| e.to_string())?;
                            Ok::<(), String>(())
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::Dehydrate(path) => {
                self.cloud.busy = true;
                self.cloud.error = None;
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_string(&conn, "DehydrateLocalPath", &(arg,)).await?;
                            Ok::<(), String>(())
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::SyncSpace(space_id) => {
                self.cloud.busy = true;
                self.cloud.error = None;
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_string(&conn, "TriggerSync", &(space_id,)).await?;
                            Ok::<(), String>(())
                        }
                        .await;
                        res.err()
                    },
                    |error| Message::Cloud(Event::ActionFinished { path: None, error }),
                )
            }
            Event::ResolveConflict {
                space_id,
                node_peer,
                node_counter,
                keep_revision_id,
                path,
            } => {
                self.cloud.busy = true;
                self.cloud.error = None;
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_unit(
                                &conn,
                                "ResolveConflict",
                                &(space_id, node_peer, node_counter, keep_revision_id),
                            )
                            .await
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::KeepBoth {
                path,
                conflict_revision_id,
            } => {
                self.cloud.busy = true;
                self.cloud.error = None;
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_string(&conn, "KeepBothLocalPath", &(arg, conflict_revision_id))
                                .await?;
                            Ok::<(), String>(())
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::DismissConflicts(path) => {
                self.cloud.busy = true;
                self.cloud.error = None;
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_unit(&conn, "DismissConflictsLocalPath", &(arg,)).await
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::RestoreRevision { path, revision_id } => {
                self.cloud.busy = true;
                self.cloud.error = None;
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            call_unit(&conn, "RestoreLocalPathRevision", &(arg, revision_id)).await
                        }
                        .await;
                        (path, res.err())
                    },
                    |(path, error)| {
                        Message::Cloud(Event::ActionFinished {
                            path: Some(path),
                            error,
                        })
                    },
                )
            }
            Event::OpenRevision {
                window,
                path,
                revision_id,
                conflict_filename,
                preview,
            } => {
                // Conflict siblings already exist directly beside `path`; open them immediately.
                if let Some(cname) = conflict_filename
                    && let Some(parent) = path.parent()
                {
                    let conflict_path = parent.join(cname);
                    if conflict_path.exists() {
                        return self.open_materialized(window, conflict_path, preview);
                    }
                }
                let arg = path.to_string_lossy().into_owned();
                Task::perform(
                    async move {
                        let res = async {
                            let conn = zbus::Connection::session()
                                .await
                                .map_err(|e| e.to_string())?;
                            let out = call_string(
                                &conn,
                                "MaterializeRevisionToTemp",
                                &(arg, revision_id),
                            )
                            .await?;
                            Ok::<PathBuf, String>(PathBuf::from(out))
                        }
                        .await;
                        (window, res, preview)
                    },
                    |(window, materialized, preview)| {
                        Message::Cloud(Event::Materialized {
                            window,
                            materialized,
                            preview,
                        })
                    },
                )
            }
            Event::CompareConflict {
                window,
                primary_path,
                conflict_path,
            } => {
                let launched = std::thread::Builder::new()
                    .name("files-cloud-compare".into())
                    .spawn(move || launch_compare(&primary_path, &conflict_path));
                if launched.is_err() {
                    self.cloud.error = Some("failed to launch comparison tool".into());
                }
                let _ = window;
                Task::none()
            }
            Event::Materialized {
                window,
                materialized,
                preview,
            } => match materialized {
                Ok(path) => self.open_materialized(window, path, preview),
                Err(err) => {
                    self.cloud.error = Some(err);
                    Task::none()
                }
            },
            Event::ActionFinished { path, error } => {
                self.cloud.busy = false;
                self.cloud.error = error;
                let mut tasks = vec![Task::perform(
                    async {
                        let Ok(conn) = zbus::Connection::session().await else {
                            return (Vec::new(), None);
                        };
                        fetch_snapshot(&conn).await
                    },
                    |(spaces, cache)| {
                        Message::Cloud(Event::Snapshot {
                            spaces,
                            cache,
                            changed_target: None,
                        })
                    },
                )];
                if let Some(p) = path {
                    tasks.push(self.cloud_inspect_path(&p));
                    if let Some(parent) = p.parent() {
                        let wins: Vec<(window::Id, PathBuf)> = self
                            .windows
                            .iter()
                            .filter_map(|(win_id, w)| {
                                let tab = w.tabs.get(w.active)?;
                                (tab.path() == parent || p.starts_with(tab.path()))
                                    .then(|| (*win_id, tab.path().to_owned()))
                            })
                            .collect();
                        for (win_id, dir) in wins {
                            tasks.push(self.navigate(win_id, dir, Navigation::Refresh, None));
                        }
                    }
                } else {
                    let wins: Vec<(window::Id, PathBuf)> = self
                        .windows
                        .iter()
                        .filter_map(|(win_id, w)| {
                            let tab = w.tabs.get(w.active)?;
                            self.cloud
                                .space_for_path(tab.path())
                                .map(|_| (*win_id, tab.path().to_owned()))
                        })
                        .collect();
                    for (win_id, dir) in wins {
                        tasks.push(self.navigate(win_id, dir, Navigation::Refresh, None));
                    }
                }
                Task::batch(tasks)
            }
        }
    }

    fn open_materialized(
        &mut self,
        window: window::Id,
        path: PathBuf,
        preview: bool,
    ) -> Task<Message> {
        if preview {
            return self.preview_path(window, path);
        }
        let _ = std::thread::Builder::new()
            .name("files-cloud-open".into())
            .spawn(move || {
                let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
            });
        Task::none()
    }
}

fn launch_compare(primary: &Path, conflict: &Path) {
    let candidates: &[(&str, &[&str])] = &[
        ("meld", &[]),
        ("code", &["--diff"]),
        ("kdiff3", &[]),
        ("kompare", &[]),
        ("bcompare", &[]),
    ];
    for (bin, extra) in candidates {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(*extra).arg(primary).arg(conflict);
        if cmd.spawn().is_ok() {
            return;
        }
    }
    // Fallback when no GUI diff tool is installed: open both files in the default application.
    let _ = std::process::Command::new("xdg-open").arg(primary).spawn();
    let _ = std::process::Command::new("xdg-open").arg(conflict).spawn();
}

/// Direction C sidebar Spaces rows (flat hairline-separated rows, zero decorative section subtitle).
pub(super) fn sidebar_places<'a>(
    desktop: &'a Desktop,
    window: window::Id,
) -> Option<Element<'a, Message>> {
    if desktop.cloud.spaces.is_empty() {
        return None;
    }
    let appearance = &desktop.configuration.appearance;
    let body_size = appearance.typography().body_size.px();
    let label_size = appearance.typography().label_size.px();
    let tab = desktop.active(window)?;
    let tab_path = tab.path();

    let mut list = column![].spacing(2);
    for space in &desktop.cloud.spaces {
        if desktop.picker.is_some() && !space.active {
            continue;
        }
        let active = tab_path == space.target || tab_path.starts_with(&space.target);
        let mut font = canopa_ui::font(appearance);
        if active {
            font.weight = Weight::Semibold;
        }
        let icon = if space.is_vault {
            Icon::Lock
        } else {
            Icon::Cloud
        };
        let label = chrome::single_line(
            space.name.as_str(),
            font,
            body_size,
            None,
            tab.location.is_none() && desktop.action_menu.is_none(),
        );
        let mut content = canopa_ui::direction::row([
            desktop
                .icons
                .chrome(icon, 17.0, if active { 1.0 } else { 0.82 }),
            label,
        ])
        .spacing(9)
        .align_y(Alignment::Center);
        if space.conflict_count > 0 {
            content = content.push(
                text(format!("!{}", space.conflict_count))
                    .font(canopa_ui::font(appearance))
                    .size(label_size)
                    .color(chrome::ink(appearance, ColorRole::Warning)),
            );
        }
        let message = Message::Go(window, space.target.clone());
        let button = canopa_ui::styled_action(
            content,
            Some(message.clone()),
            canopa_ui::Action::Quiet,
            false,
            appearance,
        )
        .width(Length::Fill);
        let button: Element<'a, Message> = if active {
            container(button)
                .width(Length::Fill)
                .style(move |_| chrome::sidebar_current(appearance))
                .into()
        } else {
            button.into()
        };
        let node = Node::option(space.name.clone(), active)
            .key(format!("files-cloud-space-{}", space.space_id))
            .on_click(Some(message));
        list = list.push(super::drag_ui::target_region(
            desktop,
            window,
            tab,
            space.target.clone(),
            None,
            2,
            semantic(node, button),
        ));
    }
    Some(list.into())
}

/// Compact Direction C status bar summary when browsing inside a Canopa Space.
pub(super) fn status_summary<'a>(
    desktop: &'a Desktop,
    tab_path: &Path,
) -> Option<Element<'a, Message>> {
    let space = desktop.cloud.space_for_path(tab_path)?;
    let appearance = &desktop.configuration.appearance;
    let font = canopa_ui::font(appearance);
    let label_size = appearance.typography().label_size.px();

    let (status_text, status_color) = if space.conflict_count > 0 {
        (
            fl!("files-cloud-conflicts-count", count = space.conflict_count),
            chrome::ink(appearance, ColorRole::Warning),
        )
    } else if space.is_vault {
        (
            fl!("files-cloud-vault-synced"),
            chrome::ink(appearance, ColorRole::Success),
        )
    } else {
        (
            fl!("files-cloud-synced"),
            chrome::ink(appearance, ColorRole::Success),
        )
    };

    let mut items = row![
        text(status_text)
            .font(font)
            .size(label_size)
            .color(status_color)
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    if let Some(cache) = &desktop.cloud.cache {
        items = items.push(
            text(fl!(
                "files-cloud-cached-total",
                size = super::listing_ui::size(cache.total_bytes)
            ))
            .font(font)
            .size(label_size)
            .color(chrome::ink(appearance, ColorRole::Muted)),
        );
    }

    Some(items.into())
}

/// Direction C Cloud, Conflicts, and History section rendered inside the Properties side panel.
pub(super) fn inspector_section<'a>(
    desktop: &'a Desktop,
    owner: window::Id,
    path: &'a Path,
    compact: bool,
) -> Option<Element<'a, Message>> {
    let space = desktop.cloud.space_for_path(path)?;
    let appearance = &desktop.configuration.appearance;
    let font = canopa_ui::font(appearance);
    let mut bold = font;
    bold.weight = Weight::Semibold;
    let label_size = appearance.typography().label_size.px();
    let value_size = if compact {
        label_size + 1.0
    } else {
        appearance.typography().body_size.px()
    };
    let muted = chrome::ink(appearance, ColorRole::Muted);
    let warn = chrome::ink(appearance, ColorRole::Warning);
    let ok = chrome::ink(appearance, ColorRole::Success);
    let key_width = if compact { 62.0 } else { 112.0 };

    let details = desktop.cloud.details_for(path);
    let state_str = details.map(|d| d.state.as_str()).unwrap_or("local");
    let (state_label, state_color) = match state_str {
        "conflict" => (fl!("files-cloud-state-conflict"), warn),
        "cloud" => (fl!("files-cloud-state-cloud"), muted),
        _ => (fl!("files-cloud-state-local"), ok),
    };

    let mut body = column![
        row![
            text(fl!("files-cloud-section"))
                .font(bold)
                .size(value_size)
                .width(Length::Fill),
            text(state_label)
                .font(font)
                .size(label_size)
                .color(state_color),
        ]
        .align_y(Alignment::Center),
        row![
            text(fl!("files-cloud-space"))
                .font(font)
                .size(value_size)
                .color(muted)
                .width(key_width),
            text(if space.is_vault {
                fl!("files-cloud-vault-space", name = space.name.clone())
            } else {
                space.name.clone()
            })
            .font(font)
            .size(value_size)
            .color(if space.is_vault {
                ok
            } else {
                chrome::ink(appearance, ColorRole::Text)
            }),
        ]
        .spacing(8),
    ]
    .spacing(8);

    if let Some(d) = details
        && d.total_bytes > 0
    {
        let cached_text = if d.total_chunks > 0 && d.cached_chunks < d.total_chunks {
            format!(
                "{} ({} / {})",
                super::listing_ui::size(d.cached_bytes),
                d.cached_chunks,
                d.total_chunks
            )
        } else {
            format!(
                "{} / {}",
                super::listing_ui::size(d.cached_bytes),
                super::listing_ui::size(d.total_bytes)
            )
        };
        body = body.push(
            row![
                text(fl!("files-cloud-cached"))
                    .font(font)
                    .size(value_size)
                    .color(muted)
                    .width(key_width),
                text(cached_text).font(font).size(value_size),
            ]
            .spacing(8),
        );
    }

    // Primary cloud actions (`Keep offline` / `Free up space`, `Sync now`).
    let mut actions = row![].spacing(6).align_y(Alignment::Center);
    let busy = desktop.cloud.busy;
    if let Some(d) = details
        && d.primary.is_some()
    {
        if d.cached_chunks < d.total_chunks {
            actions = actions.push(compact_btn(
                fl!("files-cloud-keep-offline"),
                (!busy).then(|| Message::Cloud(Event::Hydrate(path.to_owned()))),
                appearance,
            ));
        } else {
            actions = actions.push(compact_btn(
                fl!("files-cloud-free-up-space"),
                (!busy).then(|| Message::Cloud(Event::Dehydrate(path.to_owned()))),
                appearance,
            ));
        }
    }
    actions = actions.push(compact_btn(
        fl!("files-cloud-sync-now"),
        (!busy).then(|| Message::Cloud(Event::SyncSpace(space.space_id.clone()))),
        appearance,
    ));
    body = body.push(actions);

    if let Some(err) = &desktop.cloud.error {
        body = body.push(
            text(err.clone())
                .font(font)
                .size(label_size)
                .color(chrome::ink(appearance, ColorRole::Danger)),
        );
    }

    // Conflict resolution block (Compare, Keep both, Resolve + per-revision Open / Keep).
    if let Some(d) = details
        && !d.conflicts.is_empty()
    {
        body = body.push(rule::horizontal(1).style(chrome::divider));
        let first_conflict = &d.conflicts[0];
        let mut conflict_actions = row![].spacing(6).align_y(Alignment::Center);
        if let Some(cname) = &first_conflict.conflict_filename
            && let Some(parent) = path.parent()
        {
            conflict_actions = conflict_actions.push(compact_btn(
                fl!("files-cloud-compare"),
                Some(Message::Cloud(Event::CompareConflict {
                    window: owner,
                    primary_path: path.to_owned(),
                    conflict_path: parent.join(cname),
                })),
                appearance,
            ));
        }
        conflict_actions = conflict_actions
            .push(compact_btn(
                fl!("files-cloud-keep-both"),
                (!busy).then(|| {
                    Message::Cloud(Event::KeepBoth {
                        path: path.to_owned(),
                        conflict_revision_id: first_conflict.revision_id.clone(),
                    })
                }),
                appearance,
            ))
            .push(compact_btn(
                fl!("files-cloud-resolve"),
                (!busy).then(|| Message::Cloud(Event::DismissConflicts(path.to_owned()))),
                appearance,
            ));
        body = body.push(conflict_actions);

        if let (Some(peer), Some(counter)) = (d.node_peer, d.node_counter) {
            if let Some(primary) = &d.primary {
                body = body.push(revision_row(
                    format!(
                        "{} ({})",
                        short_device(&primary.device_id),
                        fl!("files-cloud-primary")
                    ),
                    primary,
                    path,
                    owner,
                    &d.space_id,
                    peer,
                    counter,
                    busy,
                    appearance,
                ));
            }
            for rev in &d.conflicts {
                body = body.push(revision_row(
                    short_device(&rev.device_id),
                    rev,
                    path,
                    owner,
                    &d.space_id,
                    peer,
                    counter,
                    busy,
                    appearance,
                ));
            }
        }
    }

    // Retained File History block (Preview + Restore).
    if let Some(d) = details
        && !d.history.is_empty()
    {
        body = body.push(rule::horizontal(1).style(chrome::divider));
        body = body.push(
            row![
                text(fl!("files-cloud-history"))
                    .font(bold)
                    .size(value_size)
                    .width(Length::Fill),
                text(fl!("files-cloud-versions", count = d.history.len()))
                    .font(font)
                    .size(label_size)
                    .color(muted),
            ]
            .align_y(Alignment::Center),
        );
        for rev in d.history.iter().take(8) {
            let meta_time = format_ms(rev.updated_at_ms);
            let meta_sub = format!(
                "{} · {}",
                super::listing_ui::size(rev.total_size),
                short_device(&rev.device_id)
            );
            body = body.push(
                row![
                    column![
                        text(meta_time).font(font).size(label_size),
                        text(meta_sub)
                            .font(font)
                            .size(label_size - 1.0)
                            .color(muted),
                    ]
                    .width(Length::Fill),
                    compact_btn(
                        fl!("files-cloud-preview"),
                        Some(Message::Cloud(Event::OpenRevision {
                            window: owner,
                            path: path.to_owned(),
                            revision_id: rev.revision_id.clone(),
                            conflict_filename: None,
                            preview: true,
                        })),
                        appearance,
                    ),
                    compact_btn(
                        fl!("files-cloud-restore"),
                        (!busy).then(|| Message::Cloud(Event::RestoreRevision {
                            path: path.to_owned(),
                            revision_id: rev.revision_id.clone(),
                        })),
                        appearance,
                    ),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
    }

    Some(chrome::section_card(appearance, body).into())
}

#[allow(clippy::too_many_arguments)]
fn revision_row<'a>(
    title: String,
    rev: &RevisionSummary,
    path: &Path,
    owner: window::Id,
    space_id: &str,
    node_peer: u64,
    node_counter: i32,
    busy: bool,
    appearance: &'a canopa_theme::Appearance,
) -> Element<'a, Message> {
    let font = canopa_ui::font(appearance);
    let label_size = appearance.typography().label_size.px();
    let muted = chrome::ink(appearance, ColorRole::Muted);
    let short_rev: String = rev.revision_id.chars().take(6).collect();
    let subtitle = format!(
        "{} · {} · {}",
        format_ms(rev.updated_at_ms),
        super::listing_ui::size(rev.total_size),
        short_rev
    );
    column![
        row![
            text(title).font(font).size(label_size).width(Length::Fill),
            compact_btn(
                fl!("files-cloud-open"),
                Some(Message::Cloud(Event::OpenRevision {
                    window: owner,
                    path: path.to_owned(),
                    revision_id: rev.revision_id.clone(),
                    conflict_filename: rev.conflict_filename.clone(),
                    preview: false,
                })),
                appearance,
            ),
            compact_btn(
                fl!("files-cloud-keep"),
                (!busy).then(|| Message::Cloud(Event::ResolveConflict {
                    space_id: space_id.to_owned(),
                    node_peer,
                    node_counter,
                    keep_revision_id: rev.revision_id.clone(),
                    path: path.to_owned(),
                })),
                appearance,
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
        text(subtitle)
            .font(font)
            .size(label_size - 1.0)
            .color(muted),
    ]
    .spacing(2)
    .into()
}

fn compact_btn<'a>(
    label: String,
    on_press: Option<Message>,
    appearance: &'a canopa_theme::Appearance,
) -> Element<'a, Message> {
    let font = canopa_ui::font(appearance);
    let size = appearance.typography().label_size.px();
    canopa_ui::styled_action(
        text(label).font(font).size(size),
        on_press,
        canopa_ui::Action::Normal,
        false,
        appearance,
    )
    .padding([3, 8])
    .into()
}

fn short_device(device_id: &str) -> String {
    let trimmed = device_id.strip_prefix("dev:").unwrap_or(device_id);
    if trimmed.len() > 14 {
        trimmed[..12].to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn format_ms(ms: u64) -> String {
    let today = chrono::Local::now().date_naive();
    let Some(dt) = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms as i64) else {
        return String::new();
    };
    let local = dt.with_timezone(&chrono::Local).naive_local();
    super::listing_ui::relative_date_time(local, today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_prefix_matches_nested_cloud_space() {
        let state = State {
            enabled: false,
            spaces: vec![
                SpaceStatus {
                    space_id: "s1".into(),
                    name: "Root".into(),
                    mode: "fuse".into(),
                    target: PathBuf::from("/home/kevin/Canopa"),
                    enabled: true,
                    active: true,
                    is_vault: false,
                    conflict_count: 0,
                    last_error: None,
                },
                SpaceStatus {
                    space_id: "s2".into(),
                    name: "Vault".into(),
                    mode: "fuse".into(),
                    target: PathBuf::from("/home/kevin/Canopa/Vault"),
                    enabled: true,
                    active: true,
                    is_vault: true,
                    conflict_count: 2,
                    last_error: None,
                },
            ],
            ..State::default()
        };
        assert_eq!(
            state
                .space_for_path(Path::new("/home/kevin/Canopa/Vault/tax.pdf"))
                .map(|s| s.space_id.as_str()),
            Some("s2")
        );
        assert_eq!(
            state
                .space_for_path(Path::new("/home/kevin/Canopa/notes.md"))
                .map(|s| s.space_id.as_str()),
            Some("s1")
        );
        assert!(state.space_for_path(Path::new("/tmp/other.txt")).is_none());
    }
}
