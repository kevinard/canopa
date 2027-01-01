//! Connectivity, the connection label, the wired link and Wi-Fi from the
//! bundle's owners: NetworkManager alone, or systemd-networkd with iwd for
//! the Wi-Fi radio and network.
use super::{
    Connectivity, NetworkKind, NetworkStatus, WifiLink, WifiStatus,
    bundle::{Bundle, Kind},
};
use crate::{ServiceState, bus::StateStream};
use futures_util::{FutureExt, Stream, StreamExt};
use tokio::sync::mpsc;

#[cfg(test)]
#[path = "status_tests.rs"]
mod transport_tests;

type Sender = mpsc::UnboundedSender<Result<NetworkStatus, ()>>;

/// Observe network status on the system bus with recovery. Switches between
/// NetworkManager and systemd-networkd (with iwd when it runs) as their
/// ownership changes and yields [`ServiceState::Unavailable`] while neither
/// NetworkManager nor networkd runs.
pub fn watch(conn: zbus::Connection) -> StateStream<NetworkStatus> {
    crate::bus::recovering(move |tx| {
        let conn = conn.clone();
        tokio::spawn(async move {
            let work = observe(conn.clone(), tx.clone());
            tokio::select! { _ = tx.closed() => {}, _ = work => {} }
        });
    })
}

/// The bundle's iwd owner, which supplies Wi-Fi next to networkd.
fn iwd_owner(bundle: &Bundle) -> Option<&str> {
    bundle
        .control
        .as_ref()
        .filter(|owner| owner.kind == Kind::Iwd)
        .map(|owner| owner.unique.as_str())
}

/// One-shot status read from the current status owner.
pub async fn read(conn: &zbus::Connection) -> Result<ServiceState<NetworkStatus>, crate::Error> {
    let bundle = Bundle::resolve(conn).await?;
    let Some(owner) = &bundle.status else {
        return Ok(ServiceState::Unavailable);
    };
    let status = if owner.kind == Kind::NetworkManager {
        let proxy = NetworkManagerProxy::builder(conn)
            .destination(owner.unique.as_str())?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        read_nm_state(&proxy, conn).await?.0
    } else {
        let proxy = NetworkdManagerProxy::builder(conn)
            .destination(owner.unique.as_str())?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        read_networkd_state(&proxy, conn, iwd_owner(&bundle)).await?
    };
    Ok(ServiceState::Available(status))
}

// ── NetworkManager proxy ─────────────────────────────────────────────────

/// Main NetworkManager proxy.
#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait NetworkManager {
    /// Connectivity: 0=Unknown, 1=None, 2=Portal, 3=Limited, 4=Full
    #[zbus(property)]
    fn connectivity(&self) -> zbus::Result<u32>;

    /// Path to primary active connection, or "/" when no connection.
    #[zbus(property)]
    fn primary_connection(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;

    #[zbus(property)]
    fn primary_connection_type(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn active_connections(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;

    #[zbus(property)]
    fn wireless_enabled(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> zbus::Result<bool>;

    fn get_devices(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/"
)]
trait NMDevice {
    #[zbus(property)]
    fn device_type(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
    /// This device's own IPv4 reachability, with the manager's values.
    #[zbus(property)]
    fn ip4_connectivity(&self) -> zbus::Result<u32>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Device.Wireless",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/"
)]
trait NMWireless {
    #[zbus(property)]
    fn active_access_point(&self) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.AccessPoint",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/"
)]
trait NMAccessPoint {
    #[zbus(property)]
    fn ssid(&self) -> zbus::Result<Vec<u8>>;
    #[zbus(property)]
    fn strength(&self) -> zbus::Result<u8>;
}

/// Active connection proxy for reading the profile name.
#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager.Connection.Active",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/"   // placeholder; always use builder to set real path
)]
trait NMActiveConnection {
    /// Human-readable connection profile name (e.g. "Home WiFi").
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn vpn(&self) -> zbus::Result<bool>;

    #[zbus(property, name = "Type")]
    fn kind(&self) -> zbus::Result<String>;
}

// ── systemd-networkd proxy ───────────────────────────────────────────────

/// systemd-networkd Manager proxy.
#[zbus::proxy(
    interface = "org.freedesktop.network1.Manager",
    default_service = "org.freedesktop.network1",
    default_path = "/org/freedesktop/network1"
)]
trait NetworkdManager {
    /// "online" | "partial" | "offline"
    #[zbus(property)]
    fn online_state(&self) -> zbus::Result<String>;

    /// Returns (index: i32, name: String, path: OwnedObjectPath) per link.
    fn list_links(&self) -> zbus::Result<Vec<(i32, String, zbus::zvariant::OwnedObjectPath)>>;

    /// Every link as JSON, with its type.
    fn describe(&self) -> zbus::Result<String>;
}

/// Convert networkd OnlineState string to Connectivity.
fn networkd_connectivity(state: &str) -> Connectivity {
    match state {
        "online" => Connectivity::Connected,
        "partial" => Connectivity::Limited,
        "offline" => Connectivity::None,
        _ => Connectivity::Unknown,
    }
}

/// The observation worker behind [`watch`]: sends a reading per change and one
/// `Err(())` per outage, and ends when `tx` closes or the bus closes.
pub async fn observe(conn: zbus::Connection, tx: Sender) -> zbus::Error {
    use super::bundle::Watch;
    let mut watch = match Watch::new(&conn).await {
        Ok(watch) => watch,
        Err(error) => {
            let _ = tx.send(Err(()));
            return error;
        }
    };
    loop {
        let selected = watch.current();
        let work = async {
            match selected.status.as_ref() {
                Some(owner) if owner.kind == Kind::NetworkManager => {
                    run_nm_task(conn.clone(), owner.unique.clone(), tx.clone()).await;
                }
                Some(owner) => {
                    let iwd = iwd_owner(&selected).map(str::to_owned);
                    run_networkd_task(conn.clone(), owner.unique.clone(), iwd, tx.clone()).await;
                }
                None => {
                    let _ = tx.send(Err(()));
                    std::future::pending::<()>().await;
                }
            }
        };
        tokio::pin!(work);
        loop {
            tokio::select! {
                _ = tx.closed() => return zbus::Error::Failure("network observer closed".into()),
                result = watch.changed() => {
                    if result.is_err() { let _ = tx.send(Err(())); return zbus::Error::Failure("network bus closed".into()); }
                    if watch.current() != selected { break; }
                }
                _ = &mut work => {
                    // Let the subscription's bounded retry recover transient property failures.
                    return zbus::Error::Failure("network observation failed".into());
                }
            }
        }
    }
}

/// Send a reading first and again after each burst of `changes`, and every
/// `refresh` when a daemon does not signal everything the reading shows,
/// skipping unchanged readings. `apply` may bring a reading, with whatever
/// `read` found next to it, up to date from a change alone; when it returns
/// `false`, everything is read again. Ends when `tx` or `changes` closes.
async fn follow<Read, Reading, Source>(
    changes: &mut (impl Stream<Item = zbus::Result<zbus::Message>> + Unpin),
    tx: &Sender,
    refresh: Option<std::time::Duration>,
    mut read: Read,
    apply: impl Fn(&zbus::Message, &Source, &mut NetworkStatus) -> bool,
) -> zbus::Result<()>
where
    Read: FnMut() -> Reading,
    Reading: Future<Output = zbus::Result<(NetworkStatus, Source)>>,
{
    let (mut reading, mut source) = read().await?;
    let mut last = None;
    loop {
        if last.as_ref() != Some(&reading) {
            if tx.send(Ok(reading.clone())).is_err() {
                return Ok(());
            }
            last = Some(reading.clone());
        }
        let next = changes.next();
        let change = match refresh {
            Some(period) => match tokio::time::timeout(period, next).await {
                Ok(change) => change,
                Err(_) => {
                    (reading, source) = read().await?;
                    continue;
                }
            },
            None => next.await,
        };
        let Some(change) = change.transpose()? else {
            return Ok(());
        };
        let mut current = apply(&change, &source, &mut reading);
        // Read at most once per burst.
        while let Some(Some(Ok(change))) = changes.next().now_or_never() {
            current &= apply(&change, &source, &mut reading);
        }
        if !current {
            (reading, source) = read().await?;
        }
    }
}

/// Access points report their strength every few seconds, which is not worth
/// reading everything again: apply it when `change` says nothing else. Only
/// the one in use, `active`, is part of `status`.
fn apply_strength(
    change: &zbus::Message,
    active: &Option<zbus::zvariant::OwnedObjectPath>,
    status: &mut NetworkStatus,
) -> bool {
    let body = change.body();
    let Ok((interface, changed, invalidated)) = body.deserialize::<(
        &str,
        std::collections::HashMap<&str, zbus::zvariant::Value<'_>>,
        Vec<&str>,
    )>() else {
        return false;
    };
    if interface != "org.freedesktop.NetworkManager.AccessPoint"
        || !invalidated.is_empty()
        || changed
            .keys()
            .any(|name| !matches!(*name, "Strength" | "LastSeen"))
    {
        return false;
    }
    let header = change.header();
    if header.path().map(|path| path.as_str()) != active.as_ref().map(|path| path.as_str()) {
        return true;
    }
    if let Some(zbus::zvariant::Value::U8(strength)) = changed.get("Strength")
        && let Some(link) = status.wifi.as_mut().and_then(|wifi| wifi.network.as_mut())
    {
        link.strength = (*strength).min(100);
    }
    true
}

async fn network_signals(
    conn: &zbus::Connection,
    service: &str,
) -> zbus::Result<zbus::MessageStream> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(service)?
        .build();
    zbus::MessageStream::for_match_rule(rule, conn, Some(64)).await
}

async fn run_nm_task(conn: zbus::Connection, owner: String, tx: Sender) -> zbus::Error {
    let result = async {
        // Subscribe before the first snapshot, including active-profile renames.
        let mut changes = network_signals(&conn, &owner).await?;
        let proxy = NetworkManagerProxy::builder(&conn)
            .destination(owner)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        follow(
            &mut changes,
            &tx,
            None,
            || read_nm_state(&proxy, &conn),
            apply_strength,
        )
        .await
    }
    .await;
    let _ = tx.send(Err(()));
    result
        .err()
        .unwrap_or_else(|| zbus::Error::Failure("NM stream ended".into()))
}

/// The whole status, and the access point its Wi-Fi network comes from.
async fn read_nm_state(
    proxy: &NetworkManagerProxy<'_>,
    conn: &zbus::Connection,
) -> zbus::Result<(NetworkStatus, Option<zbus::zvariant::OwnedObjectPath>)> {
    let connectivity = Connectivity::from_nm(proxy.connectivity().await?);
    let label = read_nm_label(proxy, conn).await;
    // Older daemons and fakes may not have these; they only add detail.
    let kind = proxy
        .primary_connection_type()
        .await
        .ok()
        .and_then(|kind| NetworkKind::from_nm(&kind));
    let mut vpn = Vec::new();
    for path in proxy
        .active_connections()
        .await
        .unwrap_or_default()
        .into_iter()
        .take(64)
    {
        let Ok(builder) = NMActiveConnectionProxy::builder(conn)
            .destination(proxy.inner().destination().to_string())
            .and_then(|builder| builder.path(path))
        else {
            continue;
        };
        let Ok(active) = builder
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
        else {
            continue;
        };
        let is_vpn = active.vpn().await.unwrap_or(false)
            || active.kind().await.is_ok_and(|kind| kind == "wireguard");
        if is_vpn && let Ok(id) = active.id().await {
            vpn.push(crate::bus::bounded_text(&id, 64));
        }
    }
    vpn.sort();
    let software = proxy.wireless_enabled().await.ok();
    let hardware = proxy.wireless_hardware_enabled().await.ok();
    // A radio switched off in hardware cannot be turned on from here.
    let wireless = match hardware {
        Some(true) => software,
        _ => None,
    };
    let (wifi_device, wired) = read_nm_devices(proxy, conn).await;
    let mut access_point = None;
    let wifi = match wifi_device {
        Some((path, state)) => {
            let reach = read_nm_device_connectivity(proxy, conn, &path).await;
            let link = read_nm_link(proxy, conn, path).await.map(|(link, path)| {
                access_point = Some(path);
                link
            });
            let mut wifi = nm_wifi(
                software.unwrap_or(false),
                hardware.unwrap_or(true),
                state,
                link,
            );
            wifi.connectivity = reach.filter(|_| wifi.network.is_some() && !wifi.connecting);
            Some(wifi)
        }
        None => None,
    };
    let status = NetworkStatus {
        connectivity,
        label,
        kind,
        vpn,
        wireless,
        wifi,
        wired,
    };
    Ok((status, access_point))
}

/// The Wi-Fi device to report (with its state), preferring one in use, and
/// whether an Ethernet device is activated.
async fn read_nm_devices(
    proxy: &NetworkManagerProxy<'_>,
    conn: &zbus::Connection,
) -> (Option<(zbus::zvariant::OwnedObjectPath, u32)>, bool) {
    let destination = proxy.inner().destination().to_owned();
    let mut wifi: Option<(zbus::zvariant::OwnedObjectPath, u32)> = None;
    let mut wired = false;
    for path in proxy
        .get_devices()
        .await
        .unwrap_or_default()
        .into_iter()
        .take(64)
    {
        let Ok(builder) = NMDeviceProxy::builder(conn)
            .destination(destination.clone())
            .and_then(|builder| builder.path(path.clone()))
        else {
            continue;
        };
        let Ok(device) = builder
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
        else {
            continue;
        };
        let (Ok(kind), Ok(state)) = (device.device_type().await, device.state().await) else {
            continue;
        };
        match kind {
            1 => wired |= state == 100,
            // 10 is unmanaged: NetworkManager does not drive that radio.
            2 if state > 10 => {
                let in_use = |state: u32| (40..=100).contains(&state);
                if wifi
                    .as_ref()
                    .is_none_or(|(_, current)| !in_use(*current) && in_use(state))
                {
                    wifi = Some((path, state));
                }
            }
            _ => {}
        }
    }
    (wifi, wired)
}

/// A device's own IPv4 reachability, when NetworkManager measured it.
async fn read_nm_device_connectivity(
    proxy: &NetworkManagerProxy<'_>,
    conn: &zbus::Connection,
    device: &zbus::zvariant::OwnedObjectPath,
) -> Option<Connectivity> {
    let device = NMDeviceProxy::builder(conn)
        .destination(proxy.inner().destination().to_owned())
        .ok()?
        .path(device.clone())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .ok()?;
    match Connectivity::from_nm(device.ip4_connectivity().await.ok()?) {
        Connectivity::Unknown => None,
        known => Some(known),
    }
}

/// The access point a Wi-Fi device uses or joins, and its path.
async fn read_nm_link(
    proxy: &NetworkManagerProxy<'_>,
    conn: &zbus::Connection,
    device: zbus::zvariant::OwnedObjectPath,
) -> Option<(WifiLink, zbus::zvariant::OwnedObjectPath)> {
    let destination = proxy.inner().destination().to_owned();
    let wireless = NMWirelessProxy::builder(conn)
        .destination(destination.clone())
        .ok()?
        .path(device)
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .ok()?;
    let path = wireless.active_access_point().await.ok()?;
    if path.as_str() == "/" {
        return None;
    }
    let ap = NMAccessPointProxy::builder(conn)
        .destination(destination)
        .ok()?
        .path(path.clone())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .ok()?;
    let ssid = ap.ssid().await.ok()?;
    let link = WifiLink {
        ssid: String::from_utf8_lossy(&ssid[..ssid.len().min(32)]).into_owned(),
        strength: ap.strength().await.unwrap_or(0).min(100),
    };
    Some((link, path))
}

/// NetworkManager's Wi-Fi device as status: `state` is the device state
/// (40 to 90 while connecting, 100 activated).
fn nm_wifi(software: bool, hardware: bool, state: u32, link: Option<WifiLink>) -> WifiStatus {
    WifiStatus {
        enabled: software && hardware,
        hardware_blocked: !hardware,
        network: link.filter(|_| (40..=100).contains(&state)),
        connecting: (40..=90).contains(&state),
        connectivity: None,
    }
}

/// Get NM profile name from PrimaryConnection → Id.
/// Returns None gracefully if no primary connection or query fails.
async fn read_nm_label(proxy: &NetworkManagerProxy<'_>, conn: &zbus::Connection) -> Option<String> {
    let path = proxy.primary_connection().await.ok()?;
    // "/" means no active primary connection.
    if path.as_str() == "/" {
        return None;
    }
    let active = NMActiveConnectionProxy::builder(conn)
        .destination(proxy.inner().destination().to_string())
        .ok()?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .path(path)
        .ok()?
        .build()
        .await
        .ok()?;
    active.id().await.ok()
}

async fn run_networkd_task(
    conn: zbus::Connection,
    owner: String,
    iwd: Option<String>,
    tx: Sender,
) -> zbus::Error {
    let result = async {
        // Link state, additions and removals can change the label without changing
        // the manager's OnlineState. Observe the daemons' whole signal streams.
        let networkd = network_signals(&conn, &owner).await?;
        let mut changes = match &iwd {
            Some(iwd) => {
                futures_util::stream::select(networkd, network_signals(&conn, iwd).await?).boxed()
            }
            None => networkd.boxed(),
        };
        let proxy = NetworkdManagerProxy::builder(&conn)
            .destination(owner)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        // iwd signals no change in the connected network's strength.
        let refresh = iwd.is_some().then_some(std::time::Duration::from_secs(30));
        follow(
            &mut changes,
            &tx,
            refresh,
            || async {
                let status = read_networkd_state(&proxy, &conn, iwd.as_deref()).await?;
                Ok((status, ()))
            },
            |_, (), _| false,
        )
        .await
    }
    .await;
    let _ = tx.send(Err(()));
    result
        .err()
        .unwrap_or_else(|| zbus::Error::Failure("networkd stream ended".into()))
}

#[zbus::proxy(
    interface = "org.freedesktop.network1.Link",
    default_service = "org.freedesktop.network1",
    default_path = "/"
)]
trait NetworkdLink {
    #[zbus(property)]
    fn operational_state(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn online_state(&self) -> zbus::Result<String>;
}

async fn read_networkd_state(
    proxy: &NetworkdManagerProxy<'_>,
    conn: &zbus::Connection,
    iwd: Option<&str>,
) -> zbus::Result<NetworkStatus> {
    let connectivity = networkd_connectivity(&proxy.online_state().await?);
    // Link types come from the description; older networkd lacks it.
    let kinds = match tokio::time::timeout(crate::bus::DEADLINE, proxy.describe()).await {
        Ok(Ok(json)) => super::networkd::parse(&json).unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut usable = Vec::new();
    for (_, name, path) in proxy.list_links().await? {
        if name == "lo" {
            continue;
        }
        let link = NetworkdLinkProxy::builder(conn)
            .destination(proxy.inner().destination().to_string())?
            .path(path)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let online = link.online_state().await.unwrap_or_default();
        let state = link.operational_state().await.unwrap_or_default();
        if super::networkd::usable(&state, &online) {
            let kind = kinds
                .iter()
                .find(|link| link.name == name)
                .map(|link| link.kind.clone());
            usable.push(UsableLink { name, kind });
        }
    }
    let wifi = match iwd {
        Some(owner) => {
            let names: Vec<&str> = usable.iter().map(|link| link.name.as_str()).collect();
            super::iwd::wifi_status(conn, owner, &names).await
        }
        None => None,
    };
    Ok(networkd_status(connectivity, usable, wifi))
}

/// A networkd link that is online with an address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct UsableLink {
    name: String,
    /// `ether`, `wlan`, …, when networkd described it.
    kind: Option<String>,
}

/// networkd's links with iwd's Wi-Fi (its interface name and status). A
/// wired link names the connection; otherwise a Wi-Fi link that carries
/// traffic is named by its network. Without link types or iwd, the usable
/// links are listed, sorted.
fn networkd_status(
    connectivity: Connectivity,
    mut usable: Vec<UsableLink>,
    wifi: Option<(String, WifiStatus)>,
) -> NetworkStatus {
    usable.sort();
    usable.dedup();
    let interface = wifi.as_ref().map(|(interface, _)| interface.as_str());
    let wired: Vec<&str> = usable
        .iter()
        .filter(|link| {
            link.kind.as_deref() == Some("ether") && Some(link.name.as_str()) != interface
        })
        .map(|link| link.name.as_str())
        .collect();
    let carried = wifi.as_ref().and_then(|(interface, status)| {
        status
            .network
            .as_ref()
            .filter(|_| !status.connecting && usable.iter().any(|link| link.name == *interface))
    });
    let (kind, label) = if !wired.is_empty() {
        (Some(NetworkKind::Wired), Some(wired.join(", ")))
    } else if let Some(network) = carried {
        (Some(NetworkKind::Wireless), Some(network.ssid.clone()))
    } else {
        // Networkd doesn't identify one primary connection. Report all usable
        // links, deterministically, instead of guessing from ListLinks order.
        let names: Vec<&str> = usable.iter().map(|link| link.name.as_str()).collect();
        (None, (!names.is_empty()).then(|| names.join(", ")))
    };
    let wired = !wired.is_empty();
    let wifi = wifi.map(|(_, status)| status);
    NetworkStatus {
        connectivity,
        label,
        kind,
        vpn: Vec::new(),
        wireless: wifi.as_ref().map(|status| status.enabled),
        wifi,
        wired,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nm_connectivity_levels_are_distinct() {
        let levels: Vec<_> = (0..=4).map(Connectivity::from_nm).collect();
        assert_eq!(
            levels,
            [
                Connectivity::Unknown,
                Connectivity::None,
                Connectivity::Portal,
                Connectivity::Limited,
                Connectivity::Full
            ]
        );
    }

    #[test]
    fn networkd_online_states_map_to_connectivity() {
        let levels: Vec<_> = ["online", "partial", "offline", "unknown"]
            .into_iter()
            .map(networkd_connectivity)
            .collect();
        assert_eq!(
            levels,
            [
                Connectivity::Connected,
                Connectivity::Limited,
                Connectivity::None,
                Connectivity::Unknown
            ]
        );
    }

    fn home(strength: u8) -> Option<WifiLink> {
        Some(WifiLink {
            ssid: "Home".into(),
            strength,
        })
    }

    #[test]
    fn nm_wifi_reports_the_radio_and_the_network_in_use_or_being_joined() {
        assert_eq!(
            nm_wifi(true, true, 100, home(80)),
            WifiStatus {
                enabled: true,
                hardware_blocked: false,
                network: home(80),
                connecting: false,
                ..Default::default()
            }
        );
        let joining = nm_wifi(true, true, 50, home(80));
        assert!(joining.connecting && joining.network.is_some());
        // Disconnected (30) or switched off in hardware.
        assert_eq!(nm_wifi(true, true, 30, home(80)).network, None);
        let blocked = nm_wifi(true, false, 20, None);
        assert!(!blocked.enabled && blocked.hardware_blocked);
    }

    fn link(name: &str, kind: Option<&str>) -> UsableLink {
        UsableLink {
            name: name.into(),
            kind: kind.map(str::to_owned),
        }
    }

    fn iwd(network: Option<WifiLink>, connecting: bool) -> Option<(String, WifiStatus)> {
        Some((
            "wlan0".into(),
            WifiStatus {
                enabled: true,
                hardware_blocked: false,
                network,
                connecting,
                ..Default::default()
            },
        ))
    }

    #[test]
    fn networkd_names_wired_links_first_then_the_wifi_network() {
        let both = networkd_status(
            Connectivity::Connected,
            vec![link("wlan0", Some("wlan")), link("enp5s0", Some("ether"))],
            iwd(home(88), false),
        );
        assert_eq!(
            (both.kind, both.label.as_deref(), both.wired),
            (Some(NetworkKind::Wired), Some("enp5s0"), true)
        );
        assert_eq!(both.wifi.unwrap().network, home(88));
        assert_eq!(both.wireless, Some(true));

        let wireless = networkd_status(
            Connectivity::Connected,
            vec![link("wlan0", Some("wlan"))],
            iwd(home(88), false),
        );
        assert_eq!(
            (wireless.kind, wireless.label.as_deref(), wireless.wired),
            (Some(NetworkKind::Wireless), Some("Home"), false)
        );

        // Still joining: the link is not named after the network yet.
        let joining = networkd_status(
            Connectivity::Connected,
            vec![link("wlan0", Some("wlan"))],
            iwd(home(88), true),
        );
        assert_eq!(
            (joining.kind, joining.label.as_deref()),
            (None, Some("wlan0"))
        );

        // Without link types or iwd, the usable links are listed.
        let unknown = networkd_status(
            Connectivity::Connected,
            vec![link("wlan0", None), link("eth0", None)],
            None,
        );
        assert_eq!(
            (
                unknown.kind,
                unknown.label.as_deref(),
                unknown.wired,
                unknown.wifi
            ),
            (None, Some("eth0, wlan0"), false, None)
        );
    }
}
