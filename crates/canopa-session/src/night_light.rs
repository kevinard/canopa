//! `canopa-night-light run`: warmer displays by schedule or by hand.
//!
//! The schedule and temperature are the `night-light` block of `config.kdl`,
//! followed as the file changes. [`canopa_services::night_light`] describes the
//! bus interface that Quick settings and Settings use. The person's switch and
//! the place used for sunset are kept in `night-light.json`, so a restart
//! changes nothing.
mod gamma;
mod schedule;

use crate::file_watch::{self, Observer};
use anyhow::{Context, Result};
use canopa_config::{
    Component, Document, Request,
    night_light::{NightLight, Schedule, TEMPERATURES},
};
use canopa_file::watch::Target;
use canopa_services::{
    bus::DEADLINE,
    geoclue::{self, Place},
    night_light::{INTERFACE, NightLight as Status, PATH, SERVICE},
    zones,
};
use gamma::{Displays, NEUTRAL};
use schedule::Switch;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{Interest, unix::AsyncFd},
    sync::{mpsc, oneshot},
    time::Instant,
};
use zbus::{fdo, zvariant::Value};

/// How fast the colors follow the person, and how slowly the schedule.
const QUICK: Duration = Duration::from_millis(600);
const SLOW: Duration = Duration::from_secs(60);
/// How long a previewed temperature stays after the last one.
const PREVIEW: Duration = Duration::from_secs(3);
/// The longest wait before the schedule is read again.
const REREAD: i64 = 6 * 3600;
const LOCALTIME: &str = "/etc/localtime";
/// GeoClue's agent shows this application's name.
const SETTINGS: &str = "org.canopa.Settings";

/// The block of the selected configuration, checked.
pub fn load(request: &Request) -> Result<(NightLight, Document)> {
    let document = Document::load(request, Component::NightLight, "")?;
    Ok((NightLight::parse(document.selected())?, document))
}

/// Set Night light on or off in the running service, or the other way around.
pub async fn switch(active: Option<bool>) -> Result<Status> {
    use canopa_services::night_light;
    let bus = canopa_services::bus::session().await?;
    let status = night_light::read(&bus)
        .await
        .context("canopa-night-light is not running")?;
    night_light::set_active(&bus, active.unwrap_or(!status.active)).await?;
    Ok(night_light::read(&bus).await?)
}

/// What the running service reports.
pub async fn status() -> Result<Status> {
    let bus = canopa_services::bus::session().await?;
    canopa_services::night_light::read(&bus)
        .await
        .context("canopa-night-light is not running")
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    switch: Option<Switch>,
    home: Option<Home>,
}

/// Where the computer is, to a tenth of a degree, while it keeps this time zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Home {
    latitude: f64,
    longitude: f64,
    zone: String,
}

impl Saved {
    fn path() -> Option<PathBuf> {
        crate::wallpaper_state::Saved::path().map(|path| path.with_file_name("night-light.json"))
    }
    fn load(path: &Path) -> Self {
        canopa_file::private_state::read(path, 4096)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
}

/// The IANA name of the local time zone.
fn zone() -> Option<String> {
    let name = match std::env::var("TZ") {
        Ok(zone) if !zone.is_empty() => zone.trim_start_matches(':').to_owned(),
        _ => std::fs::read_link(LOCALTIME).ok()?.to_str()?.to_owned(),
    };
    Some(
        name.split_once("zoneinfo/")
            .map_or(name.as_str(), |(_, zone)| zone)
            .to_owned(),
    )
}

/// The place that decides when the sun sets: the one GeoClue gave in this time
/// zone, else the zone's principal city.
fn place(saved: &Saved, zone: &str) -> Option<Place> {
    if let Some(home) = saved.home.as_ref().filter(|home| home.zone == zone) {
        return Some(Place {
            latitude: home.latitude,
            longitude: home.longitude,
            accuracy: 0.0,
        });
    }
    [zones::COUNTRY_TABLE, zones::TABLE]
        .into_iter()
        .filter_map(|table| std::fs::read_to_string(table).ok())
        .find_map(|table| zones::city(&table, zone))
}

async fn locate(zone: String) -> Option<Home> {
    let system = canopa_services::bus::system().await.ok()?;
    if !geoclue::available(&system).await {
        return None;
    }
    let place = geoclue::locate(&system, SETTINGS).await.ok()?;
    let rounded = |degrees: f64| (degrees * 10.0).round() / 10.0;
    Some(Home {
        latitude: rounded(place.latitude),
        longitude: rounded(place.longitude),
        zone,
    })
}

enum Command {
    SetActive(bool, oneshot::Sender<fdo::Result<()>>),
    Preview(u16, oneshot::Sender<fdo::Result<()>>),
}

struct Interface {
    commands: mpsc::UnboundedSender<Command>,
    status: Arc<Mutex<Status>>,
}

impl Interface {
    fn status(&self) -> Status {
        *self.status.lock().expect("no panic while held")
    }
    async fn ask(
        &self,
        command: impl FnOnce(oneshot::Sender<fdo::Result<()>>) -> Command,
    ) -> fdo::Result<()> {
        let (reply, answer) = oneshot::channel();
        let _ = self.commands.send(command(reply));
        answer
            .await
            .unwrap_or_else(|_| Err(fdo::Error::Failed("Night light is stopping".into())))
    }
}

#[zbus::interface(name = "org.canopa.NightLight1")]
impl Interface {
    async fn set_active(&self, active: bool) -> fdo::Result<()> {
        self.ask(|reply| Command::SetActive(active, reply)).await
    }
    async fn preview(&self, kelvin: u32) -> fdo::Result<()> {
        let kelvin = u16::try_from(kelvin)
            .ok()
            .filter(|kelvin| TEMPERATURES.contains(kelvin))
            .ok_or_else(|| fdo::Error::InvalidArgs("no such color temperature".into()))?;
        self.ask(|reply| Command::Preview(kelvin, reply)).await
    }
    #[zbus(property)]
    fn supported(&self) -> bool {
        self.status().supported
    }
    #[zbus(property)]
    fn active(&self) -> bool {
        self.status().active
    }
    #[zbus(property)]
    fn until(&self) -> i64 {
        self.status().until.unwrap_or_default()
    }
    #[zbus(property)]
    fn start(&self) -> i64 {
        self.status().period.unwrap_or_default().0
    }
    #[zbus(property)]
    fn end(&self) -> i64 {
        self.status().period.unwrap_or_default().1
    }
}

/// The colors on their way from one temperature to another.
struct Fade {
    from: f64,
    to: u16,
    start: Instant,
    length: Duration,
}

impl Fade {
    fn at(&self, now: Instant) -> u16 {
        let passed = now.saturating_duration_since(self.start).as_secs_f64();
        let share = (passed / self.length.as_secs_f64()).min(1.0);
        (self.from + (f64::from(self.to) - self.from) * share).round() as u16
    }
    /// The next step, while there is one.
    fn step(&self, now: Instant) -> Option<Instant> {
        let step = (self.length / 120).max(Duration::from_millis(30));
        (now < self.start + self.length).then(|| now + step)
    }
}

struct Service {
    request: Request,
    config: NightLight,
    displays: Displays,
    path: Option<PathBuf>,
    saved: Saved,
    status: Arc<Mutex<Status>>,
    fade: Fade,
    preview: Option<(u16, Instant)>,
    /// Fires when the schedule changes something.
    alarm: AsyncFd<OwnedFd>,
}

fn alarm(seconds: i64) -> std::io::Result<AsyncFd<OwnedFd>> {
    let timer = canopa_file::wall_clock::timer(seconds.saturating_mul(1000))?;
    // SAFETY: the OwnedFd keeps the timer open until the AsyncFd is dropped.
    unsafe { AsyncFd::register_with_interest(timer, Interest::READABLE) }.map_err(Into::into)
}

impl Service {
    fn save(&self) {
        if let Some(path) = &self.path
            && let Err(error) = serde_json::to_vec(&self.saved)
                .map_err(Into::into)
                .and_then(|bytes| canopa_file::private_state::write(path, &bytes))
        {
            eprintln!("canopa-night-light: the state was not saved: {error}");
        }
    }

    fn period(&self) -> Option<schedule::Period> {
        let place = (self.config.schedule == Schedule::Sunset)
            .then(|| place(&self.saved, &zone()?))
            .flatten();
        schedule::period(&self.config, place, &chrono::Local::now())
    }

    /// Work out what applies now and start toward it. `soon` reads the clock
    /// again in two seconds, when the time zone may have changed.
    fn update(&mut self, length: Duration, soon: bool) -> Result<Status> {
        let now = chrono::Utc::now().timestamp();
        let switch = self.saved.switch;
        let state = schedule::now(self.period(), &mut self.saved.switch, now);
        if self.saved.switch != switch {
            self.save();
        }
        let wait = if soon { 2 } else { REREAD };
        self.alarm = alarm(state.change.unwrap_or(i64::MAX).min(now + wait))?;
        let status = Status {
            supported: self.displays.supported(),
            active: state.active && self.displays.supported(),
            until: state.until,
            period: state.period,
        };
        *self.status.lock().expect("no panic while held") = status;
        self.aim(length);
        Ok(status)
    }

    /// Fade toward the previewed or the current temperature.
    fn aim(&mut self, length: Duration) {
        let active = self.status.lock().expect("no panic while held").active;
        let to = match self.preview {
            Some((kelvin, _)) => kelvin,
            None if active => self.config.temperature,
            None => NEUTRAL,
        };
        let now = Instant::now();
        if self.fade.to != to {
            self.fade = Fade {
                from: f64::from(self.fade.at(now)),
                to,
                start: now,
                length,
            };
        }
    }

    /// Show the current step and say when the next one is due.
    fn step(&mut self) -> Result<Option<Instant>> {
        let now = Instant::now();
        if self.preview.is_some_and(|(_, end)| end <= now) {
            self.preview = None;
            self.aim(QUICK);
        }
        let kelvin = self.fade.at(now);
        self.displays.set((kelvin != NEUTRAL).then_some(kelvin))?;
        Ok(self
            .fade
            .step(now)
            .or_else(|| self.preview.map(|(_, end)| end)))
    }

    fn command(&mut self, command: Command) -> Result<()> {
        let supported = self.displays.supported();
        let refused = || {
            Err(fdo::Error::NotSupported(
                "no display lets a program change its colors".into(),
            ))
        };
        match command {
            Command::SetActive(active, reply) => {
                if supported {
                    let now = chrono::Utc::now().timestamp();
                    self.saved.switch = schedule::switch(self.period(), active, now);
                    self.save();
                    self.preview = None;
                    self.update(QUICK, false)?;
                }
                let _ = reply.send(if supported { Ok(()) } else { refused() });
            }
            Command::Preview(kelvin, reply) => {
                if supported {
                    self.preview = Some((kelvin, Instant::now() + PREVIEW));
                    self.aim(Duration::from_millis(100));
                }
                let _ = reply.send(if supported { Ok(()) } else { refused() });
            }
        }
        Ok(())
    }

    /// Read the configuration again. An invalid one keeps the last.
    fn reload(&mut self, observer: &Observer) -> Result<()> {
        let targets = targets(&self.request);
        let before = file_watch::snapshot(&targets);
        match load(&self.request) {
            Ok((config, _)) => {
                let schedule = |config: &NightLight| (config.schedule, config.from, config.to);
                if schedule(&config) != schedule(&self.config) {
                    // The switch held against the schedule that is gone.
                    self.saved.switch = None;
                    self.save();
                }
                self.config = config;
            }
            Err(error) => eprintln!("canopa-night-light: keeping the last settings: {error:#}"),
        }
        observer.admitted(targets, before);
        self.displays.retry()?;
        self.update(QUICK, true)?;
        Ok(())
    }
}

fn targets(request: &Request) -> Vec<Target> {
    request
        .candidates(Component::NightLight)
        .into_iter()
        .chain([PathBuf::from(LOCALTIME)])
        .map(Target::File)
        .collect()
}

/// Serve the session until its compositor goes away.
pub async fn run(request: Request) -> Result<()> {
    let config = load(&request)
        .map(|(config, _)| config)
        .unwrap_or_else(|error| {
            eprintln!("canopa-night-light: using the default settings: {error:#}");
            NightLight::default()
        });
    let displays = Displays::connect()?;
    // SAFETY: the OwnedFd keeps the connection's descriptor open.
    let socket =
        unsafe { AsyncFd::register_with_interest(displays.descriptor()?, Interest::READABLE) }?;
    let path = Saved::path();
    let status = Arc::new(Mutex::new(Status::default()));
    let mut service = Service {
        saved: path.as_deref().map(Saved::load).unwrap_or_default(),
        request,
        config,
        displays,
        path,
        status: status.clone(),
        fade: Fade {
            from: NEUTRAL.into(),
            to: NEUTRAL,
            start: Instant::now(),
            length: QUICK,
        },
        preview: None,
        alarm: alarm(i64::MAX / 1000)?,
    };
    service.update(QUICK, false)?;

    let (commands, mut requests) = mpsc::unbounded_channel();
    let interface = Interface { commands, status };
    let bus = zbus::connection::Builder::session()?
        .serve_at(PATH, interface)?
        .build()
        .await?;
    bus.request_name_with_flags(SERVICE, fdo::RequestNameFlags::DoNotQueue.into())
        .await
        .context("another Night light service is running")?;
    let emitter = zbus::object_server::SignalEmitter::new(&bus, PATH)?;

    let (changed, mut changes) = mpsc::unbounded_channel();
    let observer = Observer::start(targets(&service.request), move || {
        let _ = changed.send(());
    });
    // The zone a location was asked for, so a refusal is not asked again.
    let mut asked: Option<String> = None;
    let mut location = tokio::task::JoinSet::new();
    let mut told = Status::default();
    loop {
        if service.config.schedule == Schedule::Sunset
            && let Some(zone) = zone()
            && asked.as_ref() != Some(&zone)
        {
            if service.saved.home.as_ref().map(|home| &home.zone) != Some(&zone) {
                location.abort_all();
                location.spawn(locate(zone.clone()));
            }
            asked = Some(zone);
        }
        let next = service.step()?;
        let status = *service.status.lock().expect("no panic while held");
        if status != told {
            told = status;
            tokio::time::timeout(DEADLINE, announce(&emitter, status)).await??;
        }
        tokio::select! {
            ready = socket.readable() => {
                let mut ready = ready?;
                service.displays.dispatch()?;
                ready.clear_ready();
                if service.displays.supported() != status.supported {
                    service.update(QUICK, false)?;
                }
            }
            Some(command) = requests.recv() => service.command(command)?,
            Some(()) = changes.recv() => service.reload(&observer)?,
            Some(Ok(Some(home))) = location.join_next() => {
                service.saved.home = Some(home);
                service.save();
                service.update(QUICK, false)?;
            }
            ready = service.alarm.readable() => {
                drop(ready?);
                service.displays.retry()?;
                service.update(SLOW, false)?;
            }
            () = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
    }
}

async fn announce(emitter: &zbus::object_server::SignalEmitter<'_>, status: Status) -> Result<()> {
    let (start, end) = status.period.unwrap_or_default();
    let changed = HashMap::from([
        ("Supported", Value::from(status.supported)),
        ("Active", status.active.into()),
        ("Until", status.until.unwrap_or_default().into()),
        ("Start", start.into()),
        ("End", end.into()),
    ]);
    fdo::Properties::properties_changed(
        emitter,
        zbus::names::InterfaceName::try_from(INTERFACE)?,
        changed,
        std::borrow::Cow::Borrowed(&[]),
    )
    .await?;
    Ok(())
}
