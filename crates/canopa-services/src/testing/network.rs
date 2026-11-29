//! A fake NetworkManager with settings, devices and a secret agent manager,
//! for network settings pages, the status observer and the Wi-Fi backend.
//!
//! [`FakeNetworkManager::serve`] starts with a connected Ethernet device
//! (`eth0`, profile "Wired"), a Wi-Fi device (`wlan0`) seeing "Home"
//! (WPA-Personal, saved), "eduroam" (WPA-Enterprise) and "Cafe" (open), and
//! one plugin VPN profile ("Office VPN"). [`FakeNetworkManager::serve_demo`]
//! is a fuller home for screenshots; see its documentation.
//!
//! Requests change its state as NetworkManager would, closely enough for
//! clients: activation succeeds at once, a scan bumps `LastScan`, switching
//! Wi-Fi off drops the Wi-Fi connection, and each change emits a signal.
use super::TestBus;
use crate::network::manager::Settings;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};
use zbus::{
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const PATH: &str = "/org/freedesktop/NetworkManager";
pub const ETHERNET: &str = "/org/freedesktop/NetworkManager/Devices/1";
pub const WIFI: &str = "/org/freedesktop/NetworkManager/Devices/2";
pub const HOME: &str = "/org/freedesktop/NetworkManager/AccessPoint/1";
pub const EDUROAM: &str = "/org/freedesktop/NetworkManager/AccessPoint/2";
pub const CAFE: &str = "/org/freedesktop/NetworkManager/AccessPoint/3";
const SECRET_KEYS: [&str; 5] = [
    "psk",
    "password",
    "private-key",
    "private-key-password",
    "secrets",
];

fn path(value: &str) -> OwnedObjectPath {
    value.try_into().unwrap()
}

fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
    value.into().try_into().unwrap()
}

fn profile(id: &str, uuid: &str, kind: &str, extra: &[(&str, &[(&str, OwnedValue)])]) -> Settings {
    let mut settings: Settings = HashMap::from([(
        "connection".to_string(),
        HashMap::from([
            ("id".to_string(), owned(id.to_owned())),
            ("uuid".to_string(), owned(uuid.to_owned())),
            ("type".to_string(), owned(kind.to_owned())),
        ]),
    )]);
    for (name, values) in extra {
        settings.insert(
            (*name).into(),
            values
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.try_clone().unwrap()))
                .collect(),
        );
    }
    settings
}

/// A saved WPA-Personal network with its stored passphrase.
fn personal(id: &str, uuid: &str, psk: &str) -> Settings {
    profile(
        id,
        uuid,
        "802-11-wireless",
        &[
            (
                "802-11-wireless",
                &[("ssid", owned(id.as_bytes().to_vec()))],
            ),
            (
                "802-11-wireless-security",
                &[
                    ("key-mgmt", owned("wpa-psk")),
                    ("psk", owned(psk.to_owned())),
                ],
            ),
        ],
    )
}

fn clone_settings(settings: &Settings) -> Settings {
    settings
        .iter()
        .map(|(name, values)| {
            (
                name.clone(),
                values
                    .iter()
                    .map(|(key, value)| (key.clone(), value.try_clone().unwrap()))
                    .collect(),
            )
        })
        .collect()
}

fn main_text(settings: &Settings, key: &str) -> Option<String> {
    settings
        .get("connection")?
        .get(key)
        .and_then(|value| <&str>::try_from(value).ok())
        .map(str::to_owned)
}

/// One access point the Wi-Fi device sees.
#[derive(Clone, Copy)]
struct ApSeed {
    ssid: &'static str,
    flags: u32,
    wpa: u32,
    rsn: u32,
    strength: u8,
    /// MHz.
    frequency: u32,
    hw_address: &'static str,
    /// kbit/s.
    max_bitrate: u32,
}

fn ap_path(index: usize) -> String {
    format!("/org/freedesktop/NetworkManager/AccessPoint/{}", index + 1)
}

/// What clients did and what the fake holds.
#[derive(Default)]
pub struct State {
    pub wireless_enabled: bool,
    /// False simulates a hardware switch keeping Wi-Fi off.
    pub wireless_hardware_enabled: bool,
    /// Profiles by number, as `/org/freedesktop/NetworkManager/Settings/N`.
    pub connections: BTreeMap<u32, Settings>,
    /// Active connections by number: (profile number, device path).
    pub active: BTreeMap<u32, (u32, String)>,
    /// Method calls, as `Method profile-or-device`.
    pub calls: Vec<String>,
    /// The registered secret agent: its unique name.
    pub agent: Option<String>,
    /// The Wi-Fi device's `LastScan`, bumped by each `RequestScan`.
    pub last_scan: i64,
    /// Refuse `RequestScan` as NetworkManager does shortly after a scan.
    pub refuse_scans: bool,
    /// How long an activation takes before the fake answers (none by default;
    /// the demo takes a moment so clients show their progress).
    pub activation_delay: std::time::Duration,
    access_points: &'static [ApSeed],
    next: u32,
}

impl State {
    fn connection_number(&self, path: &str) -> Option<u32> {
        path.strip_prefix("/org/freedesktop/NetworkManager/Settings/")?
            .parse()
            .ok()
            .filter(|number| self.connections.contains_key(number))
    }

    /// The active connection on `device`, with its profile.
    fn active_on(&self, device: &str) -> Option<(u32, &Settings)> {
        let (number, (profile, _)) = self.active.iter().find(|(_, (_, on))| on == device)?;
        Some((*number, self.connections.get(profile)?))
    }

    /// The access point of the active Wi-Fi connection, as an index.
    fn active_access_point(&self) -> Option<usize> {
        let (_, settings) = self.active_on(WIFI)?;
        let wireless = settings.get("802-11-wireless")?;
        if wireless
            .get("mode")
            .and_then(|mode| <&str>::try_from(mode).ok())
            == Some("ap")
        {
            return None;
        }
        let ssid = wireless
            .get("ssid")
            .and_then(|ssid| <Vec<u8>>::try_from(ssid.try_clone().ok()?).ok())?;
        self.access_points
            .iter()
            .position(|ap| ap.ssid.as_bytes() == ssid)
    }

    /// The connection that carries the default route: wired first.
    fn primary(&self) -> Option<(u32, &Settings)> {
        self.active_on(ETHERNET).or_else(|| self.active_on(WIFI))
    }
}

type Shared = Arc<Mutex<State>>;

async fn changed(conn: &zbus::Connection) {
    if let Ok(emitter) = SignalEmitter::new(conn, PATH) {
        let _ = Manager::state_changed(&emitter, 70).await;
    }
}

fn connection_path(number: u32) -> String {
    format!("/org/freedesktop/NetworkManager/Settings/{number}")
}

fn active_path(number: u32) -> String {
    format!("/org/freedesktop/NetworkManager/ActiveConnection/{number}")
}

async fn activate(
    state: &Shared,
    server: &zbus::ObjectServer,
    connection: u32,
    device: String,
) -> OwnedObjectPath {
    // A demo takes a moment to join, so a client's progress shows.
    let delay = state.lock().unwrap().activation_delay;
    tokio::time::sleep(delay).await;
    let number = {
        let mut state = state.lock().unwrap();
        state.next += 1;
        let number = state.next;
        // One connection per device, as NetworkManager does.
        state
            .active
            .retain(|_, (_, on)| *on != device || device == "/");
        state.active.insert(number, (connection, device));
        number
    };
    server
        .at(
            active_path(number),
            Active {
                state: state.clone(),
                number,
            },
        )
        .await
        .unwrap();
    path(&active_path(number))
}

struct Manager(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.0.lock().unwrap().wireless_enabled
    }
    #[zbus(property)]
    fn set_wireless_enabled(&mut self, enabled: bool) {
        let mut state = self.0.lock().unwrap();
        state.wireless_enabled = enabled;
        state.calls.push(format!("WirelessEnabled {enabled}"));
        // Switching Wi-Fi off ends its connection.
        if !enabled {
            state.active.retain(|_, (_, on)| on != WIFI);
        }
    }
    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> bool {
        self.0.lock().unwrap().wireless_hardware_enabled
    }
    /// 4 (full) while any device is connected, otherwise 1 (none).
    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        if self.0.lock().unwrap().primary().is_some() {
            4
        } else {
            1
        }
    }
    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        self.0
            .lock()
            .unwrap()
            .active
            .keys()
            .map(|number| path(&active_path(*number)))
            .collect()
    }
    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        self.0
            .lock()
            .unwrap()
            .primary()
            .map_or_else(|| path("/"), |(number, _)| path(&active_path(number)))
    }
    #[zbus(property)]
    fn primary_connection_type(&self) -> String {
        self.0
            .lock()
            .unwrap()
            .primary()
            .and_then(|(_, settings)| main_text(settings, "type"))
            .unwrap_or_default()
    }
    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> {
        self.get_devices()
    }
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(ETHERNET), path(WIFI)]
    }
    async fn activate_connection(
        &self,
        connection: OwnedObjectPath,
        device: OwnedObjectPath,
        _specific: OwnedObjectPath,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let number = {
            let mut state = self.0.lock().unwrap();
            state.calls.push(format!("Activate {connection}"));
            state
                .connection_number(connection.as_str())
                .ok_or_else(|| zbus::fdo::Error::UnknownObject("no such connection".into()))?
        };
        let active = activate(&self.0, server, number, device.to_string()).await;
        changed(conn).await;
        Ok(active)
    }
    async fn add_and_activate_connection(
        &self,
        settings: Settings,
        device: OwnedObjectPath,
        _specific: OwnedObjectPath,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        let number = add(&self.0, server, settings, "AddAndActivate").await;
        let active = activate(&self.0, server, number, device.to_string()).await;
        changed(conn).await;
        Ok((path(&connection_path(number)), active))
    }
    /// As the Wi-Fi backend uses it: `persist` = `memory` keeps the profile
    /// unsaved until the client calls `Save`.
    async fn add_and_activate_connection2(
        &self,
        settings: Settings,
        device: OwnedObjectPath,
        _specific: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<(
        OwnedObjectPath,
        OwnedObjectPath,
        HashMap<String, OwnedValue>,
    )> {
        let number = add(&self.0, server, settings, "AddAndActivate2").await;
        let active = activate(&self.0, server, number, device.to_string()).await;
        changed(conn).await;
        Ok((path(&connection_path(number)), active, HashMap::new()))
    }
    async fn deactivate_connection(
        &self,
        active: OwnedObjectPath,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        {
            let mut state = self.0.lock().unwrap();
            state.calls.push(format!("Deactivate {active}"));
            let number = active
                .as_str()
                .rsplit('/')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            if state.active.remove(&number).is_none() {
                return Err(zbus::fdo::Error::UnknownObject("not active".into()));
            }
        }
        changed(conn).await;
        Ok(())
    }
    #[zbus(signal)]
    async fn state_changed(emitter: &SignalEmitter<'_>, state: u32) -> zbus::Result<()>;
}

async fn add(state: &Shared, server: &zbus::ObjectServer, settings: Settings, call: &str) -> u32 {
    let number = {
        let mut state = state.lock().unwrap();
        state.next += 1;
        let number = state.next;
        let id = main_text(&settings, "id").unwrap_or_default();
        state.calls.push(format!("{call} {id}"));
        state.connections.insert(number, settings);
        number
    };
    server
        .at(
            connection_path(number),
            Profile {
                state: state.clone(),
                number,
            },
        )
        .await
        .unwrap();
    number
}

struct SettingsObject(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
impl SettingsObject {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        self.0
            .lock()
            .unwrap()
            .connections
            .keys()
            .map(|number| path(&connection_path(*number)))
            .collect()
    }
    async fn add_connection(
        &self,
        settings: Settings,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> OwnedObjectPath {
        let number = add(&self.0, server, settings, "Add").await;
        changed(conn).await;
        path(&connection_path(number))
    }
}

struct Profile {
    state: Shared,
    number: u32,
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Profile {
    fn get_settings(&self) -> zbus::fdo::Result<Settings> {
        let state = self.state.lock().unwrap();
        let mut settings = clone_settings(
            state
                .connections
                .get(&self.number)
                .ok_or_else(|| zbus::fdo::Error::UnknownObject("deleted".into()))?,
        );
        // NetworkManager never returns secrets here.
        for values in settings.values_mut() {
            values.retain(|key, _| !SECRET_KEYS.contains(&key.as_str()));
        }
        Ok(settings)
    }
    /// The stored secrets of one setting, as NetworkManager returns them to
    /// a client allowed to read them.
    fn get_secrets(&self, setting: &str) -> zbus::fdo::Result<Settings> {
        let state = self.state.lock().unwrap();
        let values = state
            .connections
            .get(&self.number)
            .and_then(|settings| settings.get(setting))
            .map(|values| {
                values
                    .iter()
                    .filter(|(key, _)| SECRET_KEYS.contains(&key.as_str()))
                    .map(|(key, value)| (key.clone(), value.try_clone().unwrap()))
                    .collect()
            })
            .unwrap_or_default();
        Ok(HashMap::from([(setting.to_owned(), values)]))
    }
    async fn update(
        &self,
        settings: Settings,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("Update {}", self.number));
            state.connections.insert(self.number, settings);
        }
        changed(conn).await;
        Ok(())
    }
    fn save(&self) {
        self.state
            .lock()
            .unwrap()
            .calls
            .push(format!("Save {}", self.number));
    }
    async fn delete(
        &self,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("Delete {}", self.number));
            state.connections.remove(&self.number);
            let number = self.number;
            state
                .active
                .retain(|_, (connection, _)| *connection != number);
        }
        let _ = server
            .remove::<Profile, _>(connection_path(self.number))
            .await;
        changed(conn).await;
        Ok(())
    }
}

struct Active {
    state: Shared,
    number: u32,
}

impl Active {
    fn profile(&self) -> Option<(u32, Settings)> {
        let state = self.state.lock().unwrap();
        let (connection, _) = state.active.get(&self.number)?;
        let settings = state.connections.get(connection)?;
        Some((*connection, clone_settings(settings)))
    }
    fn main(&self, key: &str) -> String {
        self.profile()
            .and_then(|(_, settings)| main_text(&settings, key))
            .unwrap_or_default()
    }
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn connection(&self) -> OwnedObjectPath {
        self.profile()
            .map_or_else(|| path("/"), |(number, _)| path(&connection_path(number)))
    }
    #[zbus(property)]
    fn state(&self) -> u32 {
        if self.profile().is_some() { 2 } else { 4 }
    }
    #[zbus(property)]
    fn id(&self) -> String {
        self.main("id")
    }
    #[zbus(property)]
    fn uuid(&self) -> String {
        self.main("uuid")
    }
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        self.main("type")
    }
    #[zbus(property)]
    fn vpn(&self) -> bool {
        matches!(self.main("type").as_str(), "vpn" | "wireguard")
    }
    #[zbus(signal, name = "StateChanged")]
    async fn activation_changed(
        emitter: &SignalEmitter<'_>,
        state: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

struct Device {
    state: Shared,
    path: &'static str,
    interface: &'static str,
    hw_address: &'static str,
    kind: u32,
}

impl Device {
    fn active(&self) -> Option<u32> {
        self.state
            .lock()
            .unwrap()
            .active_on(self.path)
            .map(|(number, _)| number)
    }
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    #[zbus(property)]
    fn interface(&self) -> &str {
        self.interface
    }
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        self.kind
    }
    #[zbus(property)]
    fn hw_address(&self) -> &str {
        self.hw_address
    }
    #[zbus(property)]
    fn managed(&self) -> bool {
        true
    }
    /// 100 activated, 30 disconnected, 20 unavailable (Wi-Fi switched off).
    #[zbus(property)]
    fn state(&self) -> u32 {
        if self.active().is_some() {
            100
        } else if self.kind == 2 && !self.state.lock().unwrap().wireless_enabled {
            20
        } else {
            30
        }
    }
    /// 4 (full) while connected, otherwise 0 (unknown).
    #[zbus(property)]
    fn ip4_connectivity(&self) -> u32 {
        if self.active().is_some() { 4 } else { 0 }
    }
    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        self.active()
            .map_or_else(|| path("/"), |number| path(&active_path(number)))
    }
    /// The saved profiles this device can use.
    #[zbus(property)]
    fn available_connections(&self) -> Vec<OwnedObjectPath> {
        let kind = if self.kind == 2 {
            "802-11-wireless"
        } else {
            "802-3-ethernet"
        };
        self.state
            .lock()
            .unwrap()
            .connections
            .iter()
            .filter(|(_, settings)| main_text(settings, "type").as_deref() == Some(kind))
            .map(|(number, _)| path(&connection_path(*number)))
            .collect()
    }
    #[zbus(property)]
    fn ip4_config(&self) -> OwnedObjectPath {
        if self.active().is_some() {
            path(&format!(
                "/org/freedesktop/NetworkManager/IP4Config/{}",
                self.kind
            ))
        } else {
            path("/")
        }
    }
    async fn disconnect(&self, #[zbus(connection)] conn: &zbus::Connection) {
        {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("Disconnect {}", self.interface));
            let device = self.path;
            state.active.retain(|_, (_, on)| on != device);
        }
        changed(conn).await;
    }
}

struct Wired;

#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wired")]
impl Wired {
    /// Mb/s.
    #[zbus(property)]
    fn speed(&self) -> u32 {
        1000
    }
    #[zbus(property)]
    fn carrier(&self) -> bool {
        true
    }
}

/// `RequestScan`'s refusal shortly after another scan.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.Device")]
enum DeviceError {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotAllowed(String),
}

struct Wireless(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn access_points(&self) -> Vec<OwnedObjectPath> {
        let state = self.0.lock().unwrap();
        if !state.wireless_enabled {
            return Vec::new();
        }
        (0..state.access_points.len())
            .map(|index| path(&ap_path(index)))
            .collect()
    }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        self.0
            .lock()
            .unwrap()
            .active_access_point()
            .map_or_else(|| path("/"), |index| path(&ap_path(index)))
    }
    /// kbit/s of the current link; 0 while disconnected.
    #[zbus(property)]
    fn bitrate(&self) -> u32 {
        let state = self.0.lock().unwrap();
        state
            .active_access_point()
            .map_or(0, |index| state.access_points[index].max_bitrate)
    }
    #[zbus(property)]
    fn last_scan(&self) -> i64 {
        self.0.lock().unwrap().last_scan
    }
    async fn request_scan(
        &self,
        _options: HashMap<String, OwnedValue>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> Result<(), DeviceError> {
        {
            let mut state = self.0.lock().unwrap();
            state.calls.push("RequestScan".into());
            if state.refuse_scans {
                return Err(DeviceError::NotAllowed("Scanning not allowed".into()));
            }
            state.last_scan += 1;
        }
        self.last_scan_changed(&emitter).await?;
        Ok(())
    }
}

struct AccessPoint(ApSeed);

#[zbus::interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl AccessPoint {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        self.0.ssid.as_bytes().to_vec()
    }
    #[zbus(property)]
    fn flags(&self) -> u32 {
        self.0.flags
    }
    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        self.0.wpa
    }
    #[zbus(property)]
    fn rsn_flags(&self) -> u32 {
        self.0.rsn
    }
    #[zbus(property)]
    fn strength(&self) -> u8 {
        self.0.strength
    }
    #[zbus(property)]
    fn frequency(&self) -> u32 {
        self.0.frequency
    }
    #[zbus(property)]
    fn hw_address(&self) -> &str {
        self.0.hw_address
    }
    #[zbus(property)]
    fn max_bitrate(&self) -> u32 {
        self.0.max_bitrate
    }
}

struct Ip4 {
    address: &'static str,
}

#[zbus::interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl Ip4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        vec![HashMap::from([
            ("address".to_string(), owned(self.address)),
            ("prefix".to_string(), owned(24u32)),
        ])]
    }
    #[zbus(property)]
    fn gateway(&self) -> &str {
        "192.168.1.1"
    }
    #[zbus(property)]
    fn nameserver_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        vec![HashMap::from([(
            "address".to_string(),
            owned("192.168.1.1"),
        )])]
    }
}

struct AgentManager(Shared);

#[zbus::interface(name = "org.freedesktop.NetworkManager.AgentManager")]
impl AgentManager {
    fn register(&self, _identifier: &str, #[zbus(header)] header: zbus::message::Header<'_>) {
        self.0.lock().unwrap().agent = header.sender().map(|sender| sender.to_string());
    }
    fn unregister(&self) {
        self.0.lock().unwrap().agent = None;
    }
}

/// The fake. Close [`FakeNetworkManager::connection`] to simulate it leaving.
pub struct FakeNetworkManager {
    pub connection: zbus::Connection,
    pub state: Shared,
}

/// The "Wired" profile's settings path.
pub const WIRED: &str = "/org/freedesktop/NetworkManager/Settings/1";
/// The saved "Home" Wi-Fi profile.
pub const HOME_PROFILE: &str = "/org/freedesktop/NetworkManager/Settings/2";
/// The "Office VPN" OpenVPN profile.
pub const VPN: &str = "/org/freedesktop/NetworkManager/Settings/3";

/// WPA2-Personal: pairwise and group CCMP with PSK key management.
const WPA2: u32 = 0x188;

const ACCESS_POINTS: [ApSeed; 3] = [
    ApSeed {
        ssid: "Home",
        flags: 1,
        wpa: 0,
        rsn: 0x100,
        strength: 80,
        frequency: 5180,
        hw_address: "52:54:00:00:00:01",
        max_bitrate: 866_700,
    },
    ApSeed {
        ssid: "eduroam",
        flags: 1,
        wpa: 0,
        rsn: 0x200,
        strength: 60,
        frequency: 5240,
        hw_address: "52:54:00:00:00:02",
        max_bitrate: 400_000,
    },
    ApSeed {
        ssid: "Cafe",
        flags: 0,
        wpa: 0,
        rsn: 0,
        strength: 40,
        frequency: 2437,
        hw_address: "52:54:00:00:00:03",
        max_bitrate: 144_400,
    },
];

const DEMO_ACCESS_POINTS: [ApSeed; 7] = [
    ApSeed {
        ssid: "Home",
        flags: 1,
        wpa: 0,
        rsn: WPA2,
        strength: 88,
        frequency: 5180,
        hw_address: "f4:ca:e5:10:20:30",
        max_bitrate: 866_700,
    },
    ApSeed {
        ssid: "Atelier",
        flags: 1,
        wpa: WPA2,
        rsn: 0,
        strength: 68,
        frequency: 5500,
        hw_address: "f4:ca:e5:10:20:31",
        max_bitrate: 400_000,
    },
    ApSeed {
        ssid: "Cafe Lumen",
        flags: 0,
        wpa: 0,
        rsn: 0,
        strength: 60,
        frequency: 2437,
        hw_address: "a0:63:91:44:55:66",
        max_bitrate: 144_400,
    },
    ApSeed {
        ssid: "eduroam",
        flags: 1,
        wpa: 0,
        rsn: 0x288,
        strength: 45,
        frequency: 5260,
        hw_address: "00:1a:1e:77:88:99",
        max_bitrate: 400_000,
    },
    ApSeed {
        ssid: "Neighbour",
        flags: 1,
        wpa: WPA2,
        rsn: 0,
        strength: 40,
        frequency: 2462,
        hw_address: "34:27:92:ab:cd:ef",
        max_bitrate: 144_400,
    },
    ApSeed {
        ssid: "Freebox-3A7C21",
        flags: 1,
        wpa: 0,
        rsn: WPA2,
        strength: 22,
        frequency: 2412,
        hw_address: "e4:9e:12:3a:7c:21",
        max_bitrate: 144_400,
    },
    ApSeed {
        ssid: "DIRECT-48-LaserJet",
        flags: 1,
        wpa: 0,
        rsn: WPA2,
        strength: 15,
        frequency: 2437,
        hw_address: "fa:da:0c:48:00:01",
        max_bitrate: 72_200,
    },
];

/// What a fake starts with.
struct Seed {
    /// Numbered from 1 in this order.
    profiles: Vec<Settings>,
    /// Profile numbers connected at start, with their device.
    active: &'static [(u32, &'static str)],
    access_points: &'static [ApSeed],
}

impl FakeNetworkManager {
    pub async fn serve(bus: &TestBus) -> Self {
        Self::serve_with(
            bus,
            Seed {
                profiles: vec![
                    profile(
                        "Wired",
                        "11111111-1111-4111-8111-111111111111",
                        "802-3-ethernet",
                        &[("ipv4", &[("method", owned("auto"))])],
                    ),
                    personal(
                        "Home",
                        "22222222-2222-4222-8222-222222222222",
                        "stored-secret",
                    ),
                    profile(
                        "Office VPN",
                        "33333333-3333-4333-8333-333333333333",
                        "vpn",
                        &[(
                            "vpn",
                            &[(
                                "service-type",
                                owned("org.freedesktop.NetworkManager.openvpn"),
                            )],
                        )],
                    ),
                ],
                active: &[(1, ETHERNET)],
                access_points: &ACCESS_POINTS,
            },
        )
        .await
    }

    /// A home for screenshots. Ethernet `eth0` is connected ("Wired", 1 Gb/s,
    /// 192.168.1.20/24, gateway and DNS 192.168.1.1) and Wi-Fi `wlan0` is
    /// connected to "Home" (WPA2, 5 GHz channel 36, strong, 192.168.1.34/24).
    /// In range: "Atelier" (saved, WPA, 5 GHz), "Cafe Lumen" (open),
    /// "eduroam" (enterprise), "Neighbour", "Freebox-3A7C21" and
    /// "DIRECT-48-LaserJet" (WPA), strongest first, for 4, 3, 3, 2, 2, 1 and 1
    /// bars of [`crate::network::signal_bars`] with "Home" first. "Hotel
    /// Mistral" is saved but out of range, and the WireGuard VPN "Office" is
    /// inactive. Saved passwords are `<name> password` in lower case.
    pub async fn serve_demo(bus: &TestBus) -> Self {
        let fake = Self::serve_with(
            bus,
            Seed {
                profiles: vec![
                    profile(
                        "Wired",
                        "11111111-1111-4111-8111-111111111111",
                        "802-3-ethernet",
                        &[("ipv4", &[("method", owned("auto"))])],
                    ),
                    personal(
                        "Home",
                        "22222222-2222-4222-8222-222222222222",
                        "home password",
                    ),
                    personal(
                        "Atelier",
                        "44444444-4444-4444-8444-444444444444",
                        "atelier password",
                    ),
                    personal(
                        "Hotel Mistral",
                        "55555555-5555-4555-8555-555555555555",
                        "hotel mistral password",
                    ),
                    profile(
                        "Office",
                        "66666666-6666-4666-8666-666666666666",
                        "wireguard",
                        &[
                            (
                                "wireguard",
                                &[(
                                    "private-key",
                                    owned("yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk="),
                                )],
                            ),
                            ("ipv4", &[("method", owned("manual"))]),
                        ],
                    ),
                ],
                active: &[(1, ETHERNET), (2, WIFI)],
                access_points: &DEMO_ACCESS_POINTS,
            },
        )
        .await;
        fake.state.lock().unwrap().activation_delay = std::time::Duration::from_millis(1500);
        fake
    }

    async fn serve_with(bus: &TestBus, seed: Seed) -> Self {
        let connection = bus.connect().await;
        let state: Shared = Arc::new(Mutex::new(State {
            wireless_enabled: true,
            wireless_hardware_enabled: true,
            access_points: seed.access_points,
            ..Default::default()
        }));
        let server = connection.object_server();
        for settings in seed.profiles {
            add(&state, server, settings, "Seed").await;
        }
        for (profile, device) in seed.active {
            activate(&state, server, *profile, (*device).into()).await;
        }
        state.lock().unwrap().calls.clear();
        server.at(PATH, Manager(state.clone())).await.unwrap();
        server
            .at(
                "/org/freedesktop/NetworkManager/Settings",
                SettingsObject(state.clone()),
            )
            .await
            .unwrap();
        server
            .at(
                "/org/freedesktop/NetworkManager/AgentManager",
                AgentManager(state.clone()),
            )
            .await
            .unwrap();
        for (path, interface, hw_address, kind) in [
            (ETHERNET, "eth0", "52:54:00:12:34:56", 1),
            (WIFI, "wlan0", "3c:22:fb:a1:b2:c3", 2),
        ] {
            server
                .at(
                    path,
                    Device {
                        state: state.clone(),
                        path,
                        interface,
                        hw_address,
                        kind,
                    },
                )
                .await
                .unwrap();
        }
        server.at(ETHERNET, Wired).await.unwrap();
        server.at(WIFI, Wireless(state.clone())).await.unwrap();
        for (index, ap) in seed.access_points.iter().enumerate() {
            server.at(ap_path(index), AccessPoint(*ap)).await.unwrap();
        }
        for (kind, address) in [(1, "192.168.1.20"), (2, "192.168.1.34")] {
            server
                .at(
                    format!("/org/freedesktop/NetworkManager/IP4Config/{kind}"),
                    Ip4 { address },
                )
                .await
                .unwrap();
        }
        connection
            .request_name("org.freedesktop.NetworkManager")
            .await
            .unwrap();
        Self { connection, state }
    }

    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }

    /// The stored settings of the profile with this connection id.
    pub fn profile(&self, id: &str) -> Option<Settings> {
        let state = self.state.lock().unwrap();
        state
            .connections
            .values()
            .find(|settings| main_text(settings, "id").as_deref() == Some(id))
            .map(clone_settings)
    }

    /// Ask the registered agent for `setting` of the profile `id`, as
    /// NetworkManager does while connecting.
    pub async fn ask_agent(
        &self,
        id: &str,
        setting: &str,
        hints: &[&str],
        flags: u32,
    ) -> zbus::Result<Settings> {
        let agent = self
            .state
            .lock()
            .unwrap()
            .agent
            .clone()
            .expect("an agent registered");
        let settings = self.profile(id).expect("the profile exists");
        let proxy = zbus::Proxy::new(
            &self.connection,
            agent,
            crate::network::secret_agent::AGENT_PATH,
            "org.freedesktop.NetworkManager.SecretAgent",
        )
        .await?;
        proxy
            .call(
                "GetSecrets",
                &(
                    settings,
                    path(WIRED),
                    setting,
                    hints
                        .iter()
                        .map(|hint| hint.to_string())
                        .collect::<Vec<_>>(),
                    flags,
                ),
            )
            .await
    }
}
