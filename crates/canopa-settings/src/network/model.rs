//! What the Network page lists, read from a [`NetworkState`] and independent
//! of the toolkit and of which daemons run: Wi-Fi rows in their order and
//! what clicking each does, saved networks, wired links, the status line,
//! the facts a details subpage shows, where a deep link leads, and the QR
//! code a phone scans to join.
use super::{Backend, NetworkState};
pub use canopa_services::network::manager::Security;
use canopa_services::network::{
    Connectivity, channel, iwd,
    manager::{AccessPoint, Connection, ConnectionKind, Device, DeviceKind},
    networkd, signal_bars,
};
use std::cmp::Reverse;
use std::net::IpAddr;

/// How many Wi-Fi networks the list shows before "Show N more".
pub const SHOWN: usize = 8;

/// How a network in range relates to this machine, in list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Connected,
    /// Connected behind a captive portal.
    SignIn,
    /// Connected, but this link does not reach the internet.
    NoInternet,
    Connecting,
    Saved,
    New,
}

impl Link {
    /// The network is in use (connected, whatever it reaches).
    pub fn in_use(self) -> bool {
        matches!(self, Self::Connected | Self::SignIn | Self::NoInternet)
    }

    /// What the network's main button does: a network in use, or being
    /// joined, disconnects; any other connects.
    pub fn action(self) -> LinkAction {
        if self.in_use() || self == Self::Connecting {
            LinkAction::Disconnect
        } else {
            LinkAction::Connect
        }
    }

    /// Connected networks lead, then saved ones, then the rest.
    fn rank(self) -> u8 {
        match self {
            Self::Connected | Self::SignIn | Self::NoInternet | Self::Connecting => 0,
            Self::Saved => 1,
            Self::New => 2,
        }
    }
}

/// A Wi-Fi network's identity: its name's bytes and its security. Two
/// networks may share a name, so every action and lookup carries this.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WifiId {
    pub ssid: Vec<u8>,
    pub security: Security,
}

impl WifiId {
    pub fn new(ssid: impl Into<Vec<u8>>, security: Security) -> Self {
        Self {
            ssid: ssid.into(),
            security,
        }
    }

    pub fn of_ap(ap: &AccessPoint) -> Self {
        Self::new(ap.ssid.clone(), ap.security)
    }

    pub fn of_iwd(network: &iwd::Network) -> Self {
        Self::new(network.name.as_bytes(), network.security().into())
    }

    /// The name as shown.
    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid).into_owned()
    }

    /// The control a change to this network shows its progress on (see
    /// `NetworkAction::control`).
    pub fn control(&self) -> String {
        let security = match self.security {
            Security::Open => "open",
            Security::Personal => "personal",
            Security::Enterprise => "enterprise",
        };
        format!("wifi-{security}-{}", self.name())
    }
}

/// The main action on a network's details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkAction {
    Connect,
    Disconnect,
}

/// Where a Wi-Fi row comes from.
#[derive(Clone, Copy, Debug)]
pub enum Source<'a> {
    Manager {
        ap: &'a AccessPoint,
        saved: Option<&'a Connection>,
    },
    Iwd(&'a iwd::Network),
}

/// A Wi-Fi network in range.
#[derive(Clone, Debug)]
pub struct WifiRow<'a> {
    pub id: WifiId,
    pub name: String,
    pub strength: u8,
    pub security: Security,
    pub link: Link,
    pub source: Source<'a>,
}

/// What clicking a network's row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The network in use opens its details.
    Details,
    /// A saved or open network connects at once.
    Connect,
    /// A new personal network asks for its password inside the row.
    Password,
    /// A new enterprise network opens its form inside the row
    /// (NetworkManager).
    Enterprise,
    /// iwd joins a new enterprise network only from a provisioning file.
    Provisioning,
}

impl WifiRow<'_> {
    pub fn bars(&self) -> u8 {
        signal_bars(self.strength)
    }

    pub fn click(&self) -> Click {
        match (self.link, self.security) {
            (link, _) if link.in_use() || link == Link::Connecting => Click::Details,
            (Link::Saved, _) | (_, Security::Open) => Click::Connect,
            (_, Security::Personal) => Click::Password,
            (_, Security::Enterprise) => match self.source {
                Source::Manager { .. } => Click::Enterprise,
                Source::Iwd(_) => Click::Provisioning,
            },
        }
    }
}

/// Networks in range, one row per name and security: connected first, then
/// saved, then by strength.
pub fn wifi_rows(state: &NetworkState) -> Vec<WifiRow<'_>> {
    let mut rows: Vec<WifiRow<'_>> = match &state.backend {
        Backend::Manager(manager) => {
            let overview = &manager.overview;
            overview
                .access_points
                .iter()
                .map(|ap| {
                    let saved = overview.saved_for(ap);
                    // This link's own reachability, not the machine's: another
                    // link may carry the traffic.
                    let reach = overview
                        .devices
                        .iter()
                        .find(|device| device.path == ap.device)
                        .map(|device| &device.connectivity);
                    let link = match saved.and_then(|saved| saved.active.as_ref()) {
                        Some((_, 2)) => match reach {
                            Some(Connectivity::Portal) => Link::SignIn,
                            Some(Connectivity::Limited | Connectivity::None) => Link::NoInternet,
                            _ => Link::Connected,
                        },
                        Some(_) => Link::Connecting,
                        None if saved.is_some() => Link::Saved,
                        None => Link::New,
                    };
                    WifiRow {
                        id: WifiId::of_ap(ap),
                        name: ap.name(),
                        strength: ap.strength,
                        security: ap.security,
                        link,
                        source: Source::Manager { ap, saved },
                    }
                })
                .collect()
        }
        Backend::Iwd(iwd) => {
            let Some(wifi) = &iwd.wifi else {
                return Vec::new();
            };
            wifi.networks
                .iter()
                .map(|network| {
                    let connecting = wifi.devices.iter().any(|device| {
                        device.path == network.device
                            && device.state.as_deref() == Some("connecting")
                    });
                    let link = match (network.connected, connecting, &network.known) {
                        (true, true, _) => Link::Connecting,
                        (true, false, _) => Link::Connected,
                        (false, _, Some(_)) => Link::Saved,
                        (false, _, None) => Link::New,
                    };
                    WifiRow {
                        id: WifiId::of_iwd(network),
                        name: network.name.clone(),
                        strength: network.strength,
                        security: network.security().into(),
                        link,
                        source: Source::Iwd(network),
                    }
                })
                .collect()
        }
    };
    // Several stations, or access points, can see the same network: rank
    // first, so the sighting kept is the one in use, then the strongest.
    rows.sort_by_key(|row| (row.link.rank(), Reverse(row.strength)));
    let mut seen = std::collections::HashSet::new();
    rows.retain(|row| seen.insert(row.id.clone()));
    rows
}

/// Whether Wi-Fi is on, so its list and forms show.
pub fn wifi_on(state: &NetworkState) -> bool {
    match &state.backend {
        Backend::Manager(manager) => {
            manager.overview.wireless_enabled
                && manager
                    .overview
                    .devices
                    .iter()
                    .any(|device| device.kind == DeviceKind::Wifi)
        }
        Backend::Iwd(iwd) => iwd
            .wifi
            .iter()
            .flat_map(|wifi| &wifi.devices)
            .any(|device| device.powered),
    }
}

/// How many of `rows` the list shows: [`SHOWN`] unless `all`, or unless the
/// row `keep` (one being joined) sits further down.
pub fn shown(rows: &[WifiRow<'_>], all: bool, keep: Option<&WifiId>) -> usize {
    let beyond = keep.is_some_and(|keep| {
        rows.iter()
            .position(|row| row.id == *keep)
            .is_some_and(|index| index >= SHOWN)
    });
    if all || beyond {
        rows.len()
    } else {
        rows.len().min(SHOWN)
    }
}

/// Where a saved network comes from.
#[derive(Clone, Copy, Debug)]
pub enum Saved<'a> {
    Manager(&'a Connection),
    Iwd(&'a iwd::KnownNetwork),
}

/// A saved Wi-Fi network, in range or not.
#[derive(Clone, Debug)]
pub struct SavedRow<'a> {
    pub id: WifiId,
    pub name: String,
    pub security: Security,
    /// The strength when in range.
    pub strength: Option<u8>,
    pub source: Saved<'a>,
}

/// Saved Wi-Fi networks by name, without hotspots.
pub fn saved_networks(state: &NetworkState) -> Vec<SavedRow<'_>> {
    let mut rows: Vec<SavedRow<'_>> = match &state.backend {
        Backend::Manager(manager) => {
            let overview = &manager.overview;
            overview
                .connections
                .iter()
                .filter_map(|connection| match &connection.kind {
                    ConnectionKind::Wifi {
                        ssid,
                        security,
                        hotspot: false,
                        ..
                    } => Some(SavedRow {
                        id: WifiId::new(ssid.clone(), *security),
                        name: String::from_utf8_lossy(ssid).into_owned(),
                        security: *security,
                        strength: overview
                            .access_points
                            .iter()
                            .find(|ap| ap.ssid == *ssid && ap.security == *security)
                            .map(|ap| ap.strength),
                        source: Saved::Manager(connection),
                    }),
                    _ => None,
                })
                .collect()
        }
        Backend::Iwd(iwd) => iwd
            .wifi
            .iter()
            .flat_map(|wifi| {
                wifi.known.iter().map(|known| SavedRow {
                    id: WifiId::new(known.name.as_bytes(), known.security().into()),
                    name: known.name.clone(),
                    security: known.security().into(),
                    strength: wifi.in_range(known).map(|network| network.strength),
                    source: Saved::Iwd(known),
                })
            })
            .collect(),
    };
    rows.sort_by_key(|row| row.name.to_lowercase());
    rows
}

/// A Wi-Fi network as its details subpage shows it: in range, saved, or both.
#[derive(Clone, Debug)]
pub struct WifiDetails<'a> {
    pub id: WifiId,
    pub name: String,
    pub row: Option<WifiRow<'a>>,
    pub saved: Option<SavedRow<'a>>,
    /// Its link while connected.
    pub facts: Option<Facts>,
}

/// The network `id`, when it is in range or saved.
pub fn wifi_details<'a>(state: &'a NetworkState, id: &WifiId) -> Option<WifiDetails<'a>> {
    let row = wifi_rows(state).into_iter().find(|row| row.id == *id);
    let saved = saved_networks(state)
        .into_iter()
        .find(|saved| saved.id == *id);
    if row.is_none() && saved.is_none() {
        return None;
    }
    let facts = row
        .as_ref()
        .filter(|row| row.link.in_use())
        .map(|row| wifi_facts(state, row));
    Some(WifiDetails {
        id: id.clone(),
        name: id.name(),
        row,
        saved,
        facts,
    })
}

/// What a connected link reports. Each part is empty when unknown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Addresses with prefix, as in `192.168.1.20/24`; networkd lists IPv6
    /// ones too. Read them through [`Facts::ipv4`] and [`Facts::ipv6`].
    pub addresses: Vec<String>,
    pub router: Option<String>,
    pub dns: Vec<String>,
    /// Mb/s.
    pub rate: Option<u32>,
    /// MHz.
    pub frequency: Option<u32>,
    pub hardware: Option<String>,
    pub interface: Option<String>,
    /// networkd's `.network` file for the link.
    pub file: Option<String>,
}

impl Facts {
    /// The IPv4 addresses, without their prefix.
    pub fn ipv4(&self) -> Vec<String> {
        self.ips(|ip| ip.is_ipv4())
    }

    /// The IPv6 addresses others can reach, without their prefix: the
    /// link-local one every interface has is left out.
    pub fn ipv6(&self) -> Vec<String> {
        self.ips(|ip| matches!(ip, IpAddr::V6(v6) if !v6.is_unicast_link_local()))
    }

    /// The address the status line shows: IPv4 first.
    pub fn address(&self) -> Option<String> {
        let first = |ips: Vec<String>| ips.into_iter().next();
        first(self.ipv4()).or_else(|| first(self.ipv6()))
    }

    fn ips(&self, keep: impl Fn(&IpAddr) -> bool) -> Vec<String> {
        self.addresses
            .iter()
            .filter_map(|address| bare(address).parse::<IpAddr>().ok())
            .filter(keep)
            .map(|ip| ip.to_string())
            .collect()
    }
}

fn device_facts(device: &Device) -> Facts {
    Facts {
        addresses: device.addresses.clone(),
        router: device.gateway.clone(),
        dns: device.dns.clone(),
        rate: device.bitrate,
        frequency: None,
        hardware: Some(device.hw_address.clone()).filter(|address| !address.is_empty()),
        interface: Some(device.interface.clone()),
        file: None,
    }
}

fn link_facts(link: &networkd::Link) -> Facts {
    Facts {
        addresses: link.addresses.clone(),
        // The IPv4 router when there is one, as the addresses lead with IPv4.
        router: link
            .gateways
            .iter()
            .find(|gateway| gateway.parse::<std::net::Ipv4Addr>().is_ok())
            .or(link.gateways.first())
            .cloned(),
        dns: link.dns.clone(),
        interface: Some(link.name.clone()),
        file: link.network_file.clone(),
        ..Facts::default()
    }
}

fn wifi_facts(state: &NetworkState, row: &WifiRow<'_>) -> Facts {
    match (&state.backend, row.source) {
        (Backend::Manager(manager), Source::Manager { ap, saved }) => {
            let device = manager.overview.devices.iter().find(|device| {
                device.path == ap.device
                    && saved.is_some_and(|saved| device.connection.as_deref() == Some(&saved.path))
            });
            Facts {
                frequency: Some(ap.frequency).filter(|frequency| *frequency > 0),
                ..device.map(device_facts).unwrap_or_default()
            }
        }
        (Backend::Iwd(iwd), Source::Iwd(network)) => {
            let device = iwd
                .wifi
                .iter()
                .flat_map(|wifi| &wifi.devices)
                .find(|device| device.path == network.device);
            let link = device.and_then(|device| {
                iwd.links
                    .iter()
                    .flatten()
                    .find(|link| link.name == device.name)
            });
            let diagnostics = device.and_then(|device| device.diagnostics.as_ref());
            Facts {
                rate: diagnostics.and_then(|diagnostics| diagnostics.bitrate),
                frequency: diagnostics.and_then(|diagnostics| diagnostics.frequency),
                interface: device.map(|device| device.name.clone()),
                ..link.map(link_facts).unwrap_or_default()
            }
        }
        _ => Facts::default(),
    }
}

/// A wired link.
#[derive(Clone, Debug)]
pub struct Wired<'a> {
    /// The kernel's name, such as `enp5s0`.
    pub interface: String,
    pub connected: bool,
    /// A cable is in.
    pub plugged: bool,
    pub facts: Facts,
    /// NetworkManager's profile in use.
    pub connection: Option<&'a Connection>,
}

/// Every Ethernet link, by interface name.
pub fn wired(state: &NetworkState) -> Vec<Wired<'_>> {
    let mut links: Vec<Wired<'_>> = match &state.backend {
        Backend::Manager(manager) => manager
            .overview
            .devices
            .iter()
            .filter(|device| device.kind == DeviceKind::Ethernet)
            .map(|device| Wired {
                interface: device.interface.clone(),
                connected: device.connected(),
                // 20: unavailable, which for Ethernet means no carrier.
                plugged: device.state != 20,
                facts: device_facts(device),
                connection: device
                    .connection
                    .as_deref()
                    .and_then(|path| manager.overview.connection(path)),
            })
            .collect(),
        Backend::Iwd(iwd) => iwd
            .links
            .iter()
            .flatten()
            .filter(|link| link.kind == "ether")
            .map(|link| Wired {
                interface: link.name.clone(),
                // The status's rule, so both name the same link.
                connected: link.usable(),
                plugged: link.has_carrier(),
                facts: link_facts(link),
                connection: None,
            })
            .collect(),
    };
    links.sort_by(|a, b| a.interface.cmp(&b.interface));
    links
}

/// What carries the primary connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carrier {
    Ethernet,
    /// Wi-Fi with this many signal bars.
    Wifi(u8),
}

/// Whether the primary connection reaches the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Internet,
    NoInternet,
    SignIn,
    /// Connected, reachability unmeasured (networkd) or unknown yet.
    Connected,
}

/// The line at the top of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Primary {
    pub carrier: Carrier,
    /// The Wi-Fi network's name; `None` for Ethernet.
    pub name: Option<String>,
    pub reach: Reach,
    /// The IPv4 address (IPv6 without one), without its prefix.
    pub address: Option<String>,
}

fn bare(address: &str) -> String {
    address.split('/').next().unwrap_or(address).to_owned()
}

/// The primary connection, `None` while nothing is connected: the one
/// NetworkManager names (`PrimaryConnection`); without one, or on networkd,
/// which names none, a connected wired link leads, as its lower route
/// metric carries traffic.
pub fn primary(state: &NetworkState) -> Option<Primary> {
    let reach = match &state.backend {
        Backend::Manager(manager) => match manager.overview.connectivity {
            Connectivity::Full => Reach::Internet,
            Connectivity::Portal => Reach::SignIn,
            Connectivity::Limited | Connectivity::None => Reach::NoInternet,
            Connectivity::Unknown | Connectivity::Connected => Reach::Connected,
        },
        Backend::Iwd(_) => Reach::Connected,
    };
    let wired_primary = |link: Wired<'_>| Primary {
        carrier: Carrier::Ethernet,
        name: None,
        reach,
        address: link.facts.address(),
    };
    let wifi_primary = |row: WifiRow<'_>| {
        let facts = wifi_facts(state, &row);
        Primary {
            carrier: Carrier::Wifi(row.bars()),
            reach,
            address: facts.address(),
            name: Some(row.name),
        }
    };
    // The profile NetworkManager routes through, by its active path.
    let named = match &state.backend {
        Backend::Manager(manager) => manager.overview.primary.as_deref().and_then(|primary| {
            manager
                .overview
                .connections
                .iter()
                .find(|connection| {
                    connection
                        .active
                        .as_ref()
                        .is_some_and(|(active, _)| active == primary)
                })
                .map(|connection| connection.path.as_str())
        }),
        Backend::Iwd(_) => None,
    };
    if let Some(profile) = named {
        if let Some(link) = wired(state)
            .into_iter()
            .find(|link| link.connected && link.connection.is_some_and(|c| c.path == profile))
        {
            return Some(wired_primary(link));
        }
        if let Some(row) = wifi_rows(state).into_iter().find(|row| {
            row.link.in_use()
                && matches!(row.source, Source::Manager { saved: Some(saved), .. } if saved.path == profile)
        }) {
            return Some(wifi_primary(row));
        }
    }
    if let Some(link) = wired(state).into_iter().find(|link| link.connected) {
        return Some(wired_primary(link));
    }
    let row = wifi_rows(state)
        .into_iter()
        .find(|row| row.link.in_use() && carries(state, row))?;
    Some(wifi_primary(row))
}

/// Whether a joined Wi-Fi network carries traffic. On iwd, as in the
/// Shell's status, only when networkd calls its interface usable (while
/// networkd reports links at all).
fn carries(state: &NetworkState, row: &WifiRow<'_>) -> bool {
    let (Backend::Iwd(iwd), Source::Iwd(network)) = (&state.backend, row.source) else {
        return true;
    };
    let Some(links) = &iwd.links else {
        return true;
    };
    iwd.wifi
        .iter()
        .flat_map(|wifi| &wifi.devices)
        .find(|device| device.path == network.device)
        .is_some_and(|device| {
            links
                .iter()
                .any(|link| link.name == device.name && link.usable())
        })
}

/// A link rate such as "866 Mb/s" or "1 Gb/s".
pub fn rate(mbps: u32) -> String {
    match mbps {
        0..1000 => format!("{mbps} Mb/s"),
        _ if mbps.is_multiple_of(1000) => format!("{} Gb/s", mbps / 1000),
        _ => format!("{:.1} Gb/s", f64::from(mbps) / 1000.0),
    }
}

/// A frequency's band, such as "5 GHz", and its channel.
pub fn band(frequency: u32) -> (&'static str, Option<u32>) {
    let band = match frequency {
        0..3000 => "2.4 GHz",
        3000..5925 => "5 GHz",
        _ => "6 GHz",
    };
    (band, channel(frequency))
}

/// The hotspot's network name before one is chosen, such as "Canopa-7F2A"
/// from the last two bytes of the Wi-Fi hardware address.
pub fn hotspot_name(hardware: &str) -> String {
    let digits: String = hardware
        .chars()
        .filter(char::is_ascii_hexdigit)
        .collect::<String>()
        .to_ascii_uppercase();
    match digits.len() {
        12 => format!("Canopa-{}", &digits[8..]),
        _ => "Canopa".into(),
    }
}

/// A hotspot password: 12 random letters and digits without look-alikes,
/// in groups of four for reading aloud.
pub fn hotspot_password() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut bytes = [0_u8; 12];
    if rustix::rand::getrandom(&mut bytes, rustix::rand::GetRandomFlags::empty()).is_err() {
        // Without the kernel's generator, the clock still varies per start.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = (nanos >> (index * 5)) as u8;
        }
    }
    let letters: Vec<char> = bytes
        .iter()
        .map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()]))
        .collect();
    letters
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// A QR code for `payload` as an SVG document: black modules on a white
/// square with the four-module quiet zone readers need, drawn without
/// smoothing so it stays sharp at any size. `None` when it does not fit.
pub fn qr_svg(payload: &str) -> Option<String> {
    const QUIET: usize = 4;
    let code = qrcode::QrCode::with_error_correction_level(payload, qrcode::EcLevel::M).ok()?;
    let width = code.width();
    let size = width + 2 * QUIET;
    let mut path = String::new();
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                path.push_str(&format!("M{} {}h1v1h-1z", x + QUIET, y + QUIET));
            }
        }
    }
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" shape-rendering="crispEdges"><rect width="{size}" height="{size}" fill="#fff"/><path d="{path}" fill="#000"/></svg>"##
    ))
}

/// A deep link to a Wi-Fi network: its name, its security when the caller
/// knows it (to tell apart networks sharing a name), and what to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkLink {
    pub ssid: String,
    pub security: Option<Security>,
    pub view: View,
}

/// A security as deep links name it: `open`, `personal` or `enterprise`.
pub fn parse_security(value: &str) -> Option<Security> {
    match value {
        "open" => Some(Security::Open),
        "personal" => Some(Security::Personal),
        "enterprise" => Some(Security::Enterprise),
        _ => None,
    }
}

/// What a deep link asks to see (`--view`, the `view` option).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The network's details subpage.
    #[default]
    Details,
    /// The list, with the network's join form open in its row.
    Join,
    /// The "Join other network…" form, with the network's name filled in
    /// when the link names one.
    Hidden,
}

impl View {
    /// `details`, `join` or `hidden`; anything else is the details.
    pub fn parse(value: &str) -> Self {
        match value {
            "join" => Self::Join,
            "hidden" => Self::Hidden,
            _ => Self::Details,
        }
    }
}

/// A subpage of the Network page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subpage {
    /// A Wi-Fi network's details.
    Wifi(WifiId),
    /// A wired link's details, by interface.
    Ethernet(String),
    /// A VPN's details, by UUID.
    Vpn(String),
    Hotspot,
    /// Saved Wi-Fi networks.
    Known,
}

/// Where a deep link leads once the networks are known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Route {
    pub subpage: Option<Subpage>,
    /// The row whose join form opens.
    pub join: Option<WifiId>,
    /// The hidden-network form opens.
    pub hidden: bool,
}

/// The page for `link`: the network's details when it is in range or
/// saved, its join form when it is in range and new; `None` while it is
/// neither. The security, when given, must match too. A network in range
/// wins over a saved one of the same name.
pub fn route(state: &NetworkState, link: &NetworkLink) -> Option<Route> {
    let matches = |id: &WifiId| {
        id.name() == link.ssid && link.security.is_none_or(|security| security == id.security)
    };
    let row = wifi_rows(state).into_iter().find(|row| matches(&row.id));
    match link.view {
        View::Details => {
            let id = row.map(|row| row.id).or_else(|| {
                saved_networks(state)
                    .into_iter()
                    .find(|saved| matches(&saved.id))
                    .map(|saved| saved.id)
            })?;
            Some(Route {
                subpage: Some(Subpage::Wifi(id)),
                ..Route::default()
            })
        }
        View::Join => {
            let row = row?;
            let join = matches!(
                row.click(),
                Click::Password | Click::Enterprise | Click::Provisioning
            )
            .then_some(row.id.clone());
            // A network that needs no form opens its row's own action: none.
            Some(Route {
                join,
                ..Route::default()
            })
        }
        // A hidden network is never listed: the form opens at once.
        View::Hidden => Some(Route {
            hidden: true,
            ..Route::default()
        }),
    }
}

/// How long a deep link waits for its network to appear in a scan.
pub const ROUTE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// What to do with a waiting deep link once a state arrives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteStep {
    /// The network is known: go there.
    Go(Route),
    /// Not yet: a scan may still find it.
    Wait,
    /// Give up and show the list.
    List,
}

/// The next step for a deep link that has waited `waited`, `scanned` saying
/// whether a scan finished since it arrived (iwd reports scans; with
/// NetworkManager only the wait limits it).
pub fn route_step(
    state: &NetworkState,
    link: &NetworkLink,
    waited: std::time::Duration,
    scanned: bool,
) -> RouteStep {
    match route(state, link) {
        Some(route) => RouteStep::Go(route),
        None if scanned || waited >= ROUTE_WAIT => RouteStep::List,
        None => RouteStep::Wait,
    }
}

/// Whether a station is scanning now (iwd).
pub fn scanning(state: &NetworkState) -> bool {
    match &state.backend {
        Backend::Iwd(iwd) => iwd
            .wifi
            .iter()
            .flat_map(|wifi| &wifi.devices)
            .any(|device| device.scanning),
        Backend::Manager(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{IwdState, ManagerState};
    use canopa_services::{network::manager::Overview, rfkill::Airplane};

    fn ap(name: &str, strength: u8, security: Security) -> AccessPoint {
        AccessPoint {
            path: format!("/ap/{name}"),
            device: "/wifi".into(),
            ssid: name.as_bytes().to_vec(),
            strength,
            security,
            active: false,
            frequency: 5180,
        }
    }

    fn saved(name: &str, active: Option<u32>) -> Connection {
        Connection {
            path: format!("/saved/{name}"),
            uuid: name.into(),
            id: name.into(),
            kind: ConnectionKind::Wifi {
                ssid: name.as_bytes().to_vec(),
                security: Security::Personal,
                hotspot: false,
                hidden: false,
            },
            autoconnect: true,
            metered: Default::default(),
            ipv4: Default::default(),
            ipv6: Default::default(),
            proxy: Default::default(),
            active: active.map(|state| (format!("/active/{name}"), state)),
        }
    }

    fn manager(access_points: Vec<AccessPoint>, connections: Vec<Connection>) -> NetworkState {
        NetworkState {
            backend: Backend::Manager(ManagerState {
                overview: Overview {
                    connectivity: Connectivity::Full,
                    access_points,
                    connections,
                    ..Default::default()
                },
                question: None,
                agent: true,
            }),
            airplane: Airplane::default(),
        }
    }

    fn names(rows: &[WifiRow<'_>]) -> Vec<String> {
        rows.iter().map(|row| row.name.clone()).collect()
    }

    #[test]
    fn connected_networks_lead_then_saved_ones_then_the_strongest() {
        let state = manager(
            vec![
                ap("Strong", 90, Security::Personal),
                ap("Saved", 40, Security::Personal),
                ap("Home", 30, Security::Personal),
                ap("Weak", 20, Security::Open),
                ap("Strong", 50, Security::Personal),
            ],
            vec![saved("Saved", None), saved("Home", Some(2))],
        );
        let rows = wifi_rows(&state);
        // The second "Strong" access point is the same network.
        assert_eq!(names(&rows), ["Home", "Saved", "Strong", "Weak"]);
        assert_eq!(rows[0].link, Link::Connected);
        assert_eq!(rows[1].link, Link::Saved);
    }

    #[test]
    fn rows_beyond_the_first_eight_wait_behind_show_more_unless_one_is_joined() {
        let state = manager(
            (0..11_u8)
                .map(|index| ap(&format!("Net {index}"), 90 - index, Security::Personal))
                .collect(),
            vec![],
        );
        let rows = wifi_rows(&state);
        assert_eq!(shown(&rows, false, None), SHOWN);
        assert_eq!(shown(&rows, true, None), 11);
        let net = |name: &str| WifiId::new(name.as_bytes(), Security::Personal);
        assert_eq!(shown(&rows, false, Some(&net("Net 2"))), SHOWN);
        assert_eq!(shown(&rows, false, Some(&net("Net 10"))), 11);
        assert_eq!(shown(&rows[..5], false, None), 5);
    }

    #[test]
    fn a_click_connects_known_or_open_networks_and_asks_new_ones_inside_the_row() {
        let state = manager(
            vec![
                ap("Home", 90, Security::Personal),
                ap("Atelier", 80, Security::Personal),
                ap("Cafe", 70, Security::Open),
                ap("Neighbour", 60, Security::Personal),
                ap("eduroam", 50, Security::Enterprise),
            ],
            vec![saved("Home", Some(2)), saved("Atelier", None)],
        );
        let clicks: Vec<_> = wifi_rows(&state)
            .iter()
            .map(|row| (row.name.clone(), row.click()))
            .collect();
        assert_eq!(
            clicks,
            [
                ("Home".into(), Click::Details),
                ("Atelier".into(), Click::Connect),
                ("Cafe".into(), Click::Connect),
                ("Neighbour".into(), Click::Password),
                ("eduroam".into(), Click::Enterprise),
            ]
        );
        // iwd joins enterprise networks only from a provisioning file.
        let network = iwd::Network {
            path: "/n".into(),
            device: "/d".into(),
            name: "eduroam".into(),
            kind: "8021x".into(),
            strength: 50,
            connected: false,
            known: None,
        };
        let state = NetworkState {
            backend: Backend::Iwd(IwdState {
                wifi: Some(iwd::Overview {
                    networks: vec![network],
                    ..Default::default()
                }),
                links: None,
            }),
            airplane: Airplane::default(),
        };
        assert_eq!(wifi_rows(&state)[0].click(), Click::Provisioning);
    }

    #[test]
    fn a_portal_or_an_activating_profile_shows_on_its_row() {
        let mut state = manager(
            vec![
                ap("Lumen", 90, Security::Open),
                ap("Home", 80, Security::Personal),
            ],
            vec![saved("Home", Some(1))],
        );
        assert_eq!(wifi_rows(&state)[0].link, Link::Connecting);
        let wifi = |connectivity| Device {
            path: "/wifi".into(),
            interface: "wlan0".into(),
            kind: DeviceKind::Wifi,
            state: 100,
            connection: Some("/saved/Home".into()),
            addresses: vec!["192.168.1.34/24".into()],
            gateway: None,
            dns: Vec::new(),
            hw_address: String::new(),
            bitrate: None,
            connectivity,
        };
        if let Backend::Manager(manager) = &mut state.backend {
            manager.overview.connections = vec![saved("Home", Some(2))];
            manager.overview.connectivity = Connectivity::Portal;
            manager.overview.devices = vec![wifi(Connectivity::Portal)];
        }
        assert_eq!(wifi_rows(&state)[0].link, Link::SignIn);
        assert_eq!(primary(&state).unwrap().reach, Reach::SignIn);
        // The machine reaches the internet (say through Ethernet) while this
        // Wi-Fi link does not: the row says so; the opposite stays quiet.
        if let Backend::Manager(manager) = &mut state.backend {
            manager.overview.connectivity = Connectivity::Full;
            manager.overview.devices = vec![wifi(Connectivity::Limited)];
        }
        assert_eq!(wifi_rows(&state)[0].link, Link::NoInternet);
        // Joined without internet is still joined: its details disconnect.
        assert_eq!(Link::NoInternet.action(), LinkAction::Disconnect);
        assert_eq!(Link::Saved.action(), LinkAction::Connect);
        if let Backend::Manager(manager) = &mut state.backend {
            manager.overview.connectivity = Connectivity::Portal;
            manager.overview.devices = vec![wifi(Connectivity::Full)];
        }
        assert_eq!(wifi_rows(&state)[0].link, Link::Connected);
    }

    #[test]
    fn deep_links_open_details_or_a_join_row_and_fall_back_to_the_list() {
        let state = manager(
            vec![
                ap("Home", 90, Security::Personal),
                ap("Neighbour", 60, Security::Personal),
                ap("eduroam", 50, Security::Enterprise),
            ],
            vec![saved("Home", Some(2)), saved("Hotel", None)],
        );
        let id = |name: &str, security| WifiId::new(name.as_bytes(), security);
        let link = |name: &str, security, view| NetworkLink {
            ssid: name.into(),
            security,
            view,
        };
        let details =
            |name: &str| route(&state, &link(name, None, View::Details)).and_then(|r| r.subpage);
        assert_eq!(
            details("Home"),
            Some(Subpage::Wifi(id("Home", Security::Personal)))
        );
        // Saved but out of range still has details.
        assert_eq!(
            details("Hotel"),
            Some(Subpage::Wifi(id("Hotel", Security::Personal)))
        );
        assert_eq!(route(&state, &link("Elsewhere", None, View::Details)), None);
        // A security that does not match is not this network.
        assert_eq!(
            route(&state, &link("Home", Some(Security::Open), View::Details)),
            None
        );
        let join = |name: &str| route(&state, &link(name, None, View::Join));
        assert_eq!(
            join("eduroam").and_then(|r| r.join),
            Some(id("eduroam", Security::Enterprise))
        );
        assert_eq!(
            join("Neighbour").and_then(|r| r.join),
            Some(id("Neighbour", Security::Personal))
        );
        // Already connected: the list, with nothing to join.
        assert_eq!(join("Home"), Some(Route::default()));
        // Not in range yet: wait for a scan.
        assert_eq!(join("Hotel"), None);
        assert_eq!(View::parse("join"), View::Join);
        assert_eq!(View::parse("future"), View::Details);
        assert_eq!(View::parse("hidden"), View::Hidden);
        assert_eq!(
            route(&state, &link("", None, View::Hidden)),
            Some(Route {
                hidden: true,
                ..Route::default()
            })
        );
    }

    #[test]
    fn a_deep_link_waits_for_its_network_until_a_scan_or_the_time_runs_out() {
        use std::time::Duration;
        let early = manager(vec![ap("Home", 90, Security::Personal)], vec![]);
        let link = NetworkLink {
            ssid: "eduroam".into(),
            security: Some(Security::Enterprise),
            view: View::Join,
        };
        let step =
            |state: &NetworkState, waited, scanned| route_step(state, &link, waited, scanned);
        assert_eq!(step(&early, Duration::ZERO, false), RouteStep::Wait);
        assert_eq!(step(&early, Duration::ZERO, true), RouteStep::List);
        assert_eq!(step(&early, ROUTE_WAIT, false), RouteStep::List);
        let scanned = manager(
            vec![
                ap("Home", 90, Security::Personal),
                ap("eduroam", 50, Security::Enterprise),
            ],
            vec![],
        );
        assert_eq!(
            step(&scanned, Duration::from_secs(2), false),
            RouteStep::Go(Route {
                subpage: None,
                join: Some(WifiId::new(*b"eduroam", Security::Enterprise)),
                hidden: false,
            })
        );
    }

    #[test]
    fn networks_sharing_a_name_keep_their_own_identity() {
        let state = manager(
            vec![
                ap("Twin", 90, Security::Open),
                ap("Twin", 80, Security::Personal),
            ],
            vec![saved("Twin", None)],
        );
        let rows = wifi_rows(&state);
        assert_eq!(rows.len(), 2);
        // The saved (personal) one leads and connects; the open one too, as
        // it needs no password; each by its own access point.
        let personal = WifiId::new(*b"Twin", Security::Personal);
        let open = WifiId::new(*b"Twin", Security::Open);
        assert_eq!(rows[0].id, personal);
        assert_eq!(rows[1].id, open);
        assert_ne!(personal.control(), open.control());
        let Source::Manager { ap, saved } = rows[1].source else {
            panic!("NetworkManager rows");
        };
        assert_eq!(ap.security, Security::Open);
        assert!(saved.is_none());
        // A deep link with a security picks its twin.
        let link = NetworkLink {
            ssid: "Twin".into(),
            security: Some(Security::Open),
            view: View::Details,
        };
        assert_eq!(
            route(&state, &link).and_then(|route| route.subpage),
            Some(Subpage::Wifi(open.clone()))
        );
        let details = wifi_details(&state, &open).unwrap();
        assert!(details.saved.is_none());
        assert_eq!(details.row.unwrap().security, Security::Open);
        assert!(wifi_details(&state, &personal).unwrap().saved.is_some());
    }

    #[test]
    fn the_known_networks_list_includes_those_out_of_range() {
        let state = manager(
            vec![ap("Home", 90, Security::Personal)],
            vec![saved("Home", Some(2)), saved("Hotel", None)],
        );
        let saved: Vec<_> = saved_networks(&state)
            .iter()
            .map(|row| (row.name.clone(), row.strength))
            .collect();
        assert_eq!(saved, [("Home".into(), Some(90)), ("Hotel".into(), None)]);
    }

    #[test]
    fn the_status_line_follows_network_managers_primary_connection() {
        let mut state = manager(
            vec![ap("Home", 90, Security::Personal)],
            vec![saved("Home", Some(2))],
        );
        let device = |kind, path: &str, connection: &str| Device {
            path: path.into(),
            interface: path.trim_start_matches('/').into(),
            kind,
            state: 100,
            connection: Some(connection.into()),
            addresses: Vec::new(),
            gateway: None,
            dns: Vec::new(),
            hw_address: String::new(),
            bitrate: None,
            connectivity: Connectivity::Full,
        };
        let Backend::Manager(manager) = &mut state.backend else {
            unreachable!();
        };
        let mut wired = saved("Wired", Some(2));
        wired.kind = ConnectionKind::Ethernet;
        manager.overview.connections.push(wired);
        manager.overview.devices = vec![
            device(DeviceKind::Ethernet, "/eth", "/saved/Wired"),
            device(DeviceKind::Wifi, "/wifi", "/saved/Home"),
        ];
        // NetworkManager routes through Wi-Fi though a cable is in.
        manager.overview.primary = Some("/active/Home".into());
        assert_eq!(primary(&state).unwrap().carrier, Carrier::Wifi(4));
        // Without a primary, the wired link leads.
        if let Backend::Manager(manager) = &mut state.backend {
            manager.overview.primary = None;
        }
        assert_eq!(primary(&state).unwrap().carrier, Carrier::Ethernet);
    }

    #[test]
    fn on_iwd_the_joined_sighting_wins_and_counts_only_on_a_usable_interface() {
        use canopa_services::network::networkd;
        let device = |path: &str, name: &str| iwd::Device {
            path: path.into(),
            name: name.into(),
            powered: true,
            state: Some("connected".into()),
            scanning: false,
            diagnostics: None,
        };
        let sighting = |device: &str, strength, connected| iwd::Network {
            path: format!("{device}/home"),
            device: device.into(),
            name: "Home".into(),
            kind: "psk".into(),
            strength,
            connected,
            known: Some("/known/home".into()),
        };
        let wlan1 = |operational: &str, online: &str| networkd::Link {
            name: "wlan1".into(),
            kind: "wlan".into(),
            operational: operational.into(),
            online: online.into(),
            ..Default::default()
        };
        let mut state = NetworkState {
            backend: Backend::Iwd(IwdState {
                wifi: Some(iwd::Overview {
                    devices: vec![device("/wlan0", "wlan0"), device("/wlan1", "wlan1")],
                    // The idle adapter sees it stronger than the joined one.
                    networks: vec![sighting("/wlan0", 90, false), sighting("/wlan1", 60, true)],
                    known: Vec::new(),
                }),
                links: Some(vec![wlan1("routable", "online")]),
            }),
            airplane: Airplane::default(),
        };
        let rows = wifi_rows(&state);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].link, Link::Connected);
        assert_eq!(primary(&state).unwrap().name.as_deref(), Some("Home"));
        // Associated, but its interface carries no traffic yet.
        if let Backend::Iwd(iwd) = &mut state.backend {
            iwd.links = Some(vec![wlan1("carrier", "offline")]);
        }
        assert_eq!(primary(&state), None);
    }

    #[test]
    fn rates_bands_and_hotspot_defaults_read_naturally() {
        assert_eq!(rate(866), "866 Mb/s");
        assert_eq!(rate(1000), "1 Gb/s");
        assert_eq!(rate(2500), "2.5 Gb/s");
        assert_eq!(band(5180), ("5 GHz", Some(36)));
        assert_eq!(band(2437), ("2.4 GHz", Some(6)));
        assert_eq!(hotspot_name("f4:ca:e5:10:7f:2a"), "Canopa-7F2A");
        assert_eq!(hotspot_name(""), "Canopa");
        let password = hotspot_password();
        assert_eq!(password.len(), 14);
        assert_ne!(password, hotspot_password());
    }

    #[test]
    fn qr_codes_draw_every_module_inside_a_white_quiet_zone() {
        let payload = canopa_services::network::wifi_qr_payload(
            "Home",
            Security::Personal,
            Some("home password"),
            false,
        );
        let code =
            qrcode::QrCode::with_error_correction_level(&payload, qrcode::EcLevel::M).unwrap();
        let svg = qr_svg(&payload).unwrap();
        let size = code.width() + 8;
        assert!(svg.contains(&format!(r#"viewBox="0 0 {size} {size}""#)));
        assert!(svg.contains(r##"fill="#fff""##));
        let dark = code
            .to_colors()
            .iter()
            .filter(|color| **color == qrcode::Color::Dark)
            .count();
        assert_eq!(svg.matches('z').count(), dark);
        // The top-left finder pattern starts after the quiet zone.
        assert!(svg.contains("M4 4h1v1h-1z"));
        assert!(!svg.contains("M3 4h1"));
    }

    #[test]
    fn addresses_split_by_family_without_prefix_or_link_local() {
        let facts = Facts {
            addresses: vec![
                "fe80::1c2:3ff:fe04:506/64".into(),
                "192.168.1.34/24".into(),
                "2a01:e0a:1:2::34/64".into(),
            ],
            ..Facts::default()
        };
        assert_eq!(facts.ipv4(), ["192.168.1.34"]);
        assert_eq!(facts.ipv6(), ["2a01:e0a:1:2::34"]);
        assert_eq!(facts.address().as_deref(), Some("192.168.1.34"));
        let only_ipv6 = Facts {
            addresses: vec!["fe80::1/64".into(), "2a01:e0a:1:2::34/64".into()],
            ..Facts::default()
        };
        assert_eq!(only_ipv6.address().as_deref(), Some("2a01:e0a:1:2::34"));
    }
}
