//! Serves a fake network stack on a private bus and a fake rfkill device, so
//! native harnesses can show the Network page and the Wi-Fi panel without
//! touching real hardware or radios. It serves until SIGTERM or SIGINT, then
//! stops its private bus and removes its files.
//!
//! The stack is NetworkManager's demo home
//! (`testing::network::FakeNetworkManager::serve_demo`), or iwd's with
//! systemd-networkd's (`FakeIwd::serve_demo`, `FakeNetworkd::serve_demo`) when
//! the first argument is `iwd`.
//!
//! It prints two lines: the bus address, for `DBUS_SYSTEM_BUS_ADDRESS`, then
//! the fake rfkill socket (one Wi-Fi and one Bluetooth radio, unblocked), for
//! `CANOPA_RFKILL_DEVICE`. Give both variables to the Shell and Settings. As
//! on a real system, soft-blocking the Wi-Fi radio switches the daemon's Wi-Fi
//! off, and unblocking it switches Wi-Fi back on.
//!
//! ```sh
//! bash scripts/cargo.sh run -p canopa-services --features test-support --example network-fixture [iwd]
//! ```
use canopa_services::network::set_wifi_enabled;
use canopa_services::testing::{
    TestBus,
    iwd::{FakeIwd, FakeNetworkd},
    network::FakeNetworkManager,
    rfkill::FakeRfkill,
};
use std::io::Write;
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() {
    let bus = TestBus::new();
    let iwd = std::env::args().nth(1).as_deref() == Some("iwd");
    // Each fake serves until the process ends.
    let _services = if iwd {
        let (iwd, networkd) = (
            FakeIwd::serve_demo(&bus).await,
            FakeNetworkd::serve_demo(&bus).await,
        );
        vec![iwd.connection, networkd.connection]
    } else {
        vec![FakeNetworkManager::serve_demo(&bus).await.connection]
    };
    let rfkill = FakeRfkill::serve_demo();
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{}\n{}", bus.address, rfkill.path.display()).unwrap();
    stdout.flush().unwrap();
    let client = bus.connect().await;
    let mut terminate = signal(SignalKind::terminate()).unwrap();
    // NetworkManager and iwd follow the kernel's Wi-Fi block; so do the fakes.
    let mut wifi_blocked = false;
    let mut ticks = tokio::time::interval(std::time::Duration::from_millis(100));
    loop {
        tokio::select! {
            _ = terminate.recv() => break,
            _ = tokio::signal::ctrl_c() => break,
            _ = ticks.tick() => {
                // The demo's first radio is Wi-Fi.
                let blocked = rfkill.soft_blocks()[0];
                if blocked != wifi_blocked {
                    wifi_blocked = blocked;
                    let _ = set_wifi_enabled(&client, !blocked).await;
                }
            }
        }
    }
}
