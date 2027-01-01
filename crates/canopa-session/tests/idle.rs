//! `canopa-idle` against a compositor, a logind and a lock listener that
//! record what it asks.
use canopa_services::{
    idle::{self, State},
    testing::{TestBus, upower::FakeUPower},
};
use std::{
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wayland_protocols::ext::idle_notify::v1::server::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
};
use wayland_protocols_wlr::output_power_management::v1::server::{
    zwlr_output_power_manager_v1::{self, ZwlrOutputPowerManagerV1},
    zwlr_output_power_v1::{self, Mode, ZwlrOutputPowerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource, WEnum,
    backend::ClientId,
    protocol::{wl_output::WlOutput, wl_seat::WlSeat},
};
use zbus::zvariant::OwnedObjectPath;

const SESSION: &str = "/org/freedesktop/login1/session/one";

/// What the service asked the compositor.
#[derive(Default)]
struct Asked {
    /// The timers it waits for, in seconds.
    waits: Vec<(u32, ExtIdleNotificationV1)>,
    displays_on: Option<bool>,
}

struct Compositor(Arc<Mutex<Asked>>);

struct Nobody;
impl wayland_server::backend::ClientData for Nobody {}

/// A global whose own requests do nothing here.
macro_rules! global {
    ($interface:ty) => {
        impl GlobalDispatch<$interface, ()> for Compositor {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                resource: New<$interface>,
                (): &(),
                init: &mut DataInit<'_, Self>,
            ) {
                init.init(resource, ());
            }
        }
    };
}
global!(WlOutput);
global!(WlSeat);
global!(ExtIdleNotifierV1);
global!(ZwlrOutputPowerManagerV1);

macro_rules! silent {
    ($interface:ty) => {
        impl Dispatch<$interface, ()> for Compositor {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$interface,
                _: <$interface as Resource>::Request,
                (): &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    };
}
silent!(WlOutput);
silent!(WlSeat);

impl Dispatch<ExtIdleNotifierV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtIdleNotifierV1,
        request: ext_idle_notifier_v1::Request,
        (): &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let ext_idle_notifier_v1::Request::GetIdleNotification { id, timeout, .. } = request {
            let notification = init.init(id, ());
            let mut asked = state.0.lock().unwrap();
            asked.waits.push((timeout / 1000, notification));
        }
    }
}
impl Dispatch<ExtIdleNotificationV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtIdleNotificationV1,
        _: ext_idle_notification_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    fn destroyed(state: &mut Self, _: ClientId, gone: &ExtIdleNotificationV1, (): &()) {
        let mut asked = state.0.lock().unwrap();
        asked.waits.retain(|(_, wait)| wait != gone);
    }
}
impl Dispatch<ZwlrOutputPowerManagerV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputPowerManagerV1,
        request: zwlr_output_power_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_output_power_manager_v1::Request::GetOutputPower { id, .. } = request {
            init.init(id, ());
        }
    }
}
impl Dispatch<ZwlrOutputPowerV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrOutputPowerV1,
        request: zwlr_output_power_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_output_power_v1::Request::SetMode {
            mode: WEnum::Value(mode),
        } = request
        {
            state.0.lock().unwrap().displays_on = Some(mode == Mode::On);
        }
    }
}

/// Serve a seat and a display at `socket` until the test process ends.
fn compositor(socket: &Path) -> Arc<Mutex<Asked>> {
    let asked = Arc::<Mutex<Asked>>::default();
    let mut state = Compositor(asked.clone());
    let listener = ListeningSocket::bind_absolute(socket.to_owned()).unwrap();
    std::thread::spawn(move || {
        let mut display = Display::<Compositor>::new().unwrap();
        let mut handle = display.handle();
        handle.create_global::<Compositor, WlSeat, _>(1, ());
        handle.create_global::<Compositor, WlOutput, _>(3, ());
        handle.create_global::<Compositor, ExtIdleNotifierV1, _>(1, ());
        handle.create_global::<Compositor, ZwlrOutputPowerManagerV1, _>(1, ());
        loop {
            if let Some(stream) = listener.accept().unwrap() {
                handle.insert_client(stream, Arc::new(Nobody)).unwrap();
            }
            display.dispatch_clients(&mut state).unwrap();
            display.flush_clients().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    asked
}

#[derive(Default)]
struct Manager {
    blocked: String,
    suspended: u32,
}

#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn get_session(&self, _id: &str) -> OwnedObjectPath {
        SESSION.try_into().unwrap()
    }
    fn suspend(&mut self, _interactive: bool) {
        self.suspended += 1;
    }
    #[zbus(property)]
    fn block_inhibited(&self) -> &str {
        &self.blocked
    }
}

struct Session {
    locked: bool,
}

#[zbus::interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn id(&self) -> &str {
        "one"
    }
    #[zbus(property)]
    fn user(&self) -> (u32, OwnedObjectPath) {
        // SAFETY: getuid has no preconditions.
        (unsafe { libc::getuid() }, SESSION.try_into().unwrap())
    }
    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "wayland"
    }
    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked
    }
}

#[derive(Clone)]
struct Logind(zbus::Connection);

impl Logind {
    const MANAGER: &str = "/org/freedesktop/login1";

    async fn serve(bus: &TestBus) -> Self {
        let connection = bus.connect().await;
        let server = connection.object_server();
        server.at(Self::MANAGER, Manager::default()).await.unwrap();
        server.at(SESSION, Session { locked: false }).await.unwrap();
        connection
            .request_name("org.freedesktop.login1")
            .await
            .unwrap();
        Self(connection)
    }
    async fn lock(&self, locked: bool) {
        let server = self.0.object_server();
        let session = server.interface::<_, Session>(SESSION).await.unwrap();
        let mut guard = session.get_mut().await;
        guard.locked = locked;
        guard
            .locked_hint_changed(session.signal_emitter())
            .await
            .unwrap();
    }
    async fn block(&self, what: &str) {
        let server = self.0.object_server();
        let manager = server.interface::<_, Manager>(Self::MANAGER).await.unwrap();
        let mut guard = manager.get_mut().await;
        guard.blocked = what.into();
        guard
            .block_inhibited_changed(manager.signal_emitter())
            .await
            .unwrap();
    }
    async fn suspended(&self) -> u32 {
        let server = self.0.object_server();
        let manager = server.interface::<_, Manager>(Self::MANAGER).await.unwrap();
        manager.get().await.suspended
    }
}

/// Answer as `canopa-lock daemon` does; every request to lock succeeds.
async fn lock_listener(runtime: &Path, display: &str, logind: Logind) {
    let key = canopa_config::fingerprint(display);
    let path = runtime.join(format!("canopa-lock-control-{}.sock", &key[..16]));
    let socket = tokio::net::UnixListener::bind(path).unwrap();
    let mut watchers = Vec::new();
    loop {
        let (mut stream, _) = socket.accept().await.unwrap();
        match stream.read_u8().await.unwrap() {
            b'R' => {
                logind.lock(true).await;
                stream.write_all(b"R").await.unwrap();
            }
            _ => {
                let status = serde_json::json!({
                    "version": 1, "session": "one", "ready": false, "pid": null,
                    "generation": 0, "sleep_coordinator": true, "preparing_for_sleep": false,
                });
                let answer = format!("S{status}\n");
                stream.write_all(answer.as_bytes()).await.unwrap();
                watchers.push(stream);
            }
        }
    }
}

/// The running service, killed on drop.
struct Service(Child);
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn until(what: &str, mut reached: impl AsyncFnMut() -> bool) {
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !reached().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "{what}");
}

#[tokio::test]
async fn the_session_locks_then_darkens_then_suspends_unless_something_holds_it() {
    let root = tempfile::tempdir().unwrap();
    std::fs::set_permissions(root.path(), PermissionsExt::from_mode(0o700)).unwrap();
    let display = root.path().join("wayland");
    let asked = compositor(&display);
    let bus = TestBus::new();
    let client = bus.connect().await;
    let logind = Logind::serve(&bus).await;
    // On battery, so the other plan applies.
    let _upower = FakeUPower::serve(&bus).await;
    let listener = tokio::spawn({
        let (runtime, logind) = (root.path().to_owned(), logind.clone());
        let display = display.to_str().unwrap().to_owned();
        async move { lock_listener(&runtime, &display, logind).await }
    });
    let waits = async |what: &str, expected: &[u32]| {
        let mut last = Vec::new();
        until(&format!("{what}: {expected:?}"), async || {
            last = (asked.lock().unwrap().waits.iter())
                .map(|(seconds, _)| *seconds)
                .collect::<Vec<_>>();
            last.sort_unstable();
            last == expected
        })
        .await;
    };
    let fire = |seconds: u32, due: bool| {
        let asked = asked.lock().unwrap();
        let (_, wait) = asked.waits.iter().find(|wait| wait.0 == seconds).unwrap();
        if due { wait.idled() } else { wait.resumed() }
    };
    let displays = async |on: bool| {
        until(&format!("displays on: {on}"), async || {
            asked.lock().unwrap().displays_on == Some(on)
        })
        .await;
    };

    // The listener binds its socket first, as canopa-lock.service is ready first.
    tokio::task::yield_now().await;
    let mut service = Service(
        Command::new(assert_cmd::cargo::cargo_bin!("canopa-idle"))
            .args(["--session", "one", "run"])
            .env("WAYLAND_DISPLAY", &display)
            .env("XDG_RUNTIME_DIR", root.path())
            .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
            .env("DBUS_SYSTEM_BUS_ADDRESS", &bus.address)
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env_remove("NIRI_SOCKET")
            .env_remove("NOTIFY_SOCKET")
            .spawn()
            .unwrap(),
    );
    waits("only the lock while unlocked", &[120]).await;
    fire(120, true);
    waits("the rest once locked", &[30, 330]).await;

    fire(30, true);
    displays(false).await;
    fire(30, false);
    displays(true).await;

    logind.block("handle-lid-switch:sleep").await;
    waits("a program blocks suspend", &[30]).await;
    logind.block("idle").await;
    waits("a program blocks idle", &[]).await;
    until("inhibited", async || {
        idle::read(&client).await == Ok(State::Inhibited)
    })
    .await;
    logind.block("").await;
    waits("nothing blocks", &[30, 330]).await;

    // Nothing touched since the displays turned off: pausing lights them.
    fire(30, true);
    displays(false).await;
    idle::pause(&client, 0).await.unwrap();
    assert_eq!(idle::read(&client).await, Ok(State::Paused));
    waits("paused", &[]).await;
    displays(true).await;
    idle::pause(&client, 1).await.unwrap();
    waits("the pause ended", &[30, 330]).await;
    assert_eq!(idle::read(&client).await, Ok(State::Active));

    fire(330, true);
    until("one suspend", async || logind.suspended().await == 1).await;
    waits("a new count after a wake-up", &[30, 330]).await;

    // The delays follow the file; a mistake there keeps the last ones.
    let config = root.path().join("config/canopa/config.kdl");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let write = |block: &str| {
        std::fs::write(&config, format!("schema-version 1\nidle {{ {block} }}\n")).unwrap()
    };
    write("battery { displays-off 15; }");
    waits("the saved delay", &[15, 315]).await;
    write("battery { displays-off 1; }");
    logind.lock(false).await;
    waits("unlocked", &[120]).await;

    // Without its lock listener the service must not go on.
    listener.abort();
    until("the service ends", async || {
        service.0.try_wait().unwrap().is_some()
    })
    .await;
    assert!(!service.0.wait().unwrap().success());
}
