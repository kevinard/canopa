//! `canopa-idle run`: lock the session, then turn the displays off, then
//! suspend, while nobody uses the computer.
//!
//! The delays are the `idle` block of `config.kdl`, followed as the file
//! changes. [`canopa_services::idle`] describes the bus interface that Settings
//! uses. The lock listener (`canopa-lock daemon`) does the locking and holds
//! every suspend until the screen is locked, so this program only runs with it.
mod seat;

use crate::{
    file_watch::{self, Observer},
    logind::{Holds, Target},
};
use anyhow::{Context, Result, bail, ensure};
use canopa_config::{
    Component, Document, Request,
    idle::{Delays, Idle, Stage},
};
use canopa_file::watch::Target as Watched;
use canopa_services::{
    ServiceState,
    idle::{PATH, SERVICE, State},
    upower,
};
use futures_util::StreamExt;
use seat::{Event, Seat};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    signal::unix::{SignalKind, signal},
    sync::{Notify, mpsc},
    time::Instant,
};
use zbus::fdo;

const DEADLINE: Duration = Duration::from_secs(5);

/// The block of the selected configuration, checked.
pub fn load(request: &Request) -> Result<(Idle, Document)> {
    let document = Document::load(request, Component::Idle, "")?;
    Ok((Idle::parse(document.selected())?, document))
}

/// Pause the running service, for some seconds or until [`resume`].
pub async fn pause(seconds: Option<u32>) -> Result<State> {
    let bus = canopa_services::bus::session().await?;
    canopa_services::idle::pause(&bus, seconds.unwrap_or(0)).await?;
    status().await
}

pub async fn resume() -> Result<State> {
    let bus = canopa_services::bus::session().await?;
    canopa_services::idle::resume(&bus).await?;
    status().await
}

pub async fn toggle() -> Result<State> {
    match status().await? {
        State::Paused => resume().await,
        State::Active | State::Inhibited => pause(None).await,
    }
}

/// What the running service reports.
pub async fn status() -> Result<State> {
    let bus = canopa_services::bus::session().await?;
    canopa_services::idle::read(&bus)
        .await
        .context("canopa-idle is not running")
}

/// Lock, then ask logind to suspend. Refuses while the screen is not locked.
pub async fn suspend(selected: Option<&str>) -> Result<()> {
    let target = crate::logind::selected(selected).await?;
    coordinated(&target, &crate::control::status().await?)?;
    lock_and_suspend(&target).await
}

/// The lock listener must serve this session and hold its suspends.
fn coordinated(target: &Target, status: &crate::control::Status) -> Result<()> {
    ensure!(
        status.session == target.id && status.sleep_coordinator,
        "{}",
        fl!("idle-coordinator-unavailable")
    );
    Ok(())
}

async fn lock_and_suspend(target: &Target) -> Result<()> {
    crate::control::ready(DEADLINE).await?;
    // The listener already owns a delay inhibitor and will handle PrepareForSleep.
    tokio::time::timeout(
        DEADLINE,
        crate::logind::manager(target)
            .await?
            .call::<_, _, ()>("Suspend", &(true,)),
    )
    .await
    .context(fl!("idle-suspend-timeout"))??;
    Ok(())
}

/// The stages to wait for, with the time without use each one needs. Locking
/// starts a new count, whether this program or the person locked.
fn stages(delays: Delays, holds: Holds, paused: bool) -> Vec<(Stage, Duration)> {
    if paused || holds.idle {
        return Vec::new();
    }
    let seconds = |seconds: u32| Duration::from_secs(seconds.into());
    if !holds.locked {
        return vec![(Stage::Lock, seconds(delays[Stage::Lock]))];
    }
    let displays_off = seconds(delays[Stage::DisplaysOff]);
    let suspend = displays_off + seconds(delays[Stage::Suspend]);
    std::iter::once((Stage::DisplaysOff, displays_off))
        .chain((!holds.sleep).then_some((Stage::Suspend, suspend)))
        .collect()
}

/// What keeps the idle actions off, shared with the bus interface.
#[derive(Clone, Copy, Default)]
struct Pause {
    paused: bool,
    /// When `paused` ends by itself.
    until: Option<Instant>,
    inhibited: bool,
}

impl Pause {
    fn state(self) -> State {
        match self {
            Self { paused: true, .. } => State::Paused,
            Self {
                inhibited: true, ..
            } => State::Inhibited,
            _ => State::Active,
        }
    }
}

#[derive(Clone, Default)]
struct Interface {
    pause: Arc<Mutex<Pause>>,
    changed: Arc<Notify>,
}

impl Interface {
    fn get(&self) -> Pause {
        *self.pause.lock().expect("no panic while held")
    }
    fn set(&self, paused: bool, until: Option<Instant>) {
        let mut pause = self.pause.lock().expect("no panic while held");
        pause.paused = paused;
        pause.until = until;
        self.changed.notify_one();
    }
}

#[zbus::interface(name = "org.canopa.Idle1")]
impl Interface {
    fn pause(&self, seconds: u32) {
        let until = Instant::now() + Duration::from_secs(seconds.into());
        self.set(true, (seconds > 0).then_some(until));
    }
    fn resume(&self) {
        self.set(false, None);
    }
    #[zbus(property)]
    fn state(&self) -> &'static str {
        self.get().state().name()
    }
}

/// Niri has no standard protocol for the displays' power, only its own.
async fn niri_displays(on: bool) -> Result<()> {
    let path = std::env::var_os("NIRI_SOCKET")
        .context("this compositor has no way to turn the displays off")?;
    let action = if on {
        "PowerOnMonitors"
    } else {
        "PowerOffMonitors"
    };
    tokio::time::timeout(DEADLINE, async {
        let mut socket = tokio::net::UnixStream::connect(path).await?;
        let request = serde_json::json!({ "Action": { action: {} } });
        socket.write_all(format!("{request}\n").as_bytes()).await?;
        socket.shutdown().await?;
        let mut reply = Vec::new();
        socket.take(4096).read_to_end(&mut reply).await?;
        ensure!(
            reply.starts_with(b"{\"Ok\""),
            "Niri refused: {}",
            String::from_utf8_lossy(&reply)
        );
        Ok(())
    })
    .await
    .context("Niri did not answer")?
}

async fn act(seat: &mut Seat, target: &Target, Event { stage, due }: Event) -> Result<()> {
    match (stage, due) {
        (Stage::DisplaysOff, due) => {
            if !seat.set_displays(!due)? {
                niri_displays(!due).await?;
            }
        }
        // A second count follows a lock that failed, and a wake-up that
        // nobody touched the computer for.
        (Stage::Lock, true) => {
            seat.restart(stage);
            crate::control::ready(DEADLINE).await?;
        }
        (Stage::Suspend, true) => {
            seat.restart(stage);
            lock_and_suspend(target).await?;
        }
        (Stage::Lock | Stage::Suspend, false) => {}
    }
    Ok(())
}

fn targets(request: &Request) -> Vec<Watched> {
    request
        .candidates(Component::Idle)
        .into_iter()
        .map(Watched::File)
        .collect()
}

/// Serve the session until its compositor or its lock listener goes away.
pub async fn run(request: Request, selected: Option<&str>) -> Result<()> {
    let target = crate::logind::selected(selected).await?;
    let (status, mut listener) = crate::control::watch().await?;
    coordinated(&target, &status)?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut seat = Seat::connect()?;
    let socket = seat.socket()?;
    let mut config = load(&request)
        .map(|(config, _)| config)
        .unwrap_or_else(|error| {
            eprintln!("canopa-idle: using the default delays: {error:#}");
            Idle::default()
        });

    let interface = Interface::default();
    let bus = zbus::connection::Builder::session()?
        .serve_at(PATH, interface.clone())?
        .build()
        .await?;
    bus.request_name_with_flags(SERVICE, fdo::RequestNameFlags::DoNotQueue.into())
        .await
        .context(fl!("idle-already-running"))?;
    let served = bus.object_server().interface::<_, Interface>(PATH).await?;

    let (changed, mut changes) = mpsc::unbounded_channel();
    let observer = Observer::start(targets(&request), move || {
        let _ = changed.send(());
    });
    let mut holds = Holds::default();
    let mut watched_holds = crate::logind::watch_holds(&target);
    let mut on_battery = false;
    let mut supply = upower::watch_on_battery(target.connection.clone());
    let mut told = State::default();
    crate::logind::notify_ready()?;
    loop {
        let pause = interface.get();
        let delays = if on_battery {
            config.battery
        } else {
            config.ac
        };
        seat.wait_for(&stages(delays, holds, pause.paused))?;
        if let Some(event) = seat.event() {
            if let Err(error) = act(&mut seat, &target, event).await {
                eprintln!("canopa-idle: {event:?}: {error:#}");
            }
            continue;
        }
        if pause.state() != told {
            told = pause.state();
            interface.state_changed(served.signal_emitter()).await?;
        }
        tokio::select! {
            _ = terminate.recv() => return Ok(()),
            _ = interrupt.recv() => return Ok(()),
            _ = listener.read_u8() => bail!(fl!("idle-coordinator-stopped")),
            ready = socket.readable() => {
                let mut ready = ready?;
                seat.dispatch()?;
                ready.clear_ready();
            }
            () = interface.changed.notified() => {}
            () = async {
                match pause.until {
                    Some(until) => tokio::time::sleep_until(until).await,
                    None => std::future::pending().await,
                }
            } => interface.set(false, None),
            // The last answer stands while the service is away.
            Some(ServiceState::Available(now)) = watched_holds.next() => {
                holds = now;
                interface.pause.lock().expect("no panic while held").inhibited = now.idle;
            }
            Some(ServiceState::Available(now)) = supply.next() => on_battery = now,
            Some(()) = changes.recv() => {
                let targets = targets(&request);
                let before = file_watch::snapshot(&targets);
                match load(&request) {
                    Ok((now, _)) => config = now,
                    Err(error) => eprintln!("canopa-idle: keeping the last delays: {error:#}"),
                }
                observer.admitted(targets, before);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locking_starts_a_new_count_and_holds_remove_stages() {
        let delays = Idle::default().ac;
        let of = |holds, paused| {
            stages(delays, holds, paused)
                .into_iter()
                .map(|(stage, unused)| (stage, unused.as_secs()))
                .collect::<Vec<_>>()
        };
        let open = Holds::default();
        let locked = Holds {
            locked: true,
            ..open
        };
        assert_eq!(of(open, false), [(Stage::Lock, 300)]);
        assert_eq!(
            of(locked, false),
            [(Stage::DisplaysOff, 60), (Stage::Suspend, 660)]
        );
        // A download that blocks suspend does not keep the displays on.
        let sleep = Holds {
            sleep: true,
            ..locked
        };
        assert_eq!(of(sleep, false), [(Stage::DisplaysOff, 60)]);
        assert_eq!(of(locked, true), []);
        assert_eq!(of(Holds { idle: true, ..open }, false), []);
    }
}
