//! A fake iwd with an object manager and one station `wlan0` at [`DEVICE`].
//!
//! [`FakeIwd::serve`] sees "Home" (saved, connected), "Cafe" (open),
//! "Neighbour" (personal) and "eduroam" (enterprise) in range, and "Hotel"
//! saved but out of range. [`FakeIwd::serve_demo`] is a fuller home for
//! screenshots. A passphrase for a new network is asked from the client's
//! agent and recorded in [`FakeIwd::calls`], like every method the fake
//! serves. `Scan` sets `Scanning` until the scan ends, as iwd does, and
//! refuses a second scan meanwhile with `net.connman.iwd.InProgress`.
//!
//! [`FakeNetworkd`] answers systemd-networkd's `Describe`, `ListLinks` and
//! link states for the same tests.
use super::TestBus;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use zbus::{
    fdo,
    object_server::{ObjectServer, SignalEmitter},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub const DEVICE: &str = "/net/connman/iwd/0/4";
/// How long a fake scan runs.
pub const SCAN: Duration = Duration::from_millis(50);

/// A network's object path under the station, as iwd names it.
pub fn network_path(name: &str, kind: &str) -> String {
    format!("{DEVICE}/{}_{kind}", hex(name))
}

/// A saved network's object path.
pub fn known_path(name: &str, kind: &str) -> String {
    format!("/net/connman/iwd/{}_{kind}", hex(name))
}

fn hex(name: &str) -> String {
    name.bytes().map(|byte| format!("{byte:02x}")).collect()
}

fn path(value: &str) -> OwnedObjectPath {
    value.try_into().unwrap()
}

/// A network in range: name, type, signal in 100 × dBm, frequency in MHz.
type InRange = (&'static str, &'static str, i16, u32);

#[derive(Default)]
pub struct State {
    pub powered: bool,
    /// The connected network's name.
    pub connected: Option<String>,
    /// Saved networks: name, type, auto-connect.
    pub known: Vec<(String, String, bool)>,
    /// The registered agent: its owner and path.
    pub agent: Option<(String, OwnedObjectPath)>,
    pub calls: Vec<String>,
    pub scanning: bool,
    /// Strongest first.
    networks: &'static [InRange],
}

impl State {
    /// The connected network's path, type and frequency.
    fn connected_network(&self) -> Option<(String, Option<&InRange>)> {
        let name = self.connected.as_deref()?;
        let in_range = self.networks.iter().find(|network| network.0 == name);
        let kind = in_range.map(|network| network.1).or_else(|| {
            self.known
                .iter()
                .find(|known| known.0 == name)
                .map(|known| known.1.as_str())
        });
        Some((network_path(name, kind.unwrap_or("psk")), in_range))
    }
}

type Shared = Arc<Mutex<State>>;

struct Agents(Shared);
#[zbus::interface(name = "net.connman.iwd.AgentManager")]
impl Agents {
    fn register_agent(
        &self,
        agent: OwnedObjectPath,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        self.0.lock().unwrap().agent = Some((header.sender().unwrap().to_string(), agent));
    }
    fn unregister_agent(&self, agent: OwnedObjectPath) {
        let mut state = self.0.lock().unwrap();
        if state
            .agent
            .as_ref()
            .is_some_and(|(_, current)| *current == agent)
        {
            state.agent = None;
        }
    }
}

struct Device(Shared);
#[zbus::interface(name = "net.connman.iwd.Device")]
impl Device {
    #[zbus(property)]
    fn name(&self) -> &str {
        "wlan0"
    }
    #[zbus(property)]
    fn mode(&self) -> &str {
        "station"
    }
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.0.lock().unwrap().powered
    }
    #[zbus(property)]
    fn set_powered(&self, powered: bool) {
        let mut state = self.0.lock().unwrap();
        state.powered = powered;
        state.calls.push(format!("Powered {powered}"));
    }
}

/// Ask the client's agent for `network`'s passphrase.
async fn ask(conn: &zbus::Connection, state: &Shared, network: &str) -> fdo::Result<String> {
    let (owner, agent) = state
        .lock()
        .unwrap()
        .agent
        .clone()
        .ok_or_else(|| fdo::Error::Failed("no agent".into()))?;
    let agent = zbus::Proxy::new(conn, owner, agent, "net.connman.iwd.Agent").await?;
    Ok(agent.call("RequestPassphrase", &(path(network),)).await?)
}

/// Tell clients the station's connection changed.
async fn station_changed(server: &ObjectServer) -> fdo::Result<()> {
    let station = server.interface::<_, Station>(DEVICE).await?;
    let emitter = station.signal_emitter();
    let station = station.get().await;
    station.state_changed(emitter).await?;
    station.connected_network_changed(emitter).await?;
    Ok(())
}

/// Save and connect `name`, as iwd does once a connection succeeds.
async fn joined(server: &ObjectServer, state: &Shared, name: &str, kind: &str) -> fdo::Result<()> {
    let new = {
        let mut state = state.lock().unwrap();
        state.connected = Some(name.into());
        let new = !state.known.iter().any(|(known, ..)| known == name);
        if new {
            state.known.push((name.into(), kind.into(), true));
        }
        new
    };
    if new {
        server
            .at(
                known_path(name, kind),
                Known {
                    name: name.into(),
                    kind: kind.into(),
                    state: state.clone(),
                },
            )
            .await?;
    }
    station_changed(server).await
}

/// iwd's own errors.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "net.connman.iwd")]
enum IwdError {
    #[zbus(error)]
    ZBus(zbus::Error),
    InProgress(String),
    NotConnected(String),
    Failed(String),
}

struct Station(Shared);
#[zbus::interface(name = "net.connman.iwd.Station")]
impl Station {
    #[zbus(property)]
    fn state(&self) -> &str {
        if self.0.lock().unwrap().connected.is_some() {
            "connected"
        } else {
            "disconnected"
        }
    }
    /// `/` while disconnected (iwd leaves the property out).
    #[zbus(property)]
    fn connected_network(&self) -> OwnedObjectPath {
        self.0
            .lock()
            .unwrap()
            .connected_network()
            .map_or_else(|| path("/"), |(network, _)| path(&network))
    }
    #[zbus(property)]
    fn scanning(&self) -> bool {
        self.0.lock().unwrap().scanning
    }
    fn get_ordered_networks(&self) -> Vec<(OwnedObjectPath, i16)> {
        self.0
            .lock()
            .unwrap()
            .networks
            .iter()
            .map(|(name, kind, signal, _)| (path(&network_path(name, kind)), *signal))
            .collect()
    }
    async fn scan(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> Result<(), IwdError> {
        {
            let mut state = self.0.lock().unwrap();
            if state.scanning {
                return Err(IwdError::InProgress("Operation already in progress".into()));
            }
            state.scanning = true;
            state.calls.push("Scan".into());
        }
        self.scanning_changed(&emitter).await?;
        let (state, conn) = (self.0.clone(), conn.clone());
        tokio::spawn(async move {
            tokio::time::sleep(SCAN).await;
            state.lock().unwrap().scanning = false;
            if let Ok(station) = conn.object_server().interface::<_, Station>(DEVICE).await {
                let _ = station
                    .get()
                    .await
                    .scanning_changed(station.signal_emitter())
                    .await;
            }
        });
        Ok(())
    }
    async fn disconnect(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        {
            let mut state = self.0.lock().unwrap();
            state.connected = None;
            state.calls.push("Disconnect".into());
        }
        self.state_changed(&emitter).await?;
        self.connected_network_changed(&emitter).await?;
        Ok(())
    }
    async fn connect_hidden_network(
        &self,
        name: String,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> fdo::Result<()> {
        // iwd shows the hidden network while it asks for its passphrase.
        let network = network_path(&name, "psk");
        server
            .at(
                network.as_str(),
                Network {
                    name: name.clone(),
                    kind: "psk".into(),
                    state: self.0.clone(),
                },
            )
            .await?;
        let secret = ask(conn, &self.0, &network).await?;
        self.0
            .lock()
            .unwrap()
            .calls
            .push(format!("ConnectHidden {name} {secret}"));
        joined(server, &self.0, &name, "psk").await
    }
}

struct Diagnostic(Shared);
#[zbus::interface(name = "net.connman.iwd.StationDiagnostic")]
impl Diagnostic {
    /// The connected BSS, as iwd reports it: `TxBitrate` in 100 kbit/s.
    fn get_diagnostics(&self) -> Result<HashMap<String, OwnedValue>, IwdError> {
        let state = self.0.lock().unwrap();
        let Some((_, Some((_, _, signal, frequency)))) = state.connected_network() else {
            return Err(IwdError::NotConnected("Not connected".into()));
        };
        let owned = |value: Value<'static>| OwnedValue::try_from(value).unwrap();
        Ok(HashMap::from([
            (
                "ConnectedBss".to_string(),
                owned("f4:ca:e5:10:20:30".into()),
            ),
            ("Frequency".to_string(), owned((*frequency).into())),
            ("RSSI".to_string(), owned((*signal / 100).into())),
            ("TxBitrate".to_string(), owned(8667u32.into())),
            ("RxBitrate".to_string(), owned(7800u32.into())),
            ("Security".to_string(), owned("WPA2-Personal".into())),
        ]))
    }
}

struct Network {
    name: String,
    kind: String,
    state: Shared,
}
#[zbus::interface(name = "net.connman.iwd.Network")]
impl Network {
    #[zbus(property)]
    fn name(&self) -> &str {
        &self.name
    }
    #[zbus(property, name = "Type")]
    fn network_type(&self) -> &str {
        &self.kind
    }
    #[zbus(property)]
    fn device(&self) -> OwnedObjectPath {
        path(DEVICE)
    }
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.state.lock().unwrap().connected.as_deref() == Some(self.name.as_str())
    }
    #[zbus(property)]
    fn known_network(&self) -> OwnedObjectPath {
        let state = self.state.lock().unwrap();
        if state.known.iter().any(|(name, ..)| *name == self.name) {
            path(&known_path(&self.name, &self.kind))
        } else {
            path("/")
        }
    }
    async fn connect(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> Result<(), IwdError> {
        let known = self
            .state
            .lock()
            .unwrap()
            .known
            .iter()
            .any(|(name, ..)| *name == self.name);
        let call = if known || self.kind == "open" {
            format!("Connect {}", self.name)
        } else if self.kind == "psk" {
            let secret = ask(conn, &self.state, &network_path(&self.name, &self.kind))
                .await
                .map_err(|error| IwdError::ZBus(error.into()))?;
            // A passphrase starting with "wrong" fails the handshake, as a
            // wrong one does.
            if secret.starts_with("wrong") {
                return Err(IwdError::Failed("Operation failed".into()));
            }
            format!("Connect {} {secret}", self.name)
        } else {
            return Err(IwdError::ZBus(
                fdo::Error::Failed("not configured".into()).into(),
            ));
        };
        self.state.lock().unwrap().calls.push(call);
        joined(server, &self.state, &self.name, &self.kind)
            .await
            .map_err(|error| IwdError::ZBus(error.into()))
    }
}

struct Known {
    name: String,
    kind: String,
    state: Shared,
}
#[zbus::interface(name = "net.connman.iwd.KnownNetwork")]
impl Known {
    #[zbus(property)]
    fn name(&self) -> &str {
        &self.name
    }
    #[zbus(property, name = "Type")]
    fn network_type(&self) -> &str {
        &self.kind
    }
    #[zbus(property)]
    fn hidden(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn auto_connect(&self) -> bool {
        let state = self.state.lock().unwrap();
        state
            .known
            .iter()
            .any(|(name, _, auto)| *name == self.name && *auto)
    }
    #[zbus(property)]
    fn set_auto_connect(&self, auto: bool) {
        let mut state = self.state.lock().unwrap();
        for known in state
            .known
            .iter_mut()
            .filter(|(name, ..)| *name == self.name)
        {
            known.2 = auto;
        }
        state
            .calls
            .push(format!("AutoConnect {} {auto}", self.name));
    }
    async fn forget(&self, #[zbus(object_server)] server: &ObjectServer) -> fdo::Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            state.known.retain(|(name, ..)| *name != self.name);
            if state.connected.as_deref() == Some(self.name.as_str()) {
                state.connected = None;
            }
            state.calls.push(format!("Forget {}", self.name));
        }
        server
            .remove::<Self, _>(known_path(&self.name, &self.kind))
            .await?;
        station_changed(server).await
    }
}

/// The fake. Close [`FakeIwd::connection`] to simulate iwd leaving.
pub struct FakeIwd {
    pub connection: zbus::Connection,
    pub state: Shared,
}

/// The networks [`FakeIwd::serve`] sees, strongest first.
const NETWORKS: [InRange; 4] = [
    ("Home", "psk", -5000, 5180),
    ("Cafe", "open", -6000, 2437),
    ("Neighbour", "psk", -7000, 2462),
    ("eduroam", "8021x", -8000, 5240),
];

/// The networks [`FakeIwd::serve_demo`] sees, strongest first.
const DEMO_NETWORKS: [InRange; 7] = [
    ("Home", "psk", -1200, 5180),
    ("Atelier", "psk", -3200, 5500),
    ("Cafe Lumen", "open", -4000, 2437),
    ("eduroam", "8021x", -5500, 5260),
    ("Neighbour", "psk", -6000, 2462),
    ("Freebox-3A7C21", "psk", -7800, 2412),
    ("DIRECT-48-LaserJet", "psk", -8500, 2437),
];

impl FakeIwd {
    pub async fn serve(bus: &TestBus) -> Self {
        Self::serve_with(bus, &NETWORKS, &[("Home", true), ("Hotel", false)]).await
    }

    /// A home for screenshots, as [`super::network::FakeNetworkManager::serve_demo`]
    /// without VPNs: connected to "Home"; "Atelier", "Cafe Lumen" (open),
    /// "eduroam" (enterprise), "Neighbour", "Freebox-3A7C21" and
    /// "DIRECT-48-LaserJet" in range, strongest first; "Atelier" and "Hotel
    /// Mistral" saved.
    pub async fn serve_demo(bus: &TestBus) -> Self {
        Self::serve_with(
            bus,
            &DEMO_NETWORKS,
            &[("Home", true), ("Atelier", true), ("Hotel Mistral", true)],
        )
        .await
    }

    /// Connected to the first network, which must be saved; saved networks
    /// are personal (`psk`) unless in range.
    async fn serve_with(
        bus: &TestBus,
        networks: &'static [InRange],
        known: &[(&str, bool)],
    ) -> Self {
        let kind = |name: &str| {
            networks
                .iter()
                .find(|network| network.0 == name)
                .map_or("psk", |network| network.1)
        };
        let state: Shared = Arc::new(Mutex::new(State {
            powered: true,
            connected: networks.first().map(|network| network.0.into()),
            known: known
                .iter()
                .map(|(name, auto)| ((*name).into(), kind(name).into(), *auto))
                .collect(),
            networks,
            ..Default::default()
        }));
        let mut builder = zbus::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .serve_at("/", fdo::ObjectManager)
            .unwrap()
            .serve_at("/net/connman/iwd", Agents(state.clone()))
            .unwrap()
            .serve_at(DEVICE, Device(state.clone()))
            .unwrap()
            .serve_at(DEVICE, Station(state.clone()))
            .unwrap()
            .serve_at(DEVICE, Diagnostic(state.clone()))
            .unwrap();
        for (name, kind, ..) in networks {
            builder = builder
                .serve_at(
                    network_path(name, kind),
                    Network {
                        name: (*name).into(),
                        kind: (*kind).into(),
                        state: state.clone(),
                    },
                )
                .unwrap();
        }
        for (name, _) in known {
            builder = builder
                .serve_at(
                    known_path(name, kind(name)),
                    Known {
                        name: (*name).into(),
                        kind: kind(name).into(),
                        state: state.clone(),
                    },
                )
                .unwrap();
        }
        let connection = builder
            .name(crate::network::iwd::SERVICE)
            .unwrap()
            .build()
            .await
            .unwrap();
        Self { connection, state }
    }

    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }
}

/// systemd-networkd answering `Describe` with a description, and `ListLinks`
/// and link states derived from it: a link with an address (`routable` or
/// `degraded`) is online.
pub struct FakeNetworkd {
    pub connection: zbus::Connection,
}

struct Networkd {
    description: String,
    links: Vec<crate::network::networkd::Link>,
}

fn online(operational: &str) -> &'static str {
    if matches!(operational, "routable" | "degraded") {
        "online"
    } else {
        "offline"
    }
}

/// A link's object path, with its index escaped as networkd does.
fn link_path(index: i32) -> String {
    format!("/org/freedesktop/network1/link/_3{index}")
}

#[zbus::interface(name = "org.freedesktop.network1.Manager")]
impl Networkd {
    fn describe(&self) -> String {
        self.description.clone()
    }
    fn list_links(&self) -> Vec<(i32, String, OwnedObjectPath)> {
        self.links
            .iter()
            .map(|link| (link.index, link.name.clone(), path(&link_path(link.index))))
            .collect()
    }
    #[zbus(property)]
    fn online_state(&self) -> &str {
        if self
            .links
            .iter()
            .any(|link| online(&link.operational) == "online")
        {
            "online"
        } else {
            "offline"
        }
    }
    #[zbus(property)]
    fn operational_state(&self) -> &str {
        ["routable", "degraded", "carrier"]
            .into_iter()
            .find(|state| self.links.iter().any(|link| link.operational == *state))
            .unwrap_or("no-carrier")
    }
}

struct NetworkdLink(String);

#[zbus::interface(name = "org.freedesktop.network1.Link")]
impl NetworkdLink {
    #[zbus(property)]
    fn operational_state(&self) -> &str {
        &self.0
    }
    #[zbus(property)]
    fn online_state(&self) -> &str {
        online(&self.0)
    }
}

/// One wired link, `enp5s0`, with an address, a gateway and a DNS server,
/// and a Wi-Fi link `wlan0`.
pub const WIRED: &str = r#"{"Interfaces":[
  {"Index":1,"Name":"lo","Type":"loopback","OperationalState":"carrier"},
  {"Index":2,"Name":"enp5s0","Type":"ether","OperationalState":"routable","OnlineState":"online",
   "NetworkFile":"/etc/systemd/network/20-wired.network",
   "Addresses":[{"Family":2,"Address":[192,168,1,24],"PrefixLength":24}],
   "Routes":[{"Family":2,"Destination":[0,0,0,0],"DestinationPrefixLength":0,"Gateway":[192,168,1,1]}],
   "DNS":[{"Family":2,"Address":[192,168,1,1]}]},
  {"Index":3,"Name":"wlan0","Type":"wlan","OperationalState":"routable","OnlineState":"online"}
]}"#;

/// The links of [`FakeNetworkd::serve_demo`]: Wi-Fi has link-local and
/// global IPv6 addresses beside IPv4, and loopback a `null` online state, as
/// networkd reports them.
pub const DEMO_LINKS: &str = r#"{"Interfaces":[
  {"Index":1,"Name":"lo","Type":"loopback","OperationalState":"carrier","OnlineState":null},
  {"Index":2,"Name":"enp5s0","Type":"ether","OperationalState":"routable","OnlineState":"online",
   "NetworkFile":"/etc/systemd/network/20-wired.network",
   "Addresses":[{"Family":2,"Address":[192,168,1,20],"PrefixLength":24}],
   "Routes":[{"Family":2,"Destination":[0,0,0,0],"DestinationPrefixLength":0,"Gateway":[192,168,1,1]}],
   "DNS":[{"Family":2,"Address":[192,168,1,1]}]},
  {"Index":3,"Name":"wlan0","Type":"wlan","OperationalState":"routable","OnlineState":"online",
   "NetworkFile":"/etc/systemd/network/25-wireless.network",
   "Addresses":[{"Family":10,"Address":[254,128,0,0,0,0,0,0,1,194,3,255,254,4,5,6],"PrefixLength":64},
                {"Family":2,"Address":[192,168,1,34],"PrefixLength":24},
                {"Family":10,"Address":[32,1,13,184,0,1,0,2,0,0,0,0,0,0,0,52],"PrefixLength":64}],
   "Routes":[{"Family":2,"Destination":[0,0,0,0],"DestinationPrefixLength":0,"Gateway":[192,168,1,1]}],
   "DNS":[{"Family":2,"Address":[192,168,1,1]},
          {"Family":10,"Address":[32,1,13,184,0,1,0,2,0,0,0,0,0,0,0,1]}]}
]}"#;

impl FakeNetworkd {
    pub async fn serve(bus: &TestBus, description: &str) -> Self {
        let links = crate::network::networkd::parse(description).expect("a valid description");
        let mut builder = zbus::connection::Builder::address(bus.address.as_str()).unwrap();
        for link in &links {
            builder = builder
                .serve_at(
                    link_path(link.index),
                    NetworkdLink(link.operational.clone()),
                )
                .unwrap();
        }
        let connection = builder
            .serve_at(
                "/org/freedesktop/network1",
                Networkd {
                    description: description.into(),
                    links,
                },
            )
            .unwrap()
            .name(crate::network::networkd::SERVICE)
            .unwrap()
            .build()
            .await
            .unwrap();
        Self { connection }
    }

    /// Ethernet `enp5s0` (192.168.1.20/24) and Wi-Fi `wlan0`
    /// (192.168.1.34/24), both online with gateway and DNS 192.168.1.1.
    pub async fn serve_demo(bus: &TestBus) -> Self {
        Self::serve(bus, DEMO_LINKS).await
    }
}
