//! Decides when a daemon that lost its banner renderer should restart (ADR 0058).
use canopa_notify::Daemon;
use std::time::Duration;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry::WlRegistry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

const DISPLAY_POLL: Duration = Duration::from_secs(1);

/// Resolves once the renderer has stopped and a new daemon could draw banners.
/// Until then this daemon keeps receiving notifications.
pub(crate) async fn restart_needed(daemon: &Daemon) {
    daemon.banner_renderer_stopped().await;
    eprintln!("level=error component=presentation event=renderer_stopped");
    // A compositor that stops answering blocks this thread, not the daemon.
    while !tokio::task::spawn_blocking(display_available)
        .await
        .unwrap_or(false)
    {
        tokio::time::sleep(DISPLAY_POLL).await;
    }
}

/// Startup needs an output for its first frame, not only a compositor.
fn display_available() -> bool {
    struct Globals;
    impl Dispatch<WlRegistry, GlobalListContents> for Globals {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    Connection::connect_to_env()
        .ok()
        .and_then(|connection| registry_queue_init::<Globals>(&connection).ok())
        .is_some_and(|(globals, _)| {
            globals.contents().with_list(|list| {
                list.iter()
                    .any(|global| global.interface == WlOutput::interface().name)
            })
        })
}
