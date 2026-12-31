//! What runs behind the panels: the shell's own, streaming modules, and
//! configured providers.
//!
//! A panel that the bar can open runs from the start, so it opens with its
//! content. Any other starts when it opens and stops when it closes.
use std::collections::{HashMap, HashSet};

use canopa_shell::panels::{Link, Sources, link};
use iced::Task;

use super::{App, Message, messages::ModuleRuntimeEvent};
use crate::config::Config;
use crate::external_panel::{PanelCatalog, PanelSource, process};
use crate::modules::{
    ModuleEvent, ModuleId,
    data_source::ModuleDataSourceIdentity,
    network::{NetworkEvent, NetworkState},
    script::ScriptEvent,
};

#[derive(Default)]
pub(super) struct Panels {
    pub(super) sources: Sources,
    /// The names that run whether or not their panel is open.
    kept: HashSet<String>,
    running: HashMap<String, Link>,
    /// The last status of the network, without its signal strength.
    network: Option<NetworkState>,
}

/// Tell a panel's source about a reading, unless it repeats the last one.
pub(super) fn tell<T: PartialEq>(source: &tokio::sync::watch::Sender<Option<T>>, reading: T) {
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
        self.running.insert(name.to_owned(), link);
        let kept = self.kept.contains(name);
        match source {
            PanelSource::Builtin => self
                .sources
                .run(name, host)
                .map_or_else(Task::none, |panel| {
                    // Spawned, because Iced polls the tasks of one update
                    // together: a panic would end the other panels too.
                    Task::future(async { drop(tokio::spawn(panel).await) }).discard()
                }),
            PanelSource::Provider(provider) => Task::stream(process::run(
                name.to_owned(),
                provider.command.clone(),
                host,
                kept,
            ))
            .discard(),
            PanelSource::Module(module, command) => {
                let id = ModuleId::new(&module.name);
                Task::run(
                    process::run(name.to_owned(), command.clone(), host, kept),
                    move |state| {
                        let event = state.map_or(ScriptEvent::Failed, ScriptEvent::Updated);
                        Message::Modules(ModuleRuntimeEvent::Module(
                            id.clone(),
                            ModuleEvent::Script(event),
                        ))
                    },
                )
            }
        }
    }
}

impl App {
    /// Decide which panels run from the start, for this configuration.
    pub(super) fn plan_panels(&mut self) {
        let catalog = PanelCatalog::new(&self.config);
        let builtin = canopa_shell::panels::NAMES.into_iter().filter(|name| {
            catalog.resolve(name) == Some(PanelSource::Builtin) && self.modules.opens_provider(name)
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

    /// Start and stop panels to match the bar and the panel on screen.
    pub(super) fn sync_panels(&mut self) -> Task<Message> {
        let open = self.external_panel_session.provider();
        let Panels { kept, running, .. } = &mut self.panels;
        running.retain(|name, _| kept.contains(name) || open == Some(name));
        let missing: Vec<_> = kept
            .iter()
            .map(String::as_str)
            .chain(open)
            .filter(|name| !running.contains_key(*name))
            .map(str::to_owned)
            .collect();
        let catalog = PanelCatalog::new(&self.config);
        Task::batch(missing.iter().filter_map(|name| {
            let source = catalog.resolve(name)?;
            Some(self.panels.start(name, source))
        }))
    }

    /// The link of a panel that opens now, or `None` when nothing is called
    /// `name`. Only a kept panel that still runs has one already.
    pub(super) fn link_opening_panel(&mut self, name: &str) -> Option<(Link, Task<Message>)> {
        let reused = self.panels.kept.contains(name)
            && self
                .panels
                .running
                .get(name)
                .is_some_and(|link| !link.is_closed());
        if !reused {
            self.panels.running.remove(name);
        }
        let started = self.sync_panels();
        Some((self.panels.running.get(name)?.clone(), started))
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
        use crate::{config::PanelAction, surface::panel::PanelOrigin};
        use canopa_panel_protocol::{PanelContent, v5::HostMessage};
        let mut config = Config::default();
        config.bars[0].modules.end = vec!["privacy".into()];
        let (mut app, _) = App::boot(config, vec![]);
        let bar = iced::window::Id::unique();
        app.surface_mut(bar);
        let (link, mut host) = link();
        host.publish(PanelContent::new("Recording"));
        app.panels.running.insert("privacy".into(), link);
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
