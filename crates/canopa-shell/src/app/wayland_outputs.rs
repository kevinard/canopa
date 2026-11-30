//! Named Wayland outputs, followed through the runtime's output events so Bar
//! Surfaces can be planned before any surface exists.
use std::collections::BTreeMap;

use iced::{Subscription, Task};
use iced_exwlshell::shell::{ShellEvent, ShellReceiver};

use super::{App, Message};

/// One output event, keyed by the output's `wl_registry` global name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The output is connected under this connector name.
    Named { global: u32, name: String },
    /// The output was disconnected.
    Removed { global: u32 },
}

impl Change {
    /// The output change carried by a shell event. An output whose connector
    /// name is not known yet is skipped until an update names it.
    fn from_shell_event(event: ShellEvent) -> Option<Self> {
        match event {
            ShellEvent::OutputAdded(info) | ShellEvent::OutputUpdated(info) => Some(Self::Named {
                global: info.id,
                name: info.name.clone()?,
            }),
            ShellEvent::OutputRemoved(info) => Some(Self::Removed { global: info.id }),
            _ => None,
        }
    }
}

/// Connector names of the connected outputs, by global name.
#[derive(Debug, Default)]
pub(crate) struct WaylandOutputs {
    names: BTreeMap<u32, String>,
}

impl WaylandOutputs {
    /// Record `change`. Returns whether the known names changed.
    fn apply(&mut self, change: Change) -> bool {
        match change {
            Change::Named { global, name } => {
                self.names.insert(global, name.clone()).as_ref() != Some(&name)
            }
            Change::Removed { global } => self.names.remove(&global).is_some(),
        }
    }

    fn names(&self) -> Vec<String> {
        self.names.values().cloned().collect()
    }
}

/// Output changes from the runtime's shell broadcast. A new subscriber is
/// sent every connected output first.
pub(super) fn subscription(shell_events: &ShellReceiver) -> Subscription<Message> {
    shell_events
        .listen()
        .filter_map(|event| Change::from_shell_event(event).map(Message::WaylandOutput))
}

impl App {
    /// Follow Wayland outputs reported on the runtime's shell broadcast.
    pub(crate) fn follow_wayland_outputs(&mut self, shell_events: ShellReceiver) {
        self.shell_events = Some(shell_events);
    }

    /// Reconciles live **Bar Surfaces** and wallpapers after an output change.
    pub(super) fn handle_wayland_output(&mut self, change: Change) -> Task<Message> {
        // A repeated name (the replay to a new subscriber, or an update that
        // only changed the mode) still has to make the outputs known once.
        if !self.wayland_outputs.apply(change) && self.eligible_outputs_known() {
            return Task::none();
        }
        self.reconcile_wayland_outputs()
    }

    fn reconcile_wayland_outputs(&mut self) -> Task<Message> {
        let outputs = self.wayland_outputs.names();
        self.foreground.remember_dismissal_outputs(outputs.clone());
        let mut tasks = self.reconcile_bar_surfaces_from_observed_outputs(Some(outputs));
        tasks.extend(self.reconcile_wallpaper());
        Task::batch(tasks)
    }

    fn eligible_outputs_known(&self) -> bool {
        matches!(
            self.eligible_outputs,
            super::eligible_outputs::EligibleOutputState::Known(_)
        )
    }

    /// Replace the known outputs with `names` in one reconciliation, as if the
    /// compositor had reported them together.
    #[cfg(test)]
    pub(super) fn set_wayland_outputs_for_test(&mut self, names: &[&str]) -> Task<Message> {
        self.wayland_outputs.names = (1..)
            .zip(names.iter().map(|name| name.to_string()))
            .collect();
        self.reconcile_wayland_outputs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(global: u32, name: &str) -> Change {
        Change::Named {
            global,
            name: name.into(),
        }
    }

    #[test]
    fn outputs_follow_names_by_global() {
        let mut outputs = WaylandOutputs::default();
        assert!(outputs.apply(named(7, "eDP-1")));
        assert!(!outputs.apply(named(7, "eDP-1")));
        assert!(outputs.apply(named(9, "DP-1")));
        assert!(outputs.apply(named(9, "DP-2")));
        assert_eq!(outputs.names(), ["eDP-1", "DP-2"]);
        assert!(outputs.apply(Change::Removed { global: 7 }));
        assert!(!outputs.apply(Change::Removed { global: 7 }));
        assert_eq!(outputs.names(), ["DP-2"]);
    }
}
