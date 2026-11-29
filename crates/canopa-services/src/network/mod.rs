//! Network status and Wi-Fi control.
//!
//! - [`bundle`] decides which daemons own status and Wi-Fi control: a unique
//!   NetworkManager owner supplies both; otherwise systemd-networkd may supply
//!   status and iwd may supply control.
//! - [`status`] observes connectivity, the connection label, the wired link
//!   and the Wi-Fi radio and network from that owner (on networkd, with iwd).
//!   [`set_wifi_enabled`] switches the Wi-Fi radio on either stack.
//! - [`wifi`] scans and connects through NetworkManager or iwd.
//! - [`iwd`] reads and changes iwd's devices, networks and saved networks for
//!   a settings page; [`networkd`] reads systemd-networkd's links.
//! - [`manager`] reads and changes NetworkManager's devices and saved
//!   connections for a settings page; [`profiles`] builds new ones (Wi-Fi
//!   with WPA-Enterprise, hotspots, WireGuard); [`secret_agent`] answers
//!   NetworkManager's secret questions without storing anything.
//! - [`signal_bars`], [`channel`] and [`wifi_qr_payload`] present Wi-Fi
//!   networks the same way in every caller.
//!
//! ```no_run
//! use canopa_services::{ServiceState, network::status};
//! use futures_util::StreamExt;
//! # async fn page() -> Result<(), canopa_services::Error> {
//! let system = canopa_services::bus::system().await?;
//! let mut states = status::watch(system);
//! while let Some(state) = states.next().await {
//!     match state {
//!         ServiceState::Available(status) => println!("{:?} {:?}", status.connectivity, status.label),
//!         ServiceState::Unavailable => println!("No network service"),
//!     }
//! }
//! # Ok(()) }
//! ```
pub mod bundle;
pub mod iwd;
pub mod manager;
pub mod networkd;
pub mod profiles;
pub mod secret_agent;
pub mod status;
pub mod wifi;

use crate::Error;

/// Connectivity level reported by the active status backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Connectivity {
    /// Full Internet access (NetworkManager).
    Full,
    /// Local or site connectivity only.
    Limited,
    /// No reachability result yet.
    #[default]
    Unknown,
    /// A link is online; Internet reachability is unmeasured (systemd-networkd).
    Connected,
    /// A captive portal was detected.
    Portal,
    /// No connectivity.
    None,
}

impl Connectivity {
    /// From NetworkManager's `Connectivity`: 4 full, 3 limited, 2 portal, 1 none.
    pub(crate) fn from_nm(value: u32) -> Self {
        match value {
            4 => Self::Full,
            3 => Self::Limited,
            2 => Self::Portal,
            1 => Self::None,
            _ => Self::Unknown,
        }
    }
}

/// What carries the primary connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkKind {
    Wired,
    Wireless,
    Vpn,
    Other,
}

impl NetworkKind {
    /// From NetworkManager's connection type, such as `802-3-ethernet`.
    pub fn from_nm(kind: &str) -> Option<Self> {
        Some(match kind {
            "" => return None,
            "802-3-ethernet" | "pppoe" => Self::Wired,
            "802-11-wireless" => Self::Wireless,
            "vpn" | "wireguard" => Self::Vpn,
            _ => Self::Other,
        })
    }
}

/// One status reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkStatus {
    pub connectivity: Connectivity,
    /// The NetworkManager primary connection's profile name, or networkd's
    /// sorted usable link names joined with ", ".
    pub label: Option<String>,
    /// The primary connection's kind (NetworkManager only).
    pub kind: Option<NetworkKind>,
    /// Names of active VPN connections (NetworkManager only).
    pub vpn: Vec<String>,
    /// Whether Wi-Fi is switched on, when a radio is not blocked in hardware.
    /// Superseded by [`Self::wifi`], which also says why and what it carries.
    pub wireless: Option<bool>,
    /// The Wi-Fi radio and link, when the machine has a Wi-Fi device.
    pub wifi: Option<WifiStatus>,
    /// Whether a wired link is connected (carrier and an address).
    pub wired: bool,
}

/// The Wi-Fi device's radio and link.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiStatus {
    /// Radio on (software), and not blocked in hardware.
    pub enabled: bool,
    /// A hardware switch or key keeps the radio off. iwd does not report it;
    /// see [`crate::rfkill`].
    pub hardware_blocked: bool,
    /// The network in use, or being joined while [`Self::connecting`]; `None`
    /// while disconnected.
    pub network: Option<WifiLink>,
    /// A connection attempt is in progress.
    pub connecting: bool,
    /// What this link reaches, when its daemon measures it per link
    /// (NetworkManager); `None` means only that the network is joined. The
    /// status-wide [`NetworkStatus::connectivity`] may describe another link.
    pub connectivity: Option<Connectivity>,
}

/// The Wi-Fi network a device uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WifiLink {
    pub ssid: String,
    /// 0-100
    pub strength: u8,
}

/// Signal bars (1 to 4) for a strength from 0 to 100, the same in the Shell
/// and Settings.
pub fn signal_bars(strength: u8) -> u8 {
    match strength {
        75.. => 4,
        50.. => 3,
        30.. => 2,
        _ => 1,
    }
}

/// The Wi-Fi channel of a frequency in MHz (2.4, 5 and 6 GHz bands).
pub fn channel(frequency: u32) -> Option<u32> {
    match frequency {
        2484 => Some(14),
        2412..=2472 => Some((frequency - 2407) / 5),
        5150..=5895 => Some((frequency - 5000) / 5),
        5955..=7115 => Some((frequency - 5950) / 5),
        _ => None,
    }
}

impl From<wifi::WifiSecurity> for manager::Security {
    fn from(security: wifi::WifiSecurity) -> Self {
        match security {
            wifi::WifiSecurity::Open => Self::Open,
            wifi::WifiSecurity::Personal => Self::Personal,
            wifi::WifiSecurity::Enterprise => Self::Enterprise,
        }
    }
}

/// The text of a Wi-Fi QR code that phones read to join a network:
/// `WIFI:T:WPA;S:<ssid>;P:<password>;;`, or `T:nopass` for an open network.
/// Enterprise networks are written as WPA without their EAP settings, which
/// few readers understand; callers should not offer to share them.
pub fn wifi_qr_payload(
    ssid: &str,
    security: manager::Security,
    password: Option<&str>,
    hidden: bool,
) -> String {
    fn escape(text: &str) -> String {
        let mut escaped = String::with_capacity(text.len());
        for character in text.chars() {
            if matches!(character, '\\' | ';' | ',' | ':' | '"') {
                escaped.push('\\');
            }
            escaped.push(character);
        }
        escaped
    }
    // Phones join a hidden network only when the code says it is hidden.
    let hidden = if hidden { "H:true;" } else { "" };
    match (security, password) {
        (manager::Security::Open, _) => format!("WIFI:T:nopass;S:{};{hidden};", escape(ssid)),
        (_, Some(password)) => format!(
            "WIFI:T:WPA;S:{};P:{};{hidden};",
            escape(ssid),
            escape(password)
        ),
        (_, None) => format!("WIFI:T:WPA;S:{};{hidden};", escape(ssid)),
    }
}

/// Switch the Wi-Fi radio on or off through the bundle's control owner:
/// NetworkManager's `WirelessEnabled`, or iwd's `Powered` on every station
/// device. [`Error::Unavailable`] without either daemon or a Wi-Fi device.
pub async fn set_wifi_enabled(conn: &zbus::Connection, enabled: bool) -> Result<(), Error> {
    let control = bundle::Bundle::resolve(conn).await?.control;
    match control {
        Some(bundle::Owner {
            kind: bundle::Kind::NetworkManager,
            ..
        }) => manager::set_wireless_enabled(conn, enabled).await,
        Some(bundle::Owner {
            kind: bundle::Kind::Iwd,
            unique,
        }) => iwd::set_radio(conn, &unique, enabled).await,
        _ => Err(Error::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TestBus, iwd::FakeIwd, network::FakeNetworkManager};

    #[test]
    fn qr_payloads_escape_reserved_characters_and_mark_open_networks() {
        use manager::Security::*;
        assert_eq!(
            wifi_qr_payload("Home", Personal, Some("pass word"), false),
            "WIFI:T:WPA;S:Home;P:pass word;;"
        );
        assert_eq!(
            wifi_qr_payload(r#"a;b,c:d"e\f"#, Personal, Some("p;w"), false),
            r#"WIFI:T:WPA;S:a\;b\,c\:d\"e\\f;P:p\;w;;"#
        );
        assert_eq!(
            wifi_qr_payload("Cafe", Open, Some("ignored"), false),
            "WIFI:T:nopass;S:Cafe;;"
        );
        assert_eq!(
            wifi_qr_payload("Hotel", Personal, None, true),
            "WIFI:T:WPA;S:Hotel;H:true;;"
        );
    }

    #[test]
    fn strength_maps_to_bars_and_frequency_to_channels() {
        let bars: Vec<_> = [88, 68, 60, 45, 40, 22, 15, 0]
            .into_iter()
            .map(signal_bars)
            .collect();
        assert_eq!(bars, [4, 3, 3, 2, 2, 1, 1, 1]);
        assert_eq!(channel(2412), Some(1));
        assert_eq!(channel(2484), Some(14));
        assert_eq!(channel(5180), Some(36));
        assert_eq!(channel(5955), Some(1));
        assert_eq!(channel(900), None);
    }

    #[tokio::test]
    async fn the_radio_switch_reaches_either_stack() {
        let bus = TestBus::new();
        let client = bus.connect().await;
        assert_eq!(
            set_wifi_enabled(&client, false).await,
            Err(Error::Unavailable)
        );
        let iwd = FakeIwd::serve(&bus).await;
        set_wifi_enabled(&client, false).await.unwrap();
        assert!(!iwd.state.lock().unwrap().powered);
        set_wifi_enabled(&client, true).await.unwrap();
        assert_eq!(iwd.calls(), ["Powered false", "Powered true"]);
        let nm = FakeNetworkManager::serve(&bus).await;
        set_wifi_enabled(&client, false).await.unwrap();
        assert!(!nm.state.lock().unwrap().wireless_enabled);
        assert!(
            iwd.state.lock().unwrap().powered,
            "NetworkManager took control"
        );
    }
}
