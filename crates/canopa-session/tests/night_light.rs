//! `canopa-night-light` against a compositor that records color ramps.
use canopa_services::{
    night_light::{self, NightLight},
    testing::TestBus,
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    process::{Child, Command},
    sync::{Arc, Mutex},
    time::Duration,
};
use wayland_protocols_wlr::gamma_control::v1::server::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    backend::ClientId, protocol::wl_output,
};

const SIZE: u32 = 256;

/// The highest blue of the only display: `None` with its own colors.
type Blue = Arc<Mutex<Option<u16>>>;

struct Compositor {
    blue: Blue,
    /// The display has no color ramp.
    refuse: bool,
}

struct Nobody;
impl wayland_server::backend::ClientData for Nobody {}

impl GlobalDispatch<wl_output::WlOutput, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<wl_output::WlOutput>,
        (): &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(resource, ());
    }
}
impl Dispatch<wl_output::WlOutput, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &wl_output::WlOutput,
        _: wl_output::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
impl GlobalDispatch<ZwlrGammaControlManagerV1, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrGammaControlManagerV1>,
        (): &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(resource, ());
    }
}
impl Dispatch<ZwlrGammaControlManagerV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrGammaControlManagerV1,
        request: zwlr_gamma_control_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, .. } = request {
            let control = init.init(id, ());
            if state.refuse {
                control.failed();
            } else {
                control.gamma_size(SIZE);
            }
        }
    }
}
impl Dispatch<ZwlrGammaControlV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrGammaControlV1,
        request: zwlr_gamma_control_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_gamma_control_v1::Request::SetGamma { fd } = request {
            let mut ramps = Vec::new();
            File::from(fd).read_to_end(&mut ramps).unwrap();
            assert_eq!(ramps.len(), 3 * 2 * SIZE as usize);
            let last = ramps.last_chunk().unwrap();
            *state.blue.lock().unwrap() = Some(u16::from_ne_bytes(*last));
        }
    }
    fn destroyed(state: &mut Self, _: ClientId, _: &ZwlrGammaControlV1, (): &()) {
        *state.blue.lock().unwrap() = None;
    }
}

/// Serve a display at `socket` until the test process ends.
fn compositor(socket: &Path, refuse: bool) -> Blue {
    let blue = Blue::default();
    let mut state = Compositor {
        blue: blue.clone(),
        refuse,
    };
    let listener = ListeningSocket::bind_absolute(socket.to_owned()).unwrap();
    std::thread::spawn(move || {
        let mut display = Display::<Compositor>::new().unwrap();
        let mut handle = display.handle();
        handle.create_global::<Compositor, wl_output::WlOutput, _>(3, ());
        handle.create_global::<Compositor, ZwlrGammaControlManagerV1, _>(1, ());
        loop {
            if let Some(stream) = listener.accept().unwrap() {
                handle.insert_client(stream, Arc::new(Nobody)).unwrap();
            }
            display.dispatch_clients(&mut state).unwrap();
            display.flush_clients().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    blue
}

/// The running service, killed on drop.
struct Service(Child);
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(root: &Path, bus: &TestBus) -> Service {
    let child = Command::new(assert_cmd::cargo::cargo_bin!("canopa-night-light"))
        .arg("run")
        .env("WAYLAND_DISPLAY", root.join("wayland"))
        .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent")
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("TZ", "Europe/Paris")
        .spawn()
        .unwrap();
    Service(child)
}

async fn until(client: &zbus::Connection, what: &str, reached: impl Fn(NightLight) -> bool) {
    let mut last = None;
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            last = night_light::read(client).await.ok();
            if last.is_some_and(&reached) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "{what}: {last:?}");
}

#[tokio::test]
async fn night_light_follows_its_switch_the_configuration_and_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let blue = compositor(&root.path().join("wayland"), false);
    let bus = TestBus::new();
    let client = bus.connect().await;
    let config = root.path().join("config/canopa/config.kdl");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let write = |block: &str| {
        std::fs::write(
            &config,
            format!("schema-version 1\nnight-light {{\n{block}\n}}\n"),
        )
        .unwrap()
    };
    let shows = async |what: &str, share: Option<std::ops::Range<f64>>| {
        let reached = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let blue = *blue.lock().unwrap();
                match (&share, blue) {
                    (None, None) => return,
                    (Some(share), Some(blue))
                        if share.contains(&(f64::from(blue) / f64::from(u16::MAX))) =>
                    {
                        return;
                    }
                    _ => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
        })
        .await;
        assert!(reached.is_ok(), "{what}: {:?}", blue.lock().unwrap());
    };
    write("temperature 3500");

    let service = start(root.path(), &bus);
    until(&client, "off without a schedule", |state| {
        state.supported && !state.active && state.period.is_none()
    })
    .await;
    night_light::set_active(&client, true).await.unwrap();
    until(&client, "on by hand", |state| {
        state.active && state.until.is_none()
    })
    .await;
    shows("3500 K", Some(0.50..0.60)).await;

    // A restart gives the display its colors back, then keeps the choice.
    drop(service);
    shows("no service", None).await;
    let _service = start(root.path(), &bus);
    until(&client, "still on", |state| state.active).await;
    shows("3500 K again", Some(0.50..0.60)).await;

    // The temperature follows the file; a mistake there keeps the last one.
    write("temperature 2000");
    shows("2000 K", Some(0.0..0.10)).await;
    write("temperature 9000");
    night_light::preview(&client, 5000).await.unwrap();
    shows("5000 K, previewed", Some(0.75..0.90)).await;
    shows("2000 K again", Some(0.0..0.10)).await;
    assert!(night_light::preview(&client, 9000).await.is_err());

    // A new schedule replaces the choice made by hand.
    write("schedule \"sunset\"");
    until(&client, "sunset in Paris", |state| {
        let hours = state.period.map(|(start, end)| (end - start) / 3600);
        hours.is_some_and(|hours| (7..=16).contains(&hours))
    })
    .await;
    write("schedule \"times\"\nfrom \"00:00\"\nto \"23:59\"");
    // After sunset it was on already: wait for the new schedule itself.
    until(&client, "on by the clock", |state| {
        let hours = state.period.map(|(start, end)| (end - start) / 3600);
        state.active && hours == Some(23)
    })
    .await;
    night_light::set_active(&client, false).await.unwrap();
    until(&client, "off until the schedule changes", |state| {
        !state.active && state.period.is_some()
    })
    .await;
    shows("its own colors", None).await;
}

#[tokio::test]
async fn a_display_without_a_color_ramp_leaves_night_light_unsupported() {
    let root = tempfile::tempdir().unwrap();
    let _blue = compositor(&root.path().join("wayland"), true);
    let bus = TestBus::new();
    let client = bus.connect().await;
    let _service = start(root.path(), &bus);
    until(&client, "the service", |_| true).await;
    let state = night_light::read(&client).await.unwrap();
    assert!(!state.supported && !state.active);
    assert!(night_light::set_active(&client, true).await.is_err());
}
