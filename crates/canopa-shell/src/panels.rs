//! The panels the shell draws from its own data: Wi-Fi, Sound, Media,
//! Bluetooth, Power, Privacy and Notifications.
//!
//! Each panel is a task holding the [`Host`] end of a [`link`]. It publishes
//! content whenever its source changes, open or not, so a panel has something
//! to show on its first frame, and it does what the person asks. What
//! only an open panel needs (a scan, a pairing, an error) ends with it.
use canopa_panel_protocol::{PanelItem, PanelSection};
use canopa_services::{backlight::Backlight, power_profiles::PowerProfiles};
use futures_util::{FutureExt, future::BoxFuture};
use tokio::sync::watch;

mod audio;
mod bluetooth;
mod link;
mod media;
mod notifications;
mod power;
mod privacy;
mod wifi;

pub use link::{Frame, Host, Link, Published, link};

/// The names built-in panels open by.
pub const NAMES: [&str; 7] = [
    "wifi",
    "notifications",
    "audio",
    "media",
    "bluetooth",
    "power",
    "privacy",
];

/// What a source of the bar read last; `None` before its first reading.
type Reading<T> = watch::Sender<Option<T>>;

/// The readings of the bar's data sources that panels show too. The app sets
/// them; Wi-Fi, Sound and Notifications follow their services themselves.
#[derive(Default)]
pub struct Sources {
    pub media: Reading<crate::media::Snapshot>,
    pub privacy: Reading<Vec<crate::privacy::Use>>,
    pub bluetooth: Reading<canopa_services::bluetooth::Snapshot>,
    /// `Some(None)` without a backlight; the same for `profiles`.
    pub backlight: Reading<Option<Backlight>>,
    pub profiles: Reading<Option<PowerProfiles>>,
    /// Marks each change of the network's status.
    pub network: watch::Sender<()>,
}

impl Sources {
    /// The task behind the panel called `name`, for as long as its link
    /// lives; `None` for a name that is not a built-in panel's.
    pub fn run(&self, name: &str, host: Host) -> Option<BoxFuture<'static, ()>> {
        Some(match name {
            "wifi" => wifi::run(host, self.network.subscribe()).boxed(),
            "notifications" => notifications::run(host, None).boxed(),
            "audio" => audio::run(host, None).boxed(),
            "media" => media::run(host, self.media.subscribe()).boxed(),
            "bluetooth" => bluetooth::run(host, self.bluetooth.subscribe(), None).boxed(),
            "power" => power::run(
                host,
                self.backlight.subscribe(),
                self.profiles.subscribe(),
                None,
            )
            .boxed(),
            "privacy" => privacy::run(host, self.privacy.subscribe()).boxed(),
            _ => return None,
        })
    }
}

/// Wait for a source's first reading, but not for long: a service that is
/// missing still gets a panel that says so.
async fn first<T>(source: &mut watch::Receiver<Option<T>>) {
    const LIMIT: std::time::Duration = std::time::Duration::from_millis(1500);
    let _ = tokio::time::timeout(LIMIT, source.wait_for(Option::is_some)).await;
}

/// The system bus, or the one at `address`.
async fn system_bus(address: Option<&str>) -> Result<zbus::Connection, canopa_services::Error> {
    match address {
        Some(address) => Ok(zbus::connection::Builder::address(address)?.build().await?),
        None => canopa_services::bus::system().await,
    }
}

fn section(id: &str, title: &str, items: Vec<PanelItem>) -> PanelSection {
    PanelSection {
        id: id.into(),
        title: title.into(),
        icon: None,
        items,
        controls: Vec::new(),
    }
}

fn item(id: impl Into<String>, title: impl Into<String>) -> PanelItem {
    PanelItem {
        id: id.into(),
        title: title.into(),
        ..Default::default()
    }
}
