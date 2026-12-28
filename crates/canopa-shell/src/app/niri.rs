use iced::Task;

use super::{App, Message};
use crate::modules::{ModuleKind, ModuleState};
use crate::niri::NiriEvent;

pub(super) struct AppNiriState {
    state: crate::niri::NiriState,
    /// The last place announced to screen readers.
    announced_place: Option<crate::niri::LayoutPlace>,
    /// Text typed into the overview that the launcher is searching.
    overview_query: String,
    /// The launcher opened for that text has appeared; it may still be
    /// loading its sources before it does.
    overview_launcher_shown: bool,
    #[cfg(not(test))]
    announcer: Option<super::announcer::Announcer>,
    #[cfg(test)]
    announcements: Vec<String>,
}

impl AppNiriState {
    pub(super) fn new() -> Self {
        Self {
            state: crate::niri::NiriState::default(),
            announced_place: None,
            overview_query: String::new(),
            overview_launcher_shown: false,
            #[cfg(not(test))]
            announcer: None,
            #[cfg(test)]
            announcements: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn overview_query(&self) -> &str {
        &self.overview_query
    }

    /// Tell screen readers where focus went when it moves to another column,
    /// window or workspace. Window titles are left to the application's own
    /// focus announcement.
    fn announce_place(&mut self) {
        let Some(place) = self.state.focused_place() else {
            return;
        };
        let announcement = place_announcement(self.announced_place, place);
        self.announced_place = Some(place);
        let Some(text) = announcement else {
            return;
        };
        #[cfg(not(test))]
        self.announcer
            .get_or_insert_with(|| {
                super::announcer::Announcer::new(fl!("shell-a11y-layout-announcer"))
            })
            .announce(&text);
        #[cfg(test)]
        self.announcements.push(text);
    }

    pub(super) fn state(&self) -> &crate::niri::NiriState {
        &self.state
    }

    pub(super) fn state_mut(&mut self) -> &mut crate::niri::NiriState {
        &mut self.state
    }
}

/// What changed between two places, worded for a screen reader, or `None`
/// when focus stayed put. A column that turns into tabs or back counts.
fn place_announcement(
    previous: Option<crate::niri::LayoutPlace>,
    place: crate::niri::LayoutPlace,
) -> Option<String> {
    if previous.is_some_and(|previous| {
        (
            previous.workspace_id,
            previous.column,
            previous.tile,
            previous.tabbed,
        ) == (place.workspace_id, place.column, place.tile, place.tabbed)
    }) {
        return None;
    }
    let mut parts = vec![fl!(
        "shell-a11y-layout-column",
        column = place.column,
        columns = place.columns
    )];
    if place.tabbed {
        parts.push(fl!(
            "shell-a11y-layout-tab",
            tab = place.tile,
            tabs = place.tiles
        ));
    } else if place.tiles > 1 {
        parts.push(fl!(
            "shell-a11y-layout-tile",
            tile = place.tile,
            tiles = place.tiles
        ));
    }
    if previous.is_none_or(|previous| previous.workspace_id != place.workspace_id) {
        parts.push(fl!(
            "shell-a11y-layout-workspace",
            workspace = place.workspace
        ));
    }
    Some(parts.join(", "))
}

pub(super) fn run_compositor_action(action: niri_ipc::Action) {
    #[cfg(not(test))]
    tokio::spawn(async move {
        if let Err(error) = crate::command::compositor_action(action).await {
            tracing::warn!(target: "canopa_shell::niri", %error, "compositor action failed");
        }
    });
    #[cfg(test)]
    let _ = action;
}

pub(super) fn workspace_render_state_equal(
    a: &[niri_ipc::Workspace],
    b: &[niri_ipc::Workspace],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(left, right)| {
            left.id == right.id
                && left.idx == right.idx
                && left.name == right.name
                && left.output == right.output
                && left.is_active == right.is_active
                && left.is_focused == right.is_focused
                && left.is_urgent == right.is_urgent
                && left.active_window_id == right.active_window_id
        })
}

impl App {
    pub(super) fn handle_niri_event(&mut self, event: NiriEvent) -> Task<Message> {
        match event {
            NiriEvent::Unavailable => {
                *self.niri.state_mut() = crate::niri::NiriState::default();
                self.reconcile_workspace_dynamic_modules(&[]);
                self.refresh_taskbar();
                let affected_module_count = self.modules.count_by_kind(ModuleKind::Workspaces)
                    + self.modules.count_by_kind(ModuleKind::FocusedWindow);
                tracing::info!(
                    target: "canopa_shell::niri",
                    affected_module_count,
                    "compositor state unavailable"
                );
                let _ = self.modules.handle(
                    super::module_runtime::ModuleRuntimeIntent::ApplyStateToKind {
                        kind: ModuleKind::Workspaces,
                        state: ModuleState::Unavailable,
                    },
                );
                let _ = self.modules.handle(
                    super::module_runtime::ModuleRuntimeIntent::ApplyStateToKind {
                        kind: ModuleKind::FocusedWindow,
                        state: ModuleState::Unavailable,
                    },
                );
                Task::none()
            }
            NiriEvent::Snapshot(snapshot) => self.apply_compositor_snapshot(snapshot),
            // Clicking a workspace's name in the overview renames it.
            NiriEvent::WorkspaceLabelClicked(id) => {
                let workspace = (self.niri.state().workspaces.iter())
                    .find(|workspace| workspace.id == id)
                    .cloned();
                match workspace {
                    Some(workspace) => self.prompt_workspace_name(&workspace),
                    None => Task::none(),
                }
            }
        }
    }

    /// Take the compositor's whole state.
    fn apply_compositor_snapshot(
        &mut self,
        snapshot: crate::wayland_windows::Snapshot,
    ) -> Task<Message> {
        let source = if snapshot.niri {
            crate::niri::Source::Niri
        } else {
            crate::niri::Source::Wayland
        };
        let state = self.niri.state_mut();
        if state.source != source {
            tracing::info!(
                target: "canopa_shell::niri",
                canopa_compositor = snapshot.niri,
                "compositor state from Wayland protocols"
            );
        }
        state.connected = true;
        state.source = source;
        state.overview_open = snapshot.overview_open;
        state.output_sizes = snapshot.output_sizes;
        let insets = self.bar_view_insets(&self.niri.state().output_sizes);
        self.niri.state_mut().view_insets = insets;
        self.replace_workspaces(snapshot.workspaces);
        self.replace_windows(snapshot.windows);
        self.settle_launches();
        self.refresh_taskbar();
        self.niri.announce_place();
        self.sync_window_session()
    }

    /// Take a new workspace list, rebuilding the workspace modules when what
    /// they draw changed.
    fn replace_workspaces(&mut self, workspaces: Vec<niri_ipc::Workspace>) {
        let changed = !workspace_render_state_equal(&self.niri.state().workspaces, &workspaces);
        tracing::trace!(
            target: "canopa_shell::niri",
            workspace_count = workspaces.len(),
            changed,
            "workspaces changed"
        );
        if !changed {
            return;
        }
        self.rebuild_workspace_item_modules(&workspaces);
        self.niri.state_mut().workspaces = workspaces;
        self.push_focused_window_state();
    }

    /// Take the full window list.
    fn replace_windows(&mut self, windows: Vec<niri_ipc::Window>) {
        tracing::trace!(
            target: "canopa_shell::niri",
            window_count = windows.len(),
            focused_present = windows.iter().any(|w| w.is_focused),
            "windows changed"
        );
        let state = self.niri.state_mut();
        state.focused_window_id = windows.iter().find(|w| w.is_focused).map(|w| w.id);
        state.windows = windows.into_iter().map(|w| (w.id, w)).collect();
        state.windows_known = true;
        self.push_focused_window_state();
    }

    /// Typing in the overview searches the launcher. Niri's
    /// `focus-on-type-in-overview` layer rule gives the first unbound key to
    /// the bar; that key opens the launcher over the overview with its text,
    /// and keys the bar receives before the launcher takes the keyboard extend
    /// it. The overview stays open, so no key reaches a window in between; it
    /// closes with the launcher (`finish_overview_search`).
    pub(super) fn search_from_overview(&mut self, text: &str) -> Task<Message> {
        let Some(menu) = self
            .config
            .menus
            .iter()
            .find(|menu| {
                menu.source.as_ref().is_some_and(|source| {
                    matches!(source.kind, crate::config::MenuSourceKind::Launcher(_))
                })
            })
            .map(|menu| menu.name.clone())
        else {
            return Task::none();
        };
        // Keys typed before the launcher takes the keyboard still arrive at
        // the bar; they extend the query of the launcher already opening.
        let launcher_open = self.foreground.active_panel_tree().is_some_and(|tree| {
            tree.content == crate::surface::panel::PanelContent::Menu(menu.clone())
        });
        if launcher_open && !self.niri.overview_query.is_empty() {
            self.niri.overview_query.push_str(text);
            return Task::done(Message::Panel(super::messages::PanelEvent::SearchChanged(
                self.niri.overview_query.clone(),
            )));
        }
        let Some(origin_window) = self.global_panel_origin() else {
            return Task::none();
        };
        self.niri.overview_query = text.to_owned();
        self.niri.overview_launcher_shown = false;
        let open = self.handle_panel_event(super::messages::PanelEvent::Open {
            origin_window,
            origin: crate::surface::panel::PanelOrigin::Bar,
            content: crate::surface::panel::PanelContent::Menu(menu),
            anchor: None,
        });
        Task::batch([
            open,
            Task::done(Message::Panel(super::messages::PanelEvent::SearchChanged(
                self.niri.overview_query.clone(),
            ))),
        ])
    }

    /// Close the overview once the launcher opened from it has closed,
    /// whether a result was chosen or the search was dismissed.
    pub(super) fn finish_overview_search(&mut self) {
        if self.niri.overview_query.is_empty() {
            return;
        }
        let launcher_open = self.foreground.active_panel_tree().is_some_and(|tree| {
            matches!(&tree.content, crate::surface::panel::PanelContent::Menu(name)
            if self.config.menus.iter().any(|menu| &menu.name == name
                && menu.source.as_ref().is_some_and(|source| {
                    matches!(source.kind, crate::config::MenuSourceKind::Launcher(_))
                })))
        });
        if launcher_open {
            self.niri.overview_launcher_shown = true;
        } else if self.niri.overview_launcher_shown {
            self.niri.overview_query.clear();
            self.niri.overview_launcher_shown = false;
            run_compositor_action(niri_ipc::Action::CloseOverview {});
        }
    }

    /// The room the Shell's bars reserve at the left and right of each output.
    /// A bar shown on every output has no output name and counts on each.
    fn bar_view_insets(
        &self,
        sizes: &std::collections::HashMap<String, (f64, f64)>,
    ) -> std::collections::HashMap<String, (f64, f64)> {
        let mut insets: std::collections::HashMap<String, (f64, f64)> = sizes
            .keys()
            .map(|output| (output.clone(), (0.0, 0.0)))
            .collect();
        for (_, surface) in self.surfaces.surfaces() {
            let bar = Self::bar_for_surface_name(&self.config.bars, &surface.bar_name);
            let reserved =
                f64::from(crate::surface::bar_geometry::BarGeometry::reservation(bar).max(0));
            let left = match bar.edge {
                crate::config::Edge::Left => true,
                crate::config::Edge::Right => false,
                _ => continue,
            };
            for (output, (start, end)) in &mut insets {
                if surface.output_name.is_empty() || &surface.output_name == output {
                    let side = if left { start } else { end };
                    *side = side.max(reserved);
                }
            }
        }
        insets
    }

    /// Recompute the room the Shell's bars reserve on each output after the
    /// bars changed; the minimap's view and the window session follow it.
    pub(super) fn refresh_view_insets(&mut self) -> Task<Message> {
        let insets = self.bar_view_insets(&self.niri.state().output_sizes);
        if self.niri.state().view_insets == insets {
            return Task::none();
        }
        self.niri.state_mut().view_insets = insets;
        Task::batch([self.sync_window_session(), self.refresh_hover_cards()])
    }

    pub(super) fn handle_app_niri_event(&mut self, event: NiriEvent) -> Task<Message> {
        let task = self.handle_niri_event(event);
        Task::batch([task, self.refresh_hover_cards()])
    }

    /// Rebuild one `WorkspaceItemModule` per workspace for each `WorkspacesModule` placeholder.
    pub(super) fn rebuild_workspace_item_modules(&mut self, workspaces: &[niri_ipc::Workspace]) {
        if let Some(perf) = &self.perf {
            perf.record_workspace_rebuild();
        }

        self.reconcile_workspace_dynamic_modules(workspaces);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{App, Message};
    use crate::config::Config;
    use crate::modules::{ModuleId, ModuleKind, ModuleState};
    use crate::niri::NiriEvent;
    use crate::wayland_windows::Snapshot;

    fn make_config() -> Config {
        Config::default()
    }

    fn send(app: &mut App, event: NiriEvent) {
        let _ = app.update(Message::Niri(event));
    }

    fn send_snapshot(
        app: &mut App,
        workspaces: Vec<niri_ipc::Workspace>,
        windows: Vec<niri_ipc::Window>,
    ) {
        send(
            app,
            NiriEvent::Snapshot(Snapshot::niri(workspaces, windows)),
        );
    }

    #[test]
    fn a_snapshot_connects_and_says_which_compositor_it_is() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        send(&mut app, NiriEvent::Snapshot(Snapshot::default()));
        assert!(app.niri.state().connected);
        assert!(!app.niri.state().has_niri());

        send_snapshot(&mut app, vec![], vec![]);
        assert!(app.niri.state().has_niri());
    }

    #[test]
    fn niri_unavailable_event_does_not_crash() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        send(&mut app, NiriEvent::Unavailable);
        assert!(!app.niri.state().connected);
    }

    #[test]
    fn niri_unavailable_sets_workspaces_module_unavailable() {
        let mut app = make_workspaces_app();
        send(&mut app, NiriEvent::Unavailable);
        let id = ModuleId::new("workspaces");
        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn niri_unavailable_sets_focused_window_module_unavailable() {
        let mut app = make_focused_window_app();
        send(&mut app, NiriEvent::Unavailable);
        let id = ModuleId::new("focused-window");
        assert!(matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn niri_unavailable_does_not_affect_non_niri_modules() {
        use crate::config::{ClockConfig, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::Clock(ClockConfig::default()),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.center = vec!["clock".into()];
        let (mut app, _) = App::boot(config, vec![]);
        send(&mut app, NiriEvent::Unavailable);
        let id = ModuleId::new("clock");
        assert!(!matches!(
            app.modules.state(&id),
            Some(ModuleState::Unavailable)
        ));
    }

    #[test]
    fn a_snapshot_stores_workspaces_and_the_focused_window() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        send_snapshot(
            &mut app,
            vec![make_workspace(0, true)],
            vec![make_window(42, Some("Editor"), true)],
        );
        assert_eq!(app.niri.state().workspaces.len(), 1);
        assert_eq!(app.niri.state().focused_window_id, Some(42));

        send_snapshot(
            &mut app,
            vec![make_workspace(0, true)],
            vec![make_window(42, Some("Editor"), false)],
        );
        assert_eq!(app.niri.state().focused_window_id, None);
    }

    fn make_workspaces_app() -> App {
        use crate::config::{ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "workspaces".into(),
                module_type: "workspaces".into(),
                params: ModuleParams::None,
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.start = vec!["workspaces".into()];
        App::boot(config, vec![]).0
    }

    fn make_workspace(idx: u8, is_focused: bool) -> niri_ipc::Workspace {
        niri_ipc::Workspace {
            id: idx as u64 + 1,
            idx,
            name: None,
            output: Some("eDP-1".to_string()),
            is_urgent: false,
            is_active: is_focused,
            is_focused,
            active_window_id: None,
        }
    }

    fn make_workspace_on_output(
        id: u64,
        idx: u8,
        output: &str,
        is_active: bool,
        is_focused: bool,
        active_window_id: Option<u64>,
    ) -> niri_ipc::Workspace {
        niri_ipc::Workspace {
            id,
            idx,
            name: None,
            output: Some(output.to_string()),
            is_urgent: false,
            is_active,
            is_focused,
            active_window_id,
        }
    }

    fn workspace_items(app: &App) -> Vec<String> {
        app.modules
            .iter()
            .filter(|(_, m)| m.kind() == ModuleKind::WorkspaceItem)
            .map(|(_, m)| m.id().display_name())
            .collect()
    }

    #[test]
    fn workspaces_module_state_updated_on_workspace_change() {
        let mut app = make_workspaces_app();
        send_snapshot(&mut app, vec![make_workspace(0, true)], vec![]);
        assert_eq!(workspace_items(&app).len(), 1);
    }

    #[test]
    fn unavailable_clears_workspace_children_and_cached_compositor_state() {
        let mut app = make_workspaces_app();
        send_snapshot(&mut app, vec![make_workspace(0, true)], vec![]);
        assert!(!workspace_items(&app).is_empty());
        send(&mut app, NiriEvent::Unavailable);
        assert!(workspace_items(&app).is_empty());
        assert!(app.niri.state().workspaces.is_empty());
    }

    #[test]
    fn workspace_render_state_detects_equivalent_snapshots() {
        let workspaces = vec![make_workspace(0, true), make_workspace(1, false)];

        assert!(super::workspace_render_state_equal(
            &workspaces,
            &workspaces.clone()
        ));
    }

    #[test]
    fn an_unchanged_workspace_list_does_not_rebuild_workspace_items() {
        let mut app = make_workspaces_app();
        app.perf = Some(super::super::perf::PerfTracker::default());
        let workspaces = vec![make_workspace(0, true)];
        send_snapshot(&mut app, workspaces.clone(), vec![]);
        let _ = app.perf.as_ref().unwrap().snapshot_and_reset();
        let count = app.modules.len();

        send_snapshot(&mut app, workspaces, vec![make_window(1, None, true)]);

        let snapshot = app.perf.as_ref().unwrap().snapshot_and_reset();
        assert_eq!(snapshot.workspace_rebuilds, 0);
        assert_eq!(app.modules.len(), count);
    }

    #[test]
    fn workspace_items_follow_the_snapshot_order_and_focus() {
        let mut app = make_workspaces_app();
        send_snapshot(
            &mut app,
            vec![
                make_workspace(2, false),
                make_workspace(0, true),
                make_workspace(1, false),
            ],
            vec![],
        );
        assert_eq!(
            workspace_items(&app),
            ["workspace:1", "workspace:2", "workspace:3"]
        );

        send_snapshot(
            &mut app,
            vec![
                make_workspace(2, false),
                make_workspace(0, false),
                make_workspace(1, true),
            ],
            vec![],
        );
        let focused: Vec<_> = (app.niri.state().workspaces.iter())
            .filter(|w| w.is_focused)
            .map(|w| w.idx)
            .collect();
        assert_eq!(focused, [1]);
        assert_eq!(workspace_items(&app).len(), 3);
    }

    #[test]
    fn workspaces_module_state_not_updated_without_workspaces_module_in_config() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        send_snapshot(&mut app, vec![make_workspace(0, true)], vec![]);
        let id = ModuleId::new("workspaces");
        assert!(app.modules.state(&id).is_none());
    }

    fn make_focused_window_app() -> App {
        use crate::config::{ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "focused-window".into(),
                module_type: "focused-window".into(),
                params: ModuleParams::None,
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Default::default()
        };
        config.bars[0].modules.center = vec!["focused-window".into()];
        App::boot(config, vec![]).0
    }

    fn make_window(id: u64, title: Option<&str>, is_focused: bool) -> niri_ipc::Window {
        niri_ipc::Window {
            id,
            title: title.map(|t| t.to_string()),
            app_id: None,
            pid: None,
            parent_id: None,
            workspace_id: None,
            is_focused,
            is_floating: false,
            is_urgent: false,
            layout: niri_ipc::WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (0.0, 0.0),
                window_size: (0, 0),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pinned: None,
                in_scratchpad: false,
                column_display: None,
                is_hidden_tab: false,
            },
            focus_timestamp: None,
        }
    }

    /// The focused-window module's window: its title, or `None` without a window.
    fn focused_title(app: &App) -> Option<Option<String>> {
        match app.modules.state(&ModuleId::new("focused-window")) {
            Some(ModuleState::FocusedWindow(s)) => s.window.as_ref().map(|info| info.title.clone()),
            other => panic!("expected FocusedWindow state, got {other:?}"),
        }
    }

    #[test]
    fn focused_window_state_follows_focus() {
        let mut app = make_focused_window_app();
        send_snapshot(
            &mut app,
            vec![],
            vec![make_window(1, Some("Firefox"), true)],
        );
        assert_eq!(focused_title(&app), Some(Some("Firefox".into())));

        send_snapshot(
            &mut app,
            vec![],
            vec![make_window(1, Some("Firefox"), false)],
        );
        assert_eq!(focused_title(&app), None);
    }

    #[test]
    fn focused_window_state_uses_active_window_when_layer_shell_takes_focus() {
        let mut app = make_focused_window_app();
        send_snapshot(
            &mut app,
            vec![make_workspace_on_output(1, 0, "eDP-1", true, true, Some(1))],
            vec![make_window(1, Some("Firefox"), false)],
        );
        assert_eq!(focused_title(&app), Some(Some("Firefox".into())));
    }

    #[test]
    fn focused_window_state_keeps_window_with_missing_title_and_app_id() {
        let mut app = make_focused_window_app();
        let mut win = make_window(2, None, true);
        win.app_id = Some("org.example.App".into());
        send_snapshot(&mut app, vec![], vec![win]);

        match app.modules.state(&ModuleId::new("focused-window")) {
            Some(ModuleState::FocusedWindow(s)) => {
                let info = s.window.as_ref().expect("window should be present");
                assert!(info.title.is_none());
                assert_eq!(info.app_id.as_deref(), Some("org.example.App"));
            }
            other => panic!("expected FocusedWindow state, got {:?}", other),
        }
    }

    #[test]
    fn focused_window_state_cleared_when_the_window_closes() {
        let mut app = make_focused_window_app();
        send_snapshot(
            &mut app,
            vec![],
            vec![make_window(4, Some("Nautilus"), true)],
        );
        send_snapshot(&mut app, vec![], vec![]);
        assert_eq!(focused_title(&app), None);
    }

    #[test]
    fn focused_window_state_not_updated_without_focused_window_module() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        send_snapshot(
            &mut app,
            vec![],
            vec![make_window(1, Some("Firefox"), true)],
        );
        let id = ModuleId::new("focused-window");
        assert!(app.modules.state(&id).is_none());
    }

    #[test]
    fn each_output_shows_its_workspace_active_window() {
        use crate::surface::SurfaceState;

        let mut app = make_focused_window_app();
        let window = iced::window::Id::unique();
        app.surfaces
            .surfaces
            .insert(window, SurfaceState::new("DP-1".into(), String::new()));
        send_snapshot(
            &mut app,
            vec![
                make_workspace_on_output(10, 1, "eDP-1", true, true, Some(1)),
                make_workspace_on_output(20, 2, "DP-1", true, false, Some(2)),
            ],
            vec![
                make_window(1, Some("Focused"), true),
                make_window(2, Some("Output Active"), false),
            ],
        );

        let model = app.bar_render_model(window);
        match &model.center[0].state {
            ModuleState::FocusedWindow(state) => {
                let title = state.window.as_ref().and_then(|info| info.title.as_deref());
                assert_eq!(title, Some("Output Active"));
            }
            state => panic!("expected focused-window state, got {state:?}"),
        }
    }

    #[test]
    fn output_sizes_and_the_overview_come_with_the_snapshot() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let mut snapshot = Snapshot::niri(vec![], vec![]);
        snapshot.output_sizes = [("eDP-1".to_owned(), (1920.0, 1080.0))].into();
        snapshot.overview_open = true;
        send(&mut app, NiriEvent::Snapshot(snapshot));
        assert_eq!(
            app.niri.state().output_sizes.get("eDP-1"),
            Some(&(1920.0, 1080.0))
        );
        assert!(app.niri.state().overview_open);
    }

    #[test]
    fn a_side_bar_reserves_its_side_of_the_view() {
        let mut config = make_config();
        config.bars[0].edge = crate::config::Edge::Left;
        let reserved =
            crate::surface::bar_geometry::BarGeometry::reservation(&config.bars[0]) as f64;
        assert!(reserved > 0.0);
        let (mut app, _) = App::boot(config, vec![]);
        // A bar surface on every output.
        let _ = app.surfaces.surface_mut(iced::window::Id::unique());
        let mut snapshot = Snapshot::niri(vec![], vec![]);
        snapshot.output_sizes = [("eDP-1".to_owned(), (1920.0, 1080.0))].into();
        send(&mut app, NiriEvent::Snapshot(snapshot));
        assert_eq!(
            app.niri.state().view_insets.get("eDP-1"),
            Some(&(reserved, 0.0))
        );
    }

    #[test]
    fn moving_focus_between_columns_is_announced_once_per_place() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let focus = |app: &mut App, focused: Option<u64>| {
            let windows = [(1, 1, 1), (2, 2, 1), (3, 2, 2)]
                .into_iter()
                .map(|(id, column, tile)| {
                    let mut window = make_window(id, Some("Window"), Some(id) == focused);
                    window.workspace_id = Some(2);
                    window.layout.pos_in_scrolling_layout = Some((column, tile));
                    window
                })
                .collect();
            send_snapshot(app, vec![make_workspace(1, true)], windows);
        };
        focus(&mut app, Some(1));
        focus(&mut app, Some(3));
        // The same place again, and the Shell taking the keyboard, say nothing.
        focus(&mut app, Some(3));
        focus(&mut app, None);
        focus(&mut app, Some(2));

        assert_eq!(
            app.niri.announcements,
            [
                "Column 1 of 2, workspace 1",
                "Column 2 of 2, window 2 of 2",
                "Column 2 of 2, window 1 of 2",
            ]
        );
    }

    #[test]
    fn a_tabbed_column_is_announced_as_tabs() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let focus = |app: &mut App, focused: u64, display| {
            let windows = (1..=2)
                .map(|id| {
                    let mut window = make_window(id, None, id == focused);
                    window.workspace_id = Some(2);
                    window.layout.pos_in_scrolling_layout = Some((1, id as usize));
                    window.layout.column_display = Some(display);
                    window
                })
                .collect();
            send_snapshot(app, vec![make_workspace(1, true)], windows);
        };
        focus(&mut app, 2, niri_ipc::ColumnDisplay::Normal);
        focus(&mut app, 2, niri_ipc::ColumnDisplay::Tabbed);
        focus(&mut app, 1, niri_ipc::ColumnDisplay::Tabbed);
        assert_eq!(
            app.niri.announcements,
            [
                "Column 1 of 1, window 2 of 2, workspace 1",
                "Column 1 of 1, tab 2 of 2",
                "Column 1 of 1, tab 1 of 2",
            ]
        );
    }
}
