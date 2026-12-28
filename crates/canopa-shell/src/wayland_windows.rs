//! Workspaces and windows from Wayland protocols, on every compositor (ADR 0164, ADR 0165).
//!
//! `ext-workspace-v1` lists workspaces and switches them;
//! `wlr-foreign-toplevel-management-v1` lists windows, focuses and closes them;
//! `xdg-output` gives each output's logical size. On the Canopa compositor,
//! `canopa-niri-v1` adds Niri's ids, which workspace holds a window, the
//! scrolling layout and the overview to those handles. The protocols run on a
//! thread of their own with a separate Wayland connection, and every completed
//! change becomes one [`Snapshot`] shaped like Niri's IPC state. Without the
//! extension, what the standard protocols cannot say stays empty.
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use canopa_niri_protocol::client::{
    canopa_niri_toplevel_v1 as niri_toplevel, canopa_niri_v1 as niri,
    canopa_niri_workspace_v1 as niri_workspace,
};
use canopa_niri_protocol::join_id;
use iced::futures::{Stream, stream};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};
use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1 as group, ext_workspace_handle_v1 as workspace,
    ext_workspace_manager_v1 as workspaces,
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1 as xdg_outputs, zxdg_output_v1 as xdg_output,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as toplevel, zwlr_foreign_toplevel_manager_v1 as toplevels,
};

use crate::niri::NiriEvent;

/// The compositor's workspaces and windows at one moment.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// The compositor offers `canopa-niri-v1`: ids are Niri's, and workspace
    /// membership, layout and the overview are known.
    pub niri: bool,
    pub workspaces: Vec<niri_ipc::Workspace>,
    pub windows: Vec<niri_ipc::Window>,
    /// Logical (width, height) of each output by name.
    pub output_sizes: HashMap<String, (f64, f64)>,
    pub overview_open: bool,
}

#[cfg(test)]
impl Snapshot {
    /// The Canopa compositor with `workspaces` and `windows`.
    pub fn niri(workspaces: Vec<niri_ipc::Workspace>, windows: Vec<niri_ipc::Window>) -> Self {
        Self {
            niri: true,
            workspaces,
            windows,
            ..Self::default()
        }
    }
}

/// Compositor events from the protocols. Ends with [`NiriEvent::Unavailable`]
/// when the compositor offers neither workspace nor window protocol, or the
/// connection fails.
pub fn events() -> impl Stream<Item = NiriEvent> {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    let spawned = std::thread::Builder::new()
        .name("canopa-wayland-windows".into())
        .spawn({
            let sender = sender.clone();
            move || {
                let owner = next_id();
                if let Err(error) = serve(owner, &sender) {
                    tracing::info!(target: "canopa_shell::niri", %error, "window protocols unavailable");
                }
                // A restarted subscription's thread may already own the controls.
                let mut controls = controls();
                if controls.as_ref().is_some_and(|controls| controls.owner == owner) {
                    *controls = None;
                }
                drop(controls);
                let _ = sender.send(NiriEvent::Unavailable);
            }
        });
    if spawned.is_err() {
        let _ = sender.send(NiriEvent::Unavailable);
    }
    stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|event| (event, receiver))
    })
}

/// Perform `action` through the protocols, by the ids of the last
/// [`Snapshot`]. Only focusing and closing a window and switching workspace
/// have a protocol; anything else is [`io::ErrorKind::Unsupported`].
pub fn perform(action: &niri_ipc::Action) -> io::Result<()> {
    use niri_ipc::{Action, WorkspaceReferenceArg};
    let guard = controls();
    let controls = guard
        .as_ref()
        .ok_or_else(|| unsupported("the compositor offers no window or workspace control"))?;
    match action {
        Action::FocusWindow { id } => {
            let seat = controls
                .seat
                .as_ref()
                .ok_or_else(|| unsupported("the compositor offers no seat"))?;
            controls.window(*id)?.activate(seat);
        }
        Action::CloseWindow { id: Some(id) } => controls.window(*id)?.close(),
        Action::FocusWorkspace {
            reference: WorkspaceReferenceArg::Id(id),
        } => {
            let manager = controls
                .workspaces
                .as_ref()
                .ok_or_else(|| unsupported("the compositor does not list workspaces"))?;
            controls
                .workspace_handles
                .get(id)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "workspace is gone"))?
                .activate();
            manager.commit();
        }
        _ => return Err(unsupported("no Wayland protocol performs this action")),
    }
    controls.connection.flush().map_err(io::Error::other)
}

fn unsupported(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message)
}

/// What actions need from the protocol thread: proxies are thread-safe, so
/// requests are sent from the caller and flushed on the shared connection.
struct Controls {
    /// The protocol thread that published these.
    owner: u64,
    connection: Connection,
    seat: Option<wl_seat::WlSeat>,
    workspaces: Option<workspaces::ExtWorkspaceManagerV1>,
    /// Handles by their id in the last snapshot.
    workspace_handles: HashMap<u64, workspace::ExtWorkspaceHandleV1>,
    window_handles: HashMap<u64, toplevel::ZwlrForeignToplevelHandleV1>,
}

impl Controls {
    fn window(&self, id: u64) -> io::Result<&toplevel::ZwlrForeignToplevelHandleV1> {
        self.window_handles
            .get(&id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "window is gone"))
    }
}

fn controls() -> std::sync::MutexGuard<'static, Option<Controls>> {
    static CONTROLS: Mutex<Option<Controls>> = Mutex::new(None);
    CONTROLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keys for workspaces, groups, windows and protocol threads, unique for the process.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn serve(owner: u64, sender: &tokio::sync::mpsc::UnboundedSender<NiriEvent>) -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let handle = queue.handle();
    // Bound first: the handles it extends arrive on the first roundtrip.
    let canopa = globals
        .bind::<niri::CanopaNiriV1, _, _>(&handle, 1..=1, ())
        .ok();
    let workspace_manager = globals
        .bind::<workspaces::ExtWorkspaceManagerV1, _, _>(&handle, 1..=1, ())
        .ok();
    let toplevel_manager = globals
        .bind::<toplevels::ZwlrForeignToplevelManagerV1, _, _>(&handle, 1..=3, ())
        .ok();
    anyhow::ensure!(
        workspace_manager.is_some() || toplevel_manager.is_some(),
        "the compositor offers neither ext-workspace-v1 nor wlr-foreign-toplevel-management-v1"
    );
    let mut state = State {
        seat: globals.bind(&handle, 1..=1, ()).ok(),
        xdg_outputs: globals.bind(&handle, 1..=3, ()).ok(),
        model: Model {
            niri: canopa.is_some(),
            ..Model::default()
        },
        canopa,
        workspace_manager,
        ..State::default()
    };
    let registry = globals.registry().clone();
    globals.contents().with_list(|list| {
        for global in list {
            if global.interface == wl_output::WlOutput::interface().name {
                state.bind_output(&registry, &handle, global.name, global.version);
            }
        }
    });
    queue.roundtrip(&mut state)?;
    state.changed = true;
    loop {
        anyhow::ensure!(!state.finished, "the compositor withdrew the protocols");
        if std::mem::take(&mut state.changed) {
            let model = &state.model;
            *controls() = Some(Controls {
                owner,
                connection: connection.clone(),
                seat: state.seat.clone(),
                workspaces: state.workspace_manager.clone(),
                workspace_handles: (state.workspace_handles.iter())
                    .filter_map(|(key, handle)| Some((model.workspace_id(*key)?, handle.clone())))
                    .collect(),
                window_handles: (state.window_handles.iter())
                    .filter_map(|(key, handle)| Some((model.window_id(*key)?, handle.clone())))
                    .collect(),
            });
            if sender.send(NiriEvent::Snapshot(model.snapshot())).is_err() {
                // The subscription ended.
                return Ok(());
            }
        }
        // After the snapshot, which names what they refer to.
        for signal in state.signals.drain(..) {
            if sender.send(signal).is_err() {
                return Ok(());
            }
        }
        queue.blocking_dispatch(&mut state)?;
    }
}

#[derive(Default)]
struct State {
    model: Model,
    seat: Option<wl_seat::WlSeat>,
    canopa: Option<niri::CanopaNiriV1>,
    xdg_outputs: Option<xdg_outputs::ZxdgOutputManagerV1>,
    workspace_manager: Option<workspaces::ExtWorkspaceManagerV1>,
    workspace_handles: HashMap<u64, workspace::ExtWorkspaceHandleV1>,
    window_handles: HashMap<u64, toplevel::ZwlrForeignToplevelHandleV1>,
    /// `canopa-niri-v1` objects, destroyed with the handle they extend.
    workspace_extensions: HashMap<u64, niri_workspace::CanopaNiriWorkspaceV1>,
    window_extensions: HashMap<u64, niri_toplevel::CanopaNiriToplevelV1>,
    /// Bound outputs by registry name, to forget them when they go.
    outputs: HashMap<u32, (wl_output::WlOutput, Option<xdg_output::ZxdgOutputV1>)>,
    /// Momentary events to send after the next snapshot.
    signals: Vec<NiriEvent>,
    /// A transaction completed since the last snapshot.
    changed: bool,
    finished: bool,
}

impl State {
    fn bind_output(
        &mut self,
        registry: &wl_registry::WlRegistry,
        handle: &QueueHandle<Self>,
        name: u32,
        version: u32,
    ) {
        // Version 4 names the output (`DP-1`), which is how the Shell matches bars.
        let output: wl_output::WlOutput = registry.bind(name, version.min(4), handle, ());
        let key = output.id().protocol_id();
        let xdg_output =
            (self.xdg_outputs.as_ref()).map(|manager| manager.get_xdg_output(&output, handle, key));
        self.outputs.insert(name, (output, xdg_output));
    }
}

/// The protocol facts, keyed by the Shell's own keys and `wl_output` protocol ids.
#[derive(Debug, Default)]
struct Model {
    /// The compositor offers `canopa-niri-v1`.
    niri: bool,
    overview_open: bool,
    outputs: HashMap<u32, OutputFacts>,
    groups: HashMap<u64, Vec<u32>>,
    workspaces: BTreeMap<u64, WorkspaceFacts>,
    windows: BTreeMap<u64, WindowFacts>,
}

#[derive(Debug, Default)]
struct OutputFacts {
    name: Option<String>,
    logical_size: Option<(i32, i32)>,
}

#[derive(Debug, Default)]
struct WorkspaceFacts {
    name: String,
    coordinates: Vec<u32>,
    active: bool,
    urgent: bool,
    hidden: bool,
    group: Option<u64>,
    /// From `canopa-niri-v1`, as of its last `done`.
    niri: Option<NiriWorkspace>,
    pending: NiriWorkspace,
}

#[derive(Debug, Default)]
struct WindowFacts {
    title: Option<String>,
    app_id: Option<String>,
    activated: bool,
    outputs: Vec<u32>,
    parent: Option<u64>,
    /// From `canopa-niri-v1`, as of its last `done`.
    niri: Option<NiriWindow>,
    pending: NiriWindow,
}

/// What `canopa-niri-v1` says about a workspace. Id 0 means none.
#[derive(Debug, Default, Clone)]
struct NiriWorkspace {
    id: u64,
    focused: bool,
    active_window: u64,
}

/// What `canopa-niri-v1` says about a window. Id 0 means none.
#[derive(Debug, Default, Clone)]
struct NiriWindow {
    id: u64,
    workspace: u64,
    floating: bool,
    urgent: bool,
    scratchpad: bool,
    /// Its column shows its windows as tabs, and this one is behind another.
    tabbed: bool,
    hidden_tab: bool,
    pinned: Option<niri_ipc::PinSide>,
    /// Column and tile, 1-based; 0 outside the scrolling layout.
    place: (usize, usize),
    tile_size: (f64, f64),
    window_size: (i32, i32),
    tile_position: Option<(f64, f64)>,
}

/// Niri's ids are never 0; the extension sends 0 for none.
fn some_id(id: u64) -> Option<u64> {
    (id != 0).then_some(id)
}

impl Model {
    /// The snapshot id of the window with `key`: Niri's when the extension is
    /// there, so IPC actions name it, or `None` until the extension reports it.
    fn window_id(&self, key: u64) -> Option<u64> {
        if self.niri {
            self.windows.get(&key)?.niri.as_ref().map(|niri| niri.id)
        } else {
            Some(key)
        }
    }

    /// The snapshot id of the workspace with `key`, like [`Self::window_id`].
    fn workspace_id(&self, key: u64) -> Option<u64> {
        if self.niri {
            self.workspaces.get(&key)?.niri.as_ref().map(|niri| niri.id)
        } else {
            Some(key)
        }
    }

    /// Visible workspaces ordered by output then coordinates, numbered from 1
    /// on each output like Niri's, and all windows. Without the extension, the
    /// focused workspace is the active one on the focused window's output.
    fn snapshot(&self) -> Snapshot {
        let output_name = |id: &u32| self.outputs.get(id).and_then(|output| output.name.clone());
        let mut visible: Vec<_> = self
            .workspaces
            .iter()
            .filter(|(_, facts)| !facts.hidden)
            .filter_map(|(&key, facts)| {
                let output = facts
                    .group
                    .and_then(|group| self.groups.get(&group))
                    .and_then(|outputs| outputs.iter().find_map(output_name));
                Some((output, self.workspace_id(key)?, facts))
            })
            .collect();
        visible.sort_by(|(a_output, a_id, a), (b_output, b_id, b)| {
            (a_output, &a.coordinates, a_id).cmp(&(b_output, &b.coordinates, b_id))
        });
        let focused = if self.niri {
            (visible.iter())
                .find(|(_, _, facts)| facts.niri.as_ref().is_some_and(|niri| niri.focused))
                .map(|(_, id, _)| *id)
        } else {
            let focused_output = (self.windows.values())
                .find(|window| window.activated)
                .and_then(|window| window.outputs.iter().find_map(output_name));
            (visible.iter())
                .filter(|(_, _, facts)| facts.active)
                .find(|(output, _, _)| focused_output.is_some() && *output == focused_output)
                .or_else(|| visible.iter().find(|(_, _, facts)| facts.active))
                .map(|(_, id, _)| *id)
        };

        let mut workspaces = Vec::with_capacity(visible.len());
        let mut idx = 0u8;
        for (position, (output, id, facts)) in visible.iter().enumerate() {
            let same_output = position > 0 && visible[position - 1].0 == *output;
            idx = if same_output {
                idx.saturating_add(1)
            } else {
                1
            };
            // Numbered workspaces show as numbers, like Niri's unnamed ones.
            let name = (!facts.name.is_empty() && facts.name != idx.to_string())
                .then(|| facts.name.clone());
            workspaces.push(niri_ipc::Workspace {
                id: *id,
                idx,
                name,
                output: output.clone(),
                is_urgent: facts.urgent,
                is_active: facts.active,
                is_focused: Some(*id) == focused,
                active_window_id: (facts.niri.as_ref())
                    .and_then(|niri| some_id(niri.active_window)),
            });
        }

        let windows = (self.windows.iter())
            .filter_map(|(&key, facts)| {
                let niri = facts.niri.clone().unwrap_or_default();
                let place = (niri.place != (0, 0)).then_some(niri.place);
                Some(niri_ipc::Window {
                    id: self.window_id(key)?,
                    title: facts.title.clone(),
                    app_id: facts.app_id.clone(),
                    pid: None,
                    parent_id: facts.parent.and_then(|parent| self.window_id(parent)),
                    workspace_id: some_id(niri.workspace),
                    is_focused: facts.activated,
                    is_floating: niri.floating,
                    is_urgent: niri.urgent,
                    layout: niri_ipc::WindowLayout {
                        pos_in_scrolling_layout: place,
                        tile_size: niri.tile_size,
                        window_size: niri.window_size,
                        tile_pos_in_workspace_view: niri.tile_position,
                        window_offset_in_tile: (0.0, 0.0),
                        pinned: niri.pinned,
                        in_scratchpad: niri.scratchpad,
                        column_display: place.map(|_| {
                            if niri.tabbed {
                                niri_ipc::ColumnDisplay::Tabbed
                            } else {
                                niri_ipc::ColumnDisplay::Normal
                            }
                        }),
                        is_hidden_tab: niri.hidden_tab,
                    },
                    focus_timestamp: None,
                })
            })
            .collect();
        let output_sizes = (self.outputs.values())
            .filter_map(|output| {
                let (width, height) = output.logical_size?;
                Some((output.name.clone()?, (f64::from(width), f64::from(height))))
            })
            .collect();
        Snapshot {
            niri: self.niri,
            workspaces,
            windows,
            output_sizes,
            overview_open: self.overview_open,
        }
    }
}

/// A protocol array of native-endian `u32`s.
fn u32s(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == wl_output::WlOutput::interface().name => {
                state.bind_output(registry, handle, name, version);
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some((output, xdg_output)) = state.outputs.remove(&name) {
                    state.model.outputs.remove(&output.id().protocol_id());
                    if let Some(xdg_output) = xdg_output {
                        xdg_output.destroy();
                    }
                    if output.version() >= 3 {
                        output.release();
                    }
                    state.changed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            let facts = state.model.outputs.entry(output.id().protocol_id());
            facts.or_default().name = Some(name);
            state.changed = true;
        }
    }
}

impl Dispatch<xdg_outputs::ZxdgOutputManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &xdg_outputs::ZxdgOutputManagerV1,
        _: xdg_outputs::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_output::ZxdgOutputV1, u32> for State {
    fn event(
        state: &mut Self,
        _: &xdg_output::ZxdgOutputV1,
        event: xdg_output::Event,
        output: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_output::Event::LogicalSize { width, height } = event {
            state.model.outputs.entry(*output).or_default().logical_size = Some((width, height));
            state.changed = true;
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<niri::CanopaNiriV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &niri::CanopaNiriV1,
        event: niri::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            niri::Event::Overview { open } => {
                state.model.overview_open = open != 0;
                state.changed = true;
            }
            niri::Event::WorkspaceLabelClicked { id_hi, id_lo } => {
                let id = join_id(id_hi, id_lo);
                state.signals.push(NiriEvent::WorkspaceLabelClicked(id));
            }
            _ => {}
        }
    }
}

impl Dispatch<workspaces::ExtWorkspaceManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &workspaces::ExtWorkspaceManagerV1,
        event: workspaces::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            workspaces::Event::WorkspaceGroup { workspace_group } => {
                state
                    .model
                    .groups
                    .insert(*workspace_group.data::<u64>().unwrap(), Vec::new());
            }
            workspaces::Event::Workspace { workspace } => {
                let key = *workspace.data::<u64>().unwrap();
                state
                    .model
                    .workspaces
                    .insert(key, WorkspaceFacts::default());
                if let Some(canopa) = &state.canopa {
                    let extension = canopa.get_workspace(&workspace, handle, key);
                    state.workspace_extensions.insert(key, extension);
                }
                state.workspace_handles.insert(key, workspace);
            }
            workspaces::Event::Done => state.changed = true,
            workspaces::Event::Finished => {
                state.workspace_manager = None;
                state.model.workspaces.clear();
                state.model.groups.clear();
                state.workspace_handles.clear();
                for (_, extension) in state.workspace_extensions.drain() {
                    extension.destroy();
                }
                state.changed = true;
            }
            _ => {}
        }
    }

    event_created_child!(State, workspaces::ExtWorkspaceManagerV1, [
        workspaces::EVT_WORKSPACE_GROUP_OPCODE => (group::ExtWorkspaceGroupHandleV1, next_id()),
        workspaces::EVT_WORKSPACE_OPCODE => (workspace::ExtWorkspaceHandleV1, next_id()),
    ]);
}

impl Dispatch<group::ExtWorkspaceGroupHandleV1, u64> for State {
    fn event(
        state: &mut Self,
        handle: &group::ExtWorkspaceGroupHandleV1,
        event: group::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let model = &mut state.model;
        match event {
            group::Event::OutputEnter { output } => {
                model
                    .groups
                    .entry(*id)
                    .or_default()
                    .push(output.id().protocol_id());
            }
            group::Event::OutputLeave { output } => {
                let output = output.id().protocol_id();
                if let Some(outputs) = model.groups.get_mut(id) {
                    outputs.retain(|other| *other != output);
                }
            }
            group::Event::WorkspaceEnter { workspace } => {
                if let Some(facts) = workspace
                    .data::<u64>()
                    .and_then(|workspace| model.workspaces.get_mut(workspace))
                {
                    facts.group = Some(*id);
                }
            }
            group::Event::WorkspaceLeave { workspace } => {
                if let Some(facts) = workspace
                    .data::<u64>()
                    .and_then(|workspace| model.workspaces.get_mut(workspace))
                    .filter(|facts| facts.group == Some(*id))
                {
                    facts.group = None;
                }
            }
            group::Event::Removed => {
                model.groups.remove(id);
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<workspace::ExtWorkspaceHandleV1, u64> for State {
    fn event(
        state: &mut Self,
        handle: &workspace::ExtWorkspaceHandleV1,
        event: workspace::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let workspace::Event::Removed = event {
            state.model.workspaces.remove(id);
            state.workspace_handles.remove(id);
            if let Some(extension) = state.workspace_extensions.remove(id) {
                extension.destroy();
            }
            handle.destroy();
            state.changed = true;
            return;
        }
        let Some(facts) = state.model.workspaces.get_mut(id) else {
            return;
        };
        match event {
            workspace::Event::Name { name } => facts.name = name,
            workspace::Event::Coordinates { coordinates } => {
                facts.coordinates = u32s(&coordinates).collect();
            }
            workspace::Event::State { state } => {
                let state = match state {
                    WEnum::Value(state) => state,
                    WEnum::Unknown(bits) => workspace::State::from_bits_truncate(bits),
                };
                facts.active = state.contains(workspace::State::Active);
                facts.urgent = state.contains(workspace::State::Urgent);
                facts.hidden = state.contains(workspace::State::Hidden);
            }
            _ => {}
        }
    }
}

impl Dispatch<niri_workspace::CanopaNiriWorkspaceV1, u64> for State {
    fn event(
        state: &mut Self,
        _: &niri_workspace::CanopaNiriWorkspaceV1,
        event: niri_workspace::Event,
        key: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(facts) = state.model.workspaces.get_mut(key) else {
            return;
        };
        let pending = &mut facts.pending;
        match event {
            niri_workspace::Event::Id { id_hi, id_lo } => pending.id = join_id(id_hi, id_lo),
            niri_workspace::Event::Focused { focused } => pending.focused = focused != 0,
            niri_workspace::Event::ActiveWindow { id_hi, id_lo } => {
                pending.active_window = join_id(id_hi, id_lo);
            }
            niri_workspace::Event::Done => {
                facts.niri = Some(facts.pending.clone());
                state.changed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<toplevels::ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &toplevels::ZwlrForeignToplevelManagerV1,
        event: toplevels::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            toplevels::Event::Toplevel { toplevel } => {
                let key = *toplevel.data::<u64>().unwrap();
                state.model.windows.insert(key, WindowFacts::default());
                if let Some(canopa) = &state.canopa {
                    let extension = canopa.get_toplevel(&toplevel, handle, key);
                    state.window_extensions.insert(key, extension);
                }
                state.window_handles.insert(key, toplevel);
            }
            toplevels::Event::Finished => {
                state.model.windows.clear();
                state.window_handles.clear();
                for (_, extension) in state.window_extensions.drain() {
                    extension.destroy();
                }
                state.changed = true;
            }
            _ => {}
        }
    }

    event_created_child!(State, toplevels::ZwlrForeignToplevelManagerV1, [
        toplevels::EVT_TOPLEVEL_OPCODE => (toplevel::ZwlrForeignToplevelHandleV1, next_id()),
    ]);
}

impl Dispatch<toplevel::ZwlrForeignToplevelHandleV1, u64> for State {
    fn event(
        state: &mut Self,
        handle: &toplevel::ZwlrForeignToplevelHandleV1,
        event: toplevel::Event,
        key: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let toplevel::Event::Closed = event {
            state.model.windows.remove(key);
            state.window_handles.remove(key);
            if let Some(extension) = state.window_extensions.remove(key) {
                extension.destroy();
            }
            handle.destroy();
            state.changed = true;
            return;
        }
        let Some(facts) = state.model.windows.get_mut(key) else {
            return;
        };
        match event {
            toplevel::Event::Title { title } => facts.title = Some(title),
            toplevel::Event::AppId { app_id } => facts.app_id = Some(app_id),
            toplevel::Event::OutputEnter { output } => {
                facts.outputs.push(output.id().protocol_id());
            }
            toplevel::Event::OutputLeave { output } => {
                let output = output.id().protocol_id();
                facts.outputs.retain(|other| *other != output);
            }
            toplevel::Event::State { state } => {
                let activated = u32::from(toplevel::State::Activated);
                facts.activated = u32s(&state).any(|value| value == activated);
            }
            toplevel::Event::Parent { parent } => {
                facts.parent = parent.and_then(|parent| parent.data::<u64>().copied());
            }
            toplevel::Event::Done => state.changed = true,
            _ => {}
        }
    }
}

impl Dispatch<niri_toplevel::CanopaNiriToplevelV1, u64> for State {
    fn event(
        state: &mut Self,
        _: &niri_toplevel::CanopaNiriToplevelV1,
        event: niri_toplevel::Event,
        key: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(facts) = state.model.windows.get_mut(key) else {
            return;
        };
        let pending = &mut facts.pending;
        match event {
            niri_toplevel::Event::Id { id_hi, id_lo } => pending.id = join_id(id_hi, id_lo),
            niri_toplevel::Event::Workspace { id_hi, id_lo } => {
                pending.workspace = join_id(id_hi, id_lo);
            }
            niri_toplevel::Event::State { state } => {
                let state = match state {
                    WEnum::Value(state) => state,
                    WEnum::Unknown(bits) => niri_toplevel::State::from_bits_truncate(bits),
                };
                pending.floating = state.contains(niri_toplevel::State::Floating);
                pending.urgent = state.contains(niri_toplevel::State::Urgent);
                pending.scratchpad = state.contains(niri_toplevel::State::Scratchpad);
                pending.tabbed = state.contains(niri_toplevel::State::Tabbed);
                pending.hidden_tab = state.contains(niri_toplevel::State::HiddenTab);
            }
            niri_toplevel::Event::Pinned { side } => {
                pending.pinned = match side {
                    WEnum::Value(niri_toplevel::PinSide::Left) => Some(niri_ipc::PinSide::Left),
                    WEnum::Value(niri_toplevel::PinSide::Right) => Some(niri_ipc::PinSide::Right),
                    _ => None,
                };
            }
            niri_toplevel::Event::Layout {
                column,
                tile,
                tile_width,
                tile_height,
                window_width,
                window_height,
            } => {
                pending.place = (column as usize, tile as usize);
                pending.tile_size = (tile_width, tile_height);
                pending.window_size = (window_width, window_height);
            }
            niri_toplevel::Event::TilePosition { x, y } => pending.tile_position = Some((x, y)),
            niri_toplevel::Event::TilePositionUnset => pending.tile_position = None,
            niri_toplevel::Event::Done => {
                facts.niri = Some(facts.pending.clone());
                state.changed = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(name: &str, coordinates: &[u32], active: bool, group: u64) -> WorkspaceFacts {
        WorkspaceFacts {
            name: name.into(),
            coordinates: coordinates.to_vec(),
            active,
            group: Some(group),
            ..WorkspaceFacts::default()
        }
    }

    fn output(name: &str) -> OutputFacts {
        OutputFacts {
            name: Some(name.into()),
            logical_size: Some((1920, 1080)),
        }
    }

    /// Two outputs with two workspaces each, listed out of order.
    fn two_outputs() -> Model {
        Model {
            outputs: HashMap::from([(10, output("eDP-1")), (11, output("DP-1"))]),
            groups: HashMap::from([(1, vec![10]), (2, vec![11])]),
            workspaces: BTreeMap::from([
                (20, workspace("2", &[1], false, 1)),
                (21, workspace("1", &[0], true, 1)),
                (22, workspace("web", &[0], true, 2)),
                (23, workspace("4", &[1], false, 2)),
            ]),
            ..Model::default()
        }
    }

    /// Id, number, name, output, active, focused.
    type Row<'a> = (u64, u8, Option<&'a str>, Option<&'a str>, bool, bool);

    fn summary(snapshot: &Snapshot) -> Vec<Row<'_>> {
        snapshot
            .workspaces
            .iter()
            .map(|ws| {
                let name = ws.name.as_deref();
                (
                    ws.id,
                    ws.idx,
                    name,
                    ws.output.as_deref(),
                    ws.is_active,
                    ws.is_focused,
                )
            })
            .collect()
    }

    #[test]
    fn workspaces_are_numbered_per_output_in_coordinate_order() {
        let snapshot = two_outputs().snapshot();
        assert_eq!(
            summary(&snapshot),
            [
                (22, 1, Some("web"), Some("DP-1"), true, true),
                (23, 2, Some("4"), Some("DP-1"), false, false),
                (21, 1, None, Some("eDP-1"), true, false),
                (20, 2, None, Some("eDP-1"), false, false),
            ]
        );
    }

    #[test]
    fn the_focused_window_picks_the_focused_output_and_hidden_workspaces_are_left_out() {
        let mut model = two_outputs();
        model.workspaces.get_mut(&23).unwrap().hidden = true;
        model.windows.insert(
            30,
            WindowFacts {
                title: Some("Editor".into()),
                app_id: Some("org.example.Editor".into()),
                activated: true,
                outputs: vec![10],
                ..WindowFacts::default()
            },
        );
        let snapshot = model.snapshot();
        let focused: Vec<_> = snapshot
            .workspaces
            .iter()
            .filter(|ws| ws.is_focused)
            .map(|ws| ws.id)
            .collect();
        assert_eq!(focused, [21]);
        assert!(snapshot.workspaces.iter().all(|ws| ws.id != 23));
        let window = &snapshot.windows[0];
        assert_eq!(
            (
                window.id,
                window.title.as_deref(),
                window.is_focused,
                window.workspace_id
            ),
            (30, Some("Editor"), true, None)
        );
    }

    #[test]
    fn with_the_extension_ids_are_niris_and_windows_wait_for_theirs() {
        let mut model = two_outputs();
        model.niri = true;
        for (key, facts) in &mut model.workspaces {
            facts.niri = Some(NiriWorkspace {
                id: key + 100,
                focused: *key == 21,
                active_window: if *key == 21 { 7 } else { 0 },
            });
        }
        let niri_window = |id, place| NiriWindow {
            id,
            workspace: 121,
            place,
            tile_position: Some((0.0, 0.0)),
            ..NiriWindow::default()
        };
        model.windows = BTreeMap::from([
            (
                30,
                WindowFacts {
                    niri: Some(niri_window(7, (1, 1))),
                    ..WindowFacts::default()
                },
            ),
            (
                31,
                WindowFacts {
                    parent: Some(30),
                    niri: Some(niri_window(8, (2, 1))),
                    ..WindowFacts::default()
                },
            ),
            // Its extension has not reported yet.
            (32, WindowFacts::default()),
        ]);

        let snapshot = model.snapshot();
        let windows: Vec<_> = (snapshot.windows.iter())
            .map(|w| {
                (
                    w.id,
                    w.parent_id,
                    w.workspace_id,
                    w.layout.pos_in_scrolling_layout,
                )
            })
            .collect();
        assert_eq!(
            windows,
            [
                (7, None, Some(121), Some((1, 1))),
                (8, Some(7), Some(121), Some((2, 1)))
            ]
        );
        // Niri says which workspace is focused, without a focused window.
        let focused: Vec<_> = (snapshot.workspaces.iter())
            .filter(|ws| ws.is_focused)
            .map(|ws| (ws.id, ws.active_window_id))
            .collect();
        assert_eq!(focused, [(121, Some(7))]);
        assert_eq!(model.window_id(32), None);
        assert_eq!(snapshot.output_sizes["DP-1"], (1920.0, 1080.0));
    }

    /// The next snapshot that satisfies `done`, within five seconds.
    async fn until(
        events: &mut (impl Stream<Item = NiriEvent> + Unpin),
        done: impl Fn(&Snapshot) -> bool,
    ) -> Snapshot {
        use iced::futures::StreamExt;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                match events.next().await {
                    Some(NiriEvent::Snapshot(snapshot)) if done(&snapshot) => return snapshot,
                    Some(NiriEvent::Snapshot(_)) => {}
                    other => panic!("protocols unavailable: {other:?}"),
                }
            }
        })
        .await
        .expect("the compositor did not report the change")
    }

    /// Native check, inside a compositor with both protocols, two workspaces
    /// and two windows: `cargo test -p canopa-shell --bin canopa-shell
    /// wayland_windows -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a Wayland compositor with ext-workspace-v1 and wlr-foreign-toplevel-management-v1"]
    async fn switches_workspaces_and_focuses_and_closes_windows() {
        use niri_ipc::{Action, WorkspaceReferenceArg};
        let mut events = Box::pin(events());
        let first = until(&mut events, |snapshot| snapshot.windows.len() >= 2).await;

        let target = first.workspaces.iter().find(|ws| !ws.is_active).unwrap().id;
        perform(&Action::FocusWorkspace {
            reference: WorkspaceReferenceArg::Id(target),
        })
        .unwrap();
        until(&mut events, |snapshot| {
            snapshot
                .workspaces
                .iter()
                .any(|ws| ws.id == target && ws.is_active && ws.is_focused)
        })
        .await;

        let window = first
            .windows
            .iter()
            .find(|window| !window.is_focused)
            .unwrap()
            .id;
        perform(&Action::FocusWindow { id: window }).unwrap();
        until(&mut events, |snapshot| {
            snapshot
                .windows
                .iter()
                .any(|w| w.id == window && w.is_focused)
        })
        .await;

        perform(&Action::CloseWindow { id: Some(window) }).unwrap();
        until(&mut events, |snapshot| {
            snapshot.windows.iter().all(|w| w.id != window)
        })
        .await;
        assert_eq!(
            perform(&Action::ToggleOverview {}).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn protocol_arrays_decode_as_native_u32s() {
        let bytes: Vec<u8> = [2u32, 7]
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect();
        assert_eq!(u32s(&bytes).collect::<Vec<_>>(), [2, 7]);
    }
}
