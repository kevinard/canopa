//! One manual preference shared by all module instances. A
//! `org.freedesktop.ScreenSaver` inhibition carries it for the whole session, so
//! it holds while no output is connected; surface-owned Wayland inhibitors cover
//! sessions without that service. Only one request per surface, and one for the
//! session, may be in flight.
use super::{App, Message, messages::ModuleRuntimeEvent};
use crate::modules::data_source::ModuleDataSourceState;
use crate::modules::idle_inhibitor::IdleInhibitorState;
use iced::{Task, window::Id};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Default)]
struct SurfaceInhibitor {
    available: Option<bool>,
    applied: bool,
    pending: Option<bool>,
}

/// Keeps the session's idle inhibition; dropping the last clone ends it.
pub(crate) type SessionHold = Arc<dyn std::fmt::Debug + Send + Sync>;

#[derive(Debug, Default)]
enum SessionInhibitor {
    #[default]
    Released,
    Requested,
    Held {
        _hold: SessionHold,
    },
    /// Refused, or no such service. Tried again on the next toggle.
    Unavailable,
}

#[derive(Debug, Default)]
pub(super) struct IdleInhibitorRuntime {
    wanted: bool,
    session: SessionInhibitor,
    /// The service answered before, so the toggle works without a surface.
    session_offered: bool,
    surfaces: HashMap<Id, SurfaceInhibitor>,
    published: Option<IdleInhibitorState>,
}

impl IdleInhibitorRuntime {
    pub(super) fn toggle(&mut self) {
        self.wanted = !self.wanted;
        // A deliberate interaction also retries a previously unavailable adapter.
        for surface in self.surfaces.values_mut() {
            if surface.available == Some(false) {
                surface.available = None;
            }
        }
        if matches!(self.session, SessionInhibitor::Unavailable) {
            self.session = SessionInhibitor::Released;
        }
    }

    /// Follow the preference with the session's inhibition: end one that is no
    /// longer wanted, and return whether to request one.
    fn reconcile_session(&mut self) -> bool {
        match (&self.session, self.wanted) {
            (SessionInhibitor::Released, true) => {
                self.session = SessionInhibitor::Requested;
                true
            }
            (SessionInhibitor::Held { .. }, false) => {
                self.session = SessionInhibitor::Released;
                false
            }
            _ => false,
        }
    }

    /// The service's answer. A hold that is no longer wanted ends with the next
    /// reconciliation.
    pub(super) fn session_answered(&mut self, hold: Option<SessionHold>) {
        self.session_offered = hold.is_some();
        self.session = match hold {
            Some(hold) => SessionInhibitor::Held { _hold: hold },
            None => SessionInhibitor::Unavailable,
        };
    }

    fn reconcile(&mut self, configured: bool, windows: HashSet<Id>) -> Vec<(Id, bool)> {
        if !configured {
            self.wanted = false;
        }
        self.surfaces.retain(|id, _| windows.contains(id));
        if configured {
            for id in windows {
                self.surfaces.entry(id).or_default();
            }
        }
        let mut requests = Vec::new();
        for (id, surface) in &mut self.surfaces {
            if surface.pending.is_none()
                && (surface.available.is_none()
                    || (surface.available == Some(true) && surface.applied != self.wanted))
            {
                surface.pending = Some(self.wanted);
                requests.push((*id, self.wanted));
            }
        }
        if !configured {
            self.surfaces
                .retain(|_, surface| surface.pending.is_some() || surface.applied);
        }
        requests
    }

    pub(super) fn completed(&mut self, window: Id, requested: bool, available: bool) {
        let Some(surface) = self.surfaces.get_mut(&window) else {
            return;
        };
        if surface.pending != Some(requested) {
            return;
        }
        surface.pending = None;
        surface.available = Some(available);
        surface.applied = requested && available;
    }

    fn state(&self) -> IdleInhibitorState {
        if matches!(self.session, SessionInhibitor::Held { .. }) && self.wanted {
            IdleInhibitorState::Active
        } else if matches!(self.session, SessionInhibitor::Requested)
            || self
                .surfaces
                .values()
                .any(|surface| surface.pending.is_some())
        {
            IdleInhibitorState::Pending
        } else if self
            .surfaces
            .values()
            .any(|surface| surface.available == Some(true))
            || (self.session_offered && !self.wanted)
        {
            if self.wanted {
                IdleInhibitorState::Active
            } else {
                IdleInhibitorState::Inactive
            }
        } else {
            IdleInhibitorState::Unavailable
        }
    }
}

impl App {
    pub(super) fn sync_idle_inhibitor(&mut self) -> Task<Message> {
        let configured = self
            .modules
            .has_data_source(crate::modules::data_source::ModuleDataSourceIdentity::IdleInhibitor);
        let runtime = &self.data_sources.idle_inhibitor;
        if !configured
            && runtime.surfaces.is_empty()
            && matches!(
                runtime.session,
                SessionInhibitor::Released | SessionInhibitor::Unavailable
            )
        {
            return Task::none();
        }
        // Initial size comes from the opened backend window. Never issue a
        // request for a planned surface before its Wayland unit exists.
        let windows = self
            .surfaces
            .keys()
            .copied()
            .filter(|id| {
                self.surfaces
                    .surface(*id)
                    .is_some_and(|s| s.screen_size.0 > 0 && s.screen_size.1 > 0)
            })
            .collect();
        let runtime = &mut self.data_sources.idle_inhibitor;
        let requests = runtime.reconcile(configured, windows);
        let request_session = runtime.reconcile_session();
        let state = runtime.state();
        let changed = configured && runtime.published != Some(state);
        runtime.published = configured.then_some(state);
        let mut tasks: Vec<_> = requests
            .into_iter()
            .map(|(window, enabled)| set_inhibition(window, enabled))
            .collect();
        if request_session {
            tasks.push(Task::perform(inhibit_session(), |hold| {
                Message::Modules(ModuleRuntimeEvent::IdleSessionHold(hold))
            }));
        }
        if changed {
            tracing::debug!(target: "canopa_shell::idle_inhibitor", ?state, "idle inhibitor state changed");
            let transition = self
                .data_sources
                .apply_source_state(ModuleDataSourceState::IdleInhibitor(state));
            tasks.push(self.apply_module_data_source_transition(transition));
        }
        Task::batch(tasks)
    }
}

/// Inhibit the session's idle actions without a compositor surface.
async fn inhibit_session() -> Option<SessionHold> {
    let request = async { screen_saver_hold(zbus::Connection::session().await?).await };
    match tokio::time::timeout(std::time::Duration::from_secs(2), request).await {
        Ok(Ok(hold)) => Some(hold),
        Ok(Err(error)) => {
            tracing::info!(target: "canopa_shell::idle_inhibitor", %error, "no session idle inhibition");
            None
        }
        Err(_) => {
            tracing::warn!(target: "canopa_shell::idle_inhibitor", "session idle inhibition timed out");
            None
        }
    }
}

/// The inhibition lasts as long as its caller stays on the bus, so `connection`
/// is private to the hold and closing it is the release.
async fn screen_saver_hold(connection: zbus::Connection) -> zbus::Result<SessionHold> {
    connection
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Inhibit",
            &("Canopa Shell", "Keep awake"),
        )
        .await?;
    Ok(Arc::new(connection))
}

fn set_inhibition(window: Id, enabled: bool) -> Task<Message> {
    use iced_exwlshell::actions::{
        ExWlShellCustomAction, ExWlShellCustomActionWithId, IdleInhibitionSink,
    };
    use std::sync::Mutex;
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    let sender = Mutex::new(Some(sender));
    let sink = IdleInhibitionSink::callback(move |available| {
        if let Ok(mut sender) = sender.lock()
            && let Some(sender) = sender.take()
        {
            let _ = sender.send(available);
        }
    });
    Task::batch([
        Task::done(Message::LayerShell(ExWlShellCustomActionWithId(
            Some(window),
            ExWlShellCustomAction::SetIdleInhibition { enabled, sink },
        ))),
        Task::perform(
            async move { receiver.await.unwrap_or(false) },
            move |available| {
                Message::Modules(ModuleRuntimeEvent::IdleInhibitorApplied {
                    window,
                    requested: enabled,
                    available,
                })
            },
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_off_and_serializes_rapid_toggles() {
        let mut runtime = IdleInhibitorRuntime::default();
        let window = Id::unique();
        let windows = HashSet::from([window]);
        assert_eq!(
            runtime.reconcile(true, windows.clone()),
            vec![(window, false)]
        );
        runtime.completed(window, false, true);
        assert_eq!(runtime.state(), IdleInhibitorState::Inactive);
        runtime.toggle();
        assert_eq!(
            runtime.reconcile(true, windows.clone()),
            vec![(window, true)]
        );
        runtime.toggle();
        assert!(runtime.reconcile(true, windows.clone()).is_empty());
        assert_eq!(runtime.state(), IdleInhibitorState::Pending);
        runtime.completed(window, true, true);
        assert_eq!(
            runtime.reconcile(true, windows.clone()),
            vec![(window, false)]
        );
        runtime.completed(window, false, true);
        assert!(runtime.reconcile(true, windows).is_empty());
        assert_eq!(runtime.state(), IdleInhibitorState::Inactive);
    }

    #[test]
    fn output_replacement_preserves_preference_and_ignores_retired_acknowledgement() {
        let mut runtime = IdleInhibitorRuntime::default();
        let old = Id::unique();
        let new = Id::unique();
        runtime.toggle();
        assert_eq!(
            runtime.reconcile(true, HashSet::from([old])),
            vec![(old, true)]
        );
        runtime.completed(old, true, true);
        assert_eq!(runtime.state(), IdleInhibitorState::Active);
        runtime.reconcile(true, HashSet::new());
        assert_eq!(runtime.state(), IdleInhibitorState::Unavailable);
        assert_eq!(
            runtime.reconcile(true, HashSet::from([new])),
            vec![(new, true)]
        );
        runtime.completed(old, true, false);
        runtime.completed(new, true, true);
        assert_eq!(runtime.state(), IdleInhibitorState::Active);
        assert!(!runtime.surfaces.contains_key(&old));
    }

    #[test]
    fn removing_last_module_releases_inhibition_and_resets_preference() {
        let mut runtime = IdleInhibitorRuntime::default();
        let window = Id::unique();
        let windows = HashSet::from([window]);
        runtime.toggle();
        runtime.reconcile(true, windows.clone());
        // Removal while enable is in flight still releases after it completes.
        assert!(runtime.reconcile(false, windows.clone()).is_empty());
        runtime.completed(window, true, true);
        assert_eq!(
            runtime.reconcile(false, windows.clone()),
            vec![(window, false)]
        );
        runtime.completed(window, false, true);
        assert!(runtime.reconcile(false, windows.clone()).is_empty());
        assert!(runtime.surfaces.is_empty());
        assert_eq!(runtime.reconcile(true, windows), vec![(window, false)]);
    }

    #[test]
    fn unsupported_protocol_stays_unavailable_without_polling_or_false_active_state() {
        let mut runtime = IdleInhibitorRuntime::default();
        let window = Id::unique();
        let windows = HashSet::from([window]);
        runtime.reconcile(true, windows.clone());
        runtime.completed(window, false, false);
        assert_eq!(runtime.state(), IdleInhibitorState::Unavailable);
        assert!(runtime.reconcile(true, windows.clone()).is_empty());
        runtime.toggle();
        assert_eq!(
            runtime.reconcile(true, windows.clone()),
            vec![(window, true)]
        );
        runtime.completed(window, true, false);
        assert_eq!(runtime.state(), IdleInhibitorState::Unavailable);
        assert!(runtime.reconcile(true, windows).is_empty());
    }

    fn hold() -> (SessionHold, std::sync::Weak<()>) {
        let hold = Arc::new(());
        let watch = Arc::downgrade(&hold);
        (hold, watch)
    }

    #[test]
    fn a_toggle_during_the_request_ends_the_late_inhibition() {
        let mut runtime = IdleInhibitorRuntime::default();
        runtime.toggle();
        assert!(runtime.reconcile_session());
        assert_eq!(runtime.state(), IdleInhibitorState::Pending);
        runtime.toggle();
        assert!(!runtime.reconcile_session(), "one request at a time");
        let (hold, watch) = hold();
        runtime.session_answered(Some(hold));
        assert!(watch.strong_count() > 0);
        assert!(!runtime.reconcile_session());
        assert_eq!(watch.strong_count(), 0);
        assert_eq!(runtime.state(), IdleInhibitorState::Inactive);
    }

    #[test]
    fn without_the_service_the_compositor_inhibitor_remains_and_a_toggle_asks_again() {
        let mut runtime = IdleInhibitorRuntime::default();
        let window = Id::unique();
        runtime.toggle();
        assert!(runtime.reconcile_session());
        runtime.reconcile(true, HashSet::from([window]));
        runtime.completed(window, true, true);
        runtime.session_answered(None);
        assert!(!runtime.reconcile_session());
        assert_eq!(runtime.state(), IdleInhibitorState::Active);
        runtime.toggle();
        runtime.toggle();
        assert!(runtime.reconcile_session());
    }

    fn app_with_modules(names: &[&str]) -> App {
        use crate::config::{Config, ModuleConfig, ModuleParams};
        let mut config = Config {
            modules: names
                .iter()
                .map(|name| ModuleConfig {
                    name: (*name).into(),
                    module_type: "idle-inhibitor".into(),
                    params: ModuleParams::IdleInhibitor(Default::default()),
                    actions: Default::default(),
                })
                .collect(),
            ..Config::default()
        };
        config.bars[0].modules.start = names.iter().map(|name| (*name).into()).collect();
        config.bars[0].modules.center.clear();
        config.bars[0].modules.end.clear();
        App::boot(config, vec!["DP-1".into()]).0
    }

    #[test]
    fn keep_awake_survives_losing_every_output() {
        use crate::modules::{ModuleId, ModuleState};
        let mut app = app_with_modules(&["awake"]);
        let state = |app: &App| app.modules.state(&ModuleId::new("awake")).cloned();
        let toggle = || Message::Modules(ModuleRuntimeEvent::ToggleIdleInhibitor);
        let (hold, watch) = hold();
        let _ = app.update(toggle());
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::IdleSessionHold(Some(
            hold,
        ))));
        let active = Some(ModuleState::IdleInhibitor(IdleInhibitorState::Active));
        assert_eq!(state(&app), active);

        let _ = app.reconcile_bar_surfaces_from_observed_outputs(Some(Vec::new()));
        let _ = app.sync_idle_inhibitor();
        assert_eq!(app.surfaces.keys().count(), 0);
        assert!(watch.strong_count() > 0);

        let _ = app.reconcile_bar_surfaces_from_observed_outputs(Some(vec!["DP-1".into()]));
        let _ = app.sync_idle_inhibitor();
        assert_eq!(state(&app), active);
        let _ = app.update(toggle());
        assert_eq!(watch.strong_count(), 0);
    }

    #[test]
    fn configured_instances_share_acknowledged_state() {
        use crate::modules::{ModuleId, ModuleState};
        let mut app = app_with_modules(&["first", "second"]);
        let window = *app.surfaces.keys().next().unwrap();
        app.surfaces.surface_mut(window).screen_size = (1000, 40);
        let _ = app.sync_idle_inhibitor();
        for (requested, expected) in [
            (false, IdleInhibitorState::Inactive),
            (true, IdleInhibitorState::Active),
        ] {
            if requested {
                let _ = app.update(Message::Modules(ModuleRuntimeEvent::ToggleIdleInhibitor));
                let _ = app.update(Message::Modules(ModuleRuntimeEvent::IdleSessionHold(None)));
            }
            let _ = app.update(Message::Modules(ModuleRuntimeEvent::IdleInhibitorApplied {
                window,
                requested,
                available: true,
            }));
            for name in ["first", "second"] {
                assert_eq!(
                    app.modules.state(&ModuleId::new(name)),
                    Some(&ModuleState::IdleInhibitor(expected))
                );
            }
        }
    }

    /// The service sees the inhibition end when the hold is dropped.
    #[tokio::test]
    async fn dropping_the_hold_leaves_the_bus() {
        struct ScreenSaver(tokio::sync::mpsc::UnboundedSender<String>);
        #[zbus::interface(name = "org.freedesktop.ScreenSaver")]
        impl ScreenSaver {
            fn inhibit(
                &self,
                _application: &str,
                _reason: &str,
                #[zbus(header)] header: zbus::message::Header<'_>,
            ) -> u32 {
                let _ = self.0.send(header.sender().unwrap().to_string());
                1
            }
        }
        let bus = canopa_services::testing::TestBus::new();
        let (sender, mut callers) = tokio::sync::mpsc::unbounded_channel();
        let service = bus.connect().await;
        service
            .object_server()
            .at("/org/freedesktop/ScreenSaver", ScreenSaver(sender))
            .await
            .unwrap();
        service
            .request_name("org.freedesktop.ScreenSaver")
            .await
            .unwrap();
        let names = zbus::fdo::DBusProxy::new(&service).await.unwrap();
        let hold = screen_saver_hold(bus.connect().await).await.unwrap();
        let caller: zbus::names::BusName = callers.recv().await.unwrap().try_into().unwrap();
        assert!(names.name_has_owner(caller.clone()).await.unwrap());
        drop(hold);
        for _ in 0..100 {
            if !names.name_has_owner(caller.clone()).await.unwrap() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the inhibiting connection stayed open");
    }
}
