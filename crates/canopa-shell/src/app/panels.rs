//! What runs behind the panels: the shell's own, streaming modules, and
//! configured providers.
//!
//! A panel that the bar can open runs from the start, so it opens with its
//! content. Any other starts when it opens and stops when it closes.
use std::collections::{HashMap, HashSet};

use canopa_shell::panels::{Link, Sources, link};
use iced::Task;
use tokio::sync::watch;

use super::{App, Message, messages::ModuleRuntimeEvent};
use crate::config::{Config, ConfiguredCommand, PanelAction};
use crate::external_panel::{PanelCatalog, PanelSource, process};
use crate::modules::{
    ModuleEvent, ModuleId,
    data_source::ModuleDataSourceIdentity,
    network::{NetworkEvent, NetworkState},
    script::{ScriptEvent, ScriptState},
};

#[derive(Default)]
pub(super) struct Panels {
    pub(super) sources: Sources,
    /// The names that run whether or not their panel is open.
    kept: HashSet<String>,
    running: HashMap<String, Running>,
    /// The last status of the network, without its signal strength.
    network: Option<NetworkState>,
}

struct Running {
    link: Link,
    /// Whether it was started to run whether or not its panel is open.
    kept: bool,
    /// What the bar module of a streaming process shows; `None` once it stops.
    module: Option<watch::Receiver<Option<ScriptState>>>,
}

/// Wait for the next state of a streaming module. One wait at a time, which
/// takes the latest state, so a module that writes faster than the shell draws
/// queues nothing.
fn follow(module: ModuleId, mut updates: watch::Receiver<Option<ScriptState>>) -> Task<Message> {
    Task::future(async move {
        updates.changed().await.ok()?;
        Some(ModuleRuntimeEvent::Streamed { module, updates })
    })
    .then(|event| event.map_or_else(Task::none, |event| Task::done(Message::Modules(event))))
}

/// Tell a panel's source about a reading, unless it repeats the last one.
pub(super) fn tell<T: PartialEq>(source: &watch::Sender<Option<T>>, reading: T) {
    source.send_if_modified(|last| {
        let changed = last.as_ref() != Some(&reading);
        if changed {
            *last = Some(reading);
        }
        changed
    });
}

impl Panels {
    /// Stop what `new` configures differently; it starts again if still wanted.
    pub(super) fn reconfigure(&mut self, old: &Config, new: &Config) {
        let (old, new) = (PanelCatalog::new(old), PanelCatalog::new(new));
        self.running
            .retain(|name, _| old.resolve(name) == new.resolve(name));
    }

    /// Whether the shell's own panel called `name` runs, open or not.
    pub(super) fn runs(&self, name: &str) -> bool {
        self.running.contains_key(name)
    }

    /// Whether a running panel shows what this source of the bar reads.
    pub(super) fn reads(&self, identity: ModuleDataSourceIdentity) -> bool {
        match identity {
            ModuleDataSourceIdentity::Media => self.runs("media"),
            ModuleDataSourceIdentity::Privacy => self.runs("privacy"),
            ModuleDataSourceIdentity::Network => self.runs("wifi"),
            _ => false,
        }
    }

    /// Tell the Wi-Fi panel that the network's status changed, unless only the
    /// signal did: it follows that itself while it is open.
    pub(super) fn network_changed(&mut self, event: &NetworkEvent) {
        let status = match event {
            NetworkEvent::StateChanged(state) => {
                let mut state = state.clone();
                if let Some(link) = state.wifi.as_mut().and_then(|wifi| wifi.network.as_mut()) {
                    link.strength = 0;
                }
                Some(state)
            }
            NetworkEvent::Unavailable => None,
        };
        if self.network != status {
            self.network = status;
            self.sources.network.send_replace(());
        }
    }

    pub(super) fn need_system_bus(&self) -> bool {
        ["wifi", "bluetooth", "power"]
            .iter()
            .any(|name| self.runs(name))
    }

    fn start(&mut self, name: &str, source: PanelSource<'_>) -> Task<Message> {
        let (link, host) = link();
        let kept = self.kept.contains(name);
        let run = |command: &ConfiguredCommand, host| {
            let (module, updates) = watch::channel(None);
            let command = command.clone();
            let process = process::run(name.to_owned(), command, host, module, kept);
            (Task::future(process).discard(), updates)
        };
        let mut module = None;
        let task = match source {
            PanelSource::Builtin => self
                .sources
                .run(name, host)
                .map_or_else(Task::none, |panel| {
                    // Spawned, because Iced polls the tasks of one update
                    // together: a panic would end the other panels too.
                    Task::future(async { drop(tokio::spawn(panel).await) }).discard()
                }),
            PanelSource::Provider(provider) => run(&provider.command, host).0,
            PanelSource::Module(command) => {
                let (process, updates) = run(command, host);
                module = Some(updates.clone());
                Task::batch([process, follow(ModuleId::new(name), updates)])
            }
        };
        self.running
            .insert(name.to_owned(), Running { link, kept, module });
        task
    }
}

impl App {
    /// Show the latest state of a streaming module, unless its process was
    /// replaced since, and wait for the next one.
    pub(super) fn handle_streamed_module(
        &mut self,
        module: ModuleId,
        mut updates: watch::Receiver<Option<ScriptState>>,
    ) -> Task<Message> {
        let running = self.panels.running.get(module.configured_name());
        if !running
            .and_then(|running| running.module.as_ref())
            .is_some_and(|current| current.same_channel(&updates))
        {
            return Task::none();
        }
        let state = updates.borrow_and_update().clone();
        let shown = self.show_streamed_module(module.clone(), state);
        Task::batch([shown, follow(module, updates)])
    }

    /// Show again what the streaming modules last said, after a reload that
    /// changed how they look and not their commands. A process that ran only
    /// for its open panel is about to be replaced, and says nothing here.
    pub(super) fn restore_streamed_modules(&mut self) -> Task<Message> {
        let states: Vec<_> = self
            .panels
            .running
            .iter()
            .filter_map(|(name, running)| {
                let module = running.module.as_ref().filter(|_| running.kept)?;
                // It has said nothing yet.
                if !module.has_changed().unwrap_or(true) {
                    return None;
                }
                Some((ModuleId::new(name), module.borrow().clone()))
            })
            .filter(|(id, _)| self.modules.kind_for(id).is_some())
            .collect();
        Task::batch(
            states
                .into_iter()
                .map(|(id, state)| self.show_streamed_module(id, state)),
        )
    }

    fn show_streamed_module(
        &mut self,
        module: ModuleId,
        state: Option<ScriptState>,
    ) -> Task<Message> {
        let event = state.map_or(ScriptEvent::Failed, ScriptEvent::Updated);
        self.handle_module_event(module, ModuleEvent::Script(event))
    }

    /// Decide which panels run from the start, for this configuration.
    pub(super) fn plan_panels(&mut self) {
        let catalog = PanelCatalog::new(&self.config);
        let bars = self
            .config
            .bars
            .iter()
            .flat_map(|bar| &bar.actions.bindings)
            .map(|binding| binding.action.clone());
        let opened: HashSet<_> = self
            .modules
            .module_actions()
            .map(|(module, action)| self.quick_settings_action(module, action.clone()))
            .chain(bars)
            .filter_map(|action| match action {
                PanelAction::OpenProvider(name) => Some(name),
                _ => None,
            })
            .collect();
        let builtin = canopa_shell::panels::NAMES.into_iter().filter(|name| {
            catalog.resolve(name) == Some(PanelSource::Builtin) && opened.contains(*name)
        });
        let streaming = self
            .config
            .modules
            .iter()
            .filter(|module| module.params.streaming_command().is_some())
            .map(|module| module.name.as_str())
            .filter(|name| self.modules.kind_for(&ModuleId::new(*name)).is_some());
        self.panels.kept = builtin.chain(streaming).map(str::to_owned).collect();
    }

    /// Start and stop panels, and the sources they read, to match the bar and
    /// the panel on screen.
    pub(super) fn sync_panels(&mut self) -> Task<Message> {
        let open = self.external_panel_session.provider();
        let Panels { kept, running, .. } = &mut self.panels;
        running.retain(|name, running| {
            let keep = kept.contains(name);
            // Placing a module on a bar changes how its process is run.
            running.kept == keep && (keep || open == Some(name))
        });
        let missing: Vec<_> = kept
            .iter()
            .map(String::as_str)
            .chain(open)
            .filter(|name| !running.contains_key(*name))
            .map(str::to_owned)
            .collect();
        let catalog = PanelCatalog::new(&self.config);
        let tasks = Task::batch(missing.iter().filter_map(|name| {
            let source = catalog.resolve(name)?;
            Some(self.panels.start(name, source))
        }));
        self.data_sources.follow(&self.modules, &self.panels);
        tasks
    }

    /// The link of a panel that opens now, or `None` when nothing is called
    /// `name`. Only a kept panel that still runs has one already.
    pub(super) fn link_opening_panel(&mut self, name: &str) -> Option<(Link, Task<Message>)> {
        let reused = self.panels.kept.contains(name)
            && self
                .panels
                .running
                .get(name)
                .is_some_and(|running| !running.link.is_closed());
        if !reused {
            self.panels.running.remove(name);
        }
        let started = self.sync_panels();
        Some((self.panels.running.get(name)?.link.clone(), started))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ConfiguredCommand, streaming_module_for_test};

    fn command(name: &str) -> ConfiguredCommand {
        ConfiguredCommand::argv_for_test(name, Vec::new())
    }

    #[test]
    fn what_the_bar_opens_runs_and_a_changed_command_restarts() {
        let mut config = Config {
            modules: vec![
                streaming_module_for_test("trains", command("trains")),
                streaming_module_for_test("unplaced", command("unplaced")),
            ],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["volume".into(), "trains".into()];
        let (mut app, _) = App::boot(config, vec![]);
        assert!(app.panels.runs("audio") && app.panels.runs("trains"));
        assert!(!app.panels.runs("unplaced") && !app.panels.runs("wifi"));

        let old = app.config.clone();
        app.config.modules[0].params = streaming_module_for_test("trains", command("buses")).params;
        app.panels.reconfigure(&old, &app.config);
        assert!(app.panels.runs("audio") && !app.panels.runs("trains"));
        app.plan_panels();
        let _ = app.sync_panels();
        assert!(app.panels.runs("trains"));
    }

    #[test]
    fn the_shipped_configuration_runs_every_panel_that_quick_settings_opens() {
        let (config, _) = crate::config::load(&canopa_config::Request::Defaults, false).unwrap();
        let (app, _) = App::boot(config, vec![]);
        for name in canopa_shell::panels::NAMES {
            assert!(app.panels.runs(name), "{name} would open without content");
        }
    }

    #[test]
    fn a_panel_that_only_the_bar_itself_opens_runs_too() {
        let mut config = Config::default();
        config.bars[0].modules.end = Vec::new();
        config.bars[0]
            .actions
            .bindings
            .push(crate::config::ActionBinding {
                trigger: crate::config::ActionTrigger::RightClick,
                action: PanelAction::OpenProvider("audio".into()),
            });
        let (app, _) = App::boot(config, vec![]);
        assert!(app.panels.runs("audio") && !app.panels.runs("wifi"));
    }

    #[test]
    fn a_module_that_only_looks_different_keeps_its_process_and_its_state() {
        let mut config = Config {
            modules: vec![streaming_module_for_test("trains", command("trains"))],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["trains".into()];
        let (mut app, _) = App::boot(config.clone(), vec![]);
        let (process, updates) = watch::channel(None);
        app.panels.running.get_mut("trains").unwrap().module = Some(updates.clone());
        process.send_replace(Some(ScriptState {
            text: "2 trains".into(),
            ..Default::default()
        }));
        config.modules[0]
            .actions
            .bindings
            .push(crate::config::ActionBinding {
                trigger: crate::config::ActionTrigger::Click,
                action: PanelAction::OpenProvider("trains".into()),
            });
        let _ = app.install_configuration(config).unwrap();
        let _ = app.sync_panels();
        let kept = app.panels.running["trains"].module.as_ref().unwrap();
        assert!(kept.same_channel(&updates));
        let Some(crate::modules::ModuleState::Script(state)) =
            app.modules.state(&ModuleId::new("trains"))
        else {
            panic!("the module keeps its state")
        };
        assert_eq!(state.text, "2 trains");
    }

    #[test]
    fn an_indicator_added_beside_its_running_panel_shows_what_the_panel_knows() {
        use crate::modules::data_source::ModuleDataSourceIdentity::Privacy;
        let mut config = Config::default();
        config.bars[0].modules.end = Vec::new();
        config.bars[0]
            .actions
            .bindings
            .push(crate::config::ActionBinding {
                trigger: crate::config::ActionTrigger::RightClick,
                action: PanelAction::OpenProvider("privacy".into()),
            });
        let (mut app, _) = App::boot(config.clone(), vec![]);
        let recording = canopa_shell::privacy::Use {
            kind: canopa_shell::privacy::Kind::Microphone,
            application: "Recorder".into(),
            icon: None,
            target: None,
            since: 0,
            cast: None,
        };
        let _ = app.update(Message::Modules(ModuleRuntimeEvent::Privacy(vec![
            recording.clone(),
        ])));
        config.bars[0].modules.end = vec!["privacy".into()];
        let _ = app.install_configuration(config.clone()).unwrap();
        let _ = app.sync_panels();
        assert_eq!(
            app.modules.state(&ModuleId::new("privacy")),
            Some(&crate::modules::ModuleState::Privacy(vec![recording]))
        );
        // Nothing follows it any more: its reading would go stale.
        config.bars[0].modules.end = Vec::new();
        config.bars[0].actions.bindings.clear();
        let _ = app.install_configuration(config).unwrap();
        let _ = app.sync_panels();
        assert!(
            !app.data_sources
                .active_identities_for_test()
                .contains(&Privacy)
        );
    }

    #[test]
    fn a_module_placed_on_a_bar_while_its_panel_is_open_gets_a_process_that_stays() {
        let config = Config {
            modules: vec![streaming_module_for_test("trains", command("trains"))],
            ..Config::default()
        };
        let (mut app, _) = App::boot(config, vec![]);
        let panel = super::super::external_panel_session::ExternalPanelPanelIdentity {
            origin_window: iced::window::Id::unique(),
            origin: crate::surface::panel::PanelOrigin::Bar,
            provider_name: "trains".into(),
        };
        app.external_panel_session
            .begin_open_provider("session".into(), panel);
        let (before, _) = app.link_opening_panel("trains").unwrap();
        assert!(!app.panels.running["trains"].kept);
        let (process, updates) = watch::channel(None);
        app.panels.running.get_mut("trains").unwrap().module = Some(updates);
        process.send_replace(Some(ScriptState::default()));
        let mut config = app.config.clone();
        config.bars[0].modules.end.push("trains".into());
        let _ = app.install_configuration(config).unwrap();
        let _ = app.sync_panels();
        let id = ModuleId::new("trains");
        assert_eq!(app.modules.state(&id), None, "it speaks for itself");
        let running = &app.panels.running["trains"];
        assert!(running.kept && !running.link.content().same_channel(&before.content()));
    }

    #[test]
    fn a_streaming_module_shows_the_latest_state_of_its_current_process() {
        let mut config = Config {
            modules: vec![streaming_module_for_test("trains", command("trains"))],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["trains".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let shown = |app: &App| {
            app.modules
                .states_of_kind(crate::modules::ModuleKind::Script)
                .map(|state| match state {
                    crate::modules::ModuleState::Script(state) => state.text.clone(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
        };
        let state = |text: &str| {
            Some(ScriptState {
                text: text.into(),
                ..Default::default()
            })
        };
        let streamed = |updates: &watch::Receiver<_>| {
            Message::Modules(ModuleRuntimeEvent::Streamed {
                module: ModuleId::new("trains"),
                updates: updates.clone(),
            })
        };
        let replaced = app.panels.running["trains"].module.clone().unwrap();
        let (process, updates) = watch::channel(None);
        app.panels.running.get_mut("trains").unwrap().module = Some(updates.clone());

        // Written while the shell was busy: one message shows the last one.
        process.send_replace(state("1 train"));
        let queued = streamed(&updates);
        process.send_replace(state("2 trains"));
        let _ = app.update(queued);
        assert_eq!(shown(&app), ["2 trains"]);
        // Still queued from the process of an earlier configuration.
        let _ = app.update(streamed(&replaced));
        assert_eq!(shown(&app), ["2 trains"]);
        process.send_replace(None);
        let _ = app.update(streamed(&updates));
        assert_eq!(shown(&app), [""], "it stopped");
    }

    #[test]
    fn a_panel_the_bar_does_not_open_runs_while_it_is_open() {
        let mut config = Config::default();
        config.bars[0].modules.end = Vec::new();
        let (mut app, _) = App::boot(config, vec![]);
        app.external_panel_session.begin_open_provider(
            "session".into(),
            super::super::external_panel_session::ExternalPanelPanelIdentity {
                origin_window: iced::window::Id::unique(),
                origin: crate::surface::panel::PanelOrigin::Bar,
                provider_name: "wifi".into(),
            },
        );
        assert!(app.link_opening_panel("wifi").is_some());
        assert!(app.panels.reads(ModuleDataSourceIdentity::Network));
        app.external_panel_session.close();
        let _ = app.sync_panels();
        assert!(!app.panels.runs("wifi"));
    }

    #[tokio::test]
    async fn a_panel_the_bar_opens_has_its_content_on_its_first_frame() {
        use crate::surface::panel::PanelOrigin;
        use canopa_panel_protocol::{PanelContent, v5::HostMessage};
        let mut config = Config::default();
        config.bars[0].modules.end = vec!["privacy".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let bar = iced::window::Id::unique();
        app.surface_mut(bar);
        let (link, mut host) = link();
        host.publish(PanelContent::new("Recording"));
        let running = Running {
            link,
            kept: true,
            module: None,
        };
        app.panels.running.insert("privacy".into(), running);
        let open = PanelAction::OpenProvider("privacy".into());
        let _ = app.dispatch_panel_action(bar, PanelOrigin::Bar, open);
        let shown = app
            .foreground
            .active_panel_tree()
            .expect("the panel is open");
        let crate::surface::panel::PanelContent::ExternalProvider(content) = &shown.content else {
            panic!("the provider's panel")
        };
        assert_eq!(
            content.document.canopa().unwrap().content.title,
            "Recording"
        );
        let _ = app.close_active_panel();
        assert_eq!(host.message().await, Some(HostMessage::open()));
        assert_eq!(host.message().await, Some(HostMessage::close()));
        assert!(app.panels.runs("privacy"), "it keeps following its source");
    }
}
