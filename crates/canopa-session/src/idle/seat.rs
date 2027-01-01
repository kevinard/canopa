//! How long the seat is unused, through `ext-idle-notify-v1`, and the
//! displays' power, through `wlr-output-power-management-unstable-v1`.
//!
//! The compositor runs the timers and holds them while an application
//! inhibits idle, so nothing wakes this program in between.
use crate::event_queue::Client;
use anyhow::{Result, ensure};
use canopa_config::idle::Stage;
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    os::fd::OwnedFd,
    time::Duration,
};
use tokio::io::unix::AsyncFd;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{wl_output::WlOutput, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1,
    zwlr_output_power_v1::{Mode, ZwlrOutputPowerV1},
};

struct Wait {
    stage: Stage,
    unused: Duration,
    notification: ExtIdleNotificationV1,
    due: bool,
}

/// A stage became due, or stopped being due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub stage: Stage,
    pub due: bool,
}

#[derive(Default)]
struct State {
    notifier: Option<ExtIdleNotifierV1>,
    seat: Option<WlSeat>,
    power: Option<ZwlrOutputPowerManagerV1>,
    outputs: BTreeMap<u32, WlOutput>,
    waits: Vec<Wait>,
    events: VecDeque<Event>,
}

pub struct Seat(Client<State>);

impl Seat {
    pub fn connect() -> Result<Self> {
        let client = Client::connect(State::default())?;
        ensure!(
            client.state.notifier.is_some() && client.state.seat.is_some(),
            "the compositor does not say when the computer is unused (ext-idle-notify-v1)"
        );
        Ok(Self(client))
    }

    /// Readable when [`Self::dispatch`] has something to do.
    pub fn socket(&self) -> io::Result<AsyncFd<OwnedFd>> {
        self.0.socket()
    }

    /// Handle everything the compositor sent.
    pub fn dispatch(&mut self) -> Result<()> {
        self.0.dispatch()
    }

    /// The next change of a stage waited for.
    pub fn event(&mut self) -> Option<Event> {
        self.0.state.events.pop_front()
    }

    /// Wait for exactly these stages. One already waited for with the same
    /// time keeps its timer; the others start now.
    pub fn wait_for(&mut self, stages: &[(Stage, Duration)]) -> Result<()> {
        let handle = self.0.handle();
        let state = &mut self.0.state;
        state.forget(|wait| !stages.contains(&(wait.stage, wait.unused)));
        let (Some(notifier), Some(seat)) = (&state.notifier, &state.seat) else {
            return Ok(());
        };
        for &(stage, unused) in stages {
            if state.waits.iter().all(|wait| wait.stage != stage) {
                let timeout = unused.as_millis().try_into().unwrap_or(u32::MAX);
                state.waits.push(Wait {
                    stage,
                    unused,
                    notification: notifier.get_idle_notification(timeout, seat, &handle, ()),
                    due: false,
                });
            }
        }
        self.0.flush()
    }

    /// Start this stage's timer again with the next [`Self::wait_for`].
    pub fn restart(&mut self, stage: Stage) {
        self.0.state.forget(|wait| wait.stage == stage);
    }

    /// Turn every display on or off. `false` when the compositor has no
    /// standard way.
    pub fn set_displays(&self, on: bool) -> Result<bool> {
        let State { power, outputs, .. } = &self.0.state;
        let Some(power) = power else {
            return Ok(false);
        };
        for output in outputs.values() {
            let control = power.get_output_power(output, &self.0.handle(), ());
            control.set_mode(if on { Mode::On } else { Mode::Off });
            control.destroy();
        }
        self.0.flush()?;
        Ok(true)
    }
}

impl State {
    /// Stop these waits. A stage that was due no longer is.
    fn forget(&mut self, which: impl Fn(&Wait) -> bool) {
        for wait in self.waits.extract_if(.., |wait| which(wait)) {
            wait.notification.destroy();
            if wait.due {
                self.events.push_back(Event {
                    stage: wait.stage,
                    due: false,
                });
            }
        }
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for State {
    fn event(
        state: &mut Self,
        notification: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Events of a wait that is already gone are late.
        let Some(wait) = state
            .waits
            .iter_mut()
            .find(|wait| wait.notification == *notification)
        else {
            return;
        };
        wait.due = matches!(event, ext_idle_notification_v1::Event::Idled);
        state.events.push_back(Event {
            stage: wait.stage,
            due: wait.due,
        });
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                if interface == ExtIdleNotifierV1::interface().name {
                    state.notifier = Some(registry.bind(name, 1, handle, ()));
                } else if interface == ZwlrOutputPowerManagerV1::interface().name {
                    state.power = Some(registry.bind(name, 1, handle, ()));
                } else if interface == WlSeat::interface().name && state.seat.is_none() {
                    state.seat = Some(registry.bind(name, 1, handle, ()));
                } else if interface == WlOutput::interface().name {
                    let output = registry.bind(name, version.min(3), handle, ());
                    state.outputs.insert(name, output);
                }
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(output) = state.outputs.remove(&name)
                    && output.version() >= 3
                {
                    output.release();
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore ZwlrOutputPowerV1);
delegate_noop!(State: ExtIdleNotifierV1);
delegate_noop!(State: ZwlrOutputPowerManagerV1);
