//! The Network page's service. With NetworkManager: its devices, nearby
//! networks and saved connections, the changes the page asks for, and the
//! secret agent that relays NetworkManager's questions to the page (ADR 0139).
//! Without it: iwd's Wi-Fi and systemd-networkd's wired links, chosen by the
//! same [`bundle`] as the Shell's Wi-Fi panel. On either, airplane mode from
//! the kernel's rfkill device. [`model`] turns a state into what the page lists.
pub mod model;

use crate::live::{LiveAction, LiveService, ServiceError};
use canopa_services::{
    ServiceState,
    network::{
        bundle::{self, Bundle},
        iwd,
        manager::{self, AccessPoint, Change, Overview, Security, Target},
        networkd,
        profiles::{self, WifiSecurity, WireGuard},
        secret_agent::{self, SecretField, SecretRequest},
    },
    rfkill::{self, Airplane},
};
use futures_util::{FutureExt, StreamExt, future::BoxFuture, stream::BoxStream};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;

/// A question NetworkManager asked through the agent, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Distinguishes successive requests for the same setting and connection.
    pub id: u64,
    /// The profile's name, which the person may have changed.
    pub connection: String,
    /// The profile's UUID, which identifies it.
    pub uuid: String,
    pub setting: String,
    pub fields: Vec<SecretField>,
    pub retry: bool,
}

/// What the page shows: the daemons' networks and airplane mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkState {
    pub backend: Backend,
    /// Every radio's blocks; `radios` is false on a machine without any.
    pub airplane: Airplane,
}

/// The networks, from whichever daemons manage them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    Manager(ManagerState),
    Iwd(IwdState),
}

/// NetworkManager's part of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagerState {
    pub overview: Overview,
    pub question: Option<Question>,
    /// The secret agent could not register; questions cannot be answered.
    pub agent: bool,
}

/// Without NetworkManager: iwd's Wi-Fi and networkd's links, each `None`
/// while its daemon is not running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IwdState {
    pub wifi: Option<iwd::Overview>,
    pub links: Option<Vec<networkd::Link>>,
}

impl NetworkState {
    pub fn manager(&self) -> Option<&ManagerState> {
        match &self.backend {
            Backend::Manager(state) => Some(state),
            Backend::Iwd(_) => None,
        }
    }
}

/// A change on an iwd system.
#[derive(Clone, PartialEq, Eq)]
pub enum IwdAction {
    /// A saved or open network needs no passphrase.
    Connect(iwd::Network, Option<String>),
    JoinHidden {
        device: iwd::Device,
        name: String,
        passphrase: Option<String>,
    },
    Disconnect(iwd::Network),
    Forget(iwd::KnownNetwork),
    Autoconnect(iwd::KnownNetwork, bool),
}

#[derive(Clone, PartialEq, Eq)]
pub enum NetworkAction {
    /// The Wi-Fi radio, through NetworkManager or iwd.
    WifiEnabled(bool),
    /// Soft-block every radio, or unblock them.
    Airplane(bool),
    /// Connect a nearby network that is saved or open.
    Connect(AccessPoint),
    /// Join a network with new settings; `device` is the Wi-Fi device.
    Join {
        ssid: Vec<u8>,
        security: WifiSecurity,
        hidden: bool,
        device: String,
    },
    Activate(Target),
    /// Disconnect an active connection.
    Deactivate(String),
    Forget(Target),
    Change(Target, Change),
    AddWireGuard(WireGuard),
    /// A VPN file, its kind read from its contents.
    Import(PathBuf),
    Hotspot {
        ssid: String,
        password: String,
        device: String,
    },
    /// Answer the question with this id; a newer question is not answered.
    Answer(u64, HashMap<String, String>),
    /// Decline the question with this id.
    Cancel(u64),
    Iwd(IwdAction),
}

impl std::fmt::Debug for NetworkAction {
    // Secrets the person typed never reach logs.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.control())
    }
}

impl LiveAction for NetworkAction {
    fn control(&self) -> String {
        match self {
            Self::WifiEnabled(_) => "wifi-enabled".into(),
            Self::Airplane(_) => "airplane".into(),
            Self::Connect(ap) => model::WifiId::of_ap(ap).control(),
            // A network in range keeps its row's control, so a refused
            // password shows on that row.
            Self::Join {
                ssid,
                security,
                hidden: false,
                ..
            } => model::WifiId::new(ssid.clone(), security_of(security)).control(),
            Self::Join { .. } => "wifi-join".into(),
            Self::Activate(target) | Self::Forget(target) => format!("connection-{}", target.uuid),
            Self::Deactivate(active) => format!("active-{active}"),
            Self::Change(target, change) => format!(
                "change-{}-{}",
                target.uuid,
                match change {
                    Change::Autoconnect(_) => "autoconnect",
                    Change::Metered(_) => "metered",
                    Change::Ip("ipv4", _) => "ipv4",
                    Change::Ip(..) => "ipv6",
                    Change::Proxy(_) => "proxy",
                }
            ),
            Self::AddWireGuard(_) | Self::Import(..) => "vpn-add".into(),
            Self::Hotspot { .. } => "hotspot".into(),
            Self::Answer(..) | Self::Cancel(_) => "secret".into(),
            Self::Iwd(action) => match action {
                IwdAction::Connect(network, _) | IwdAction::Disconnect(network) => {
                    model::WifiId::of_iwd(network).control()
                }
                IwdAction::JoinHidden { .. } => "wifi-join".into(),
                IwdAction::Forget(known) => format!("known-{}", known.name),
                IwdAction::Autoconnect(known, _) => format!("known-{}-autoconnect", known.name),
            },
        }
    }
}

/// The kind of security a new profile has.
fn security_of(security: &WifiSecurity) -> Security {
    match security {
        WifiSecurity::Open => Security::Open,
        WifiSecurity::Personal { .. } => Security::Personal,
        WifiSecurity::Enterprise(_) => Security::Enterprise,
    }
}

fn no_service() -> String {
    fl!("settings-network-not-running")
}

struct Agent {
    _registration: secret_agent::Registration,
}

/// NetworkManager for the page. The secret agent registers on first use and
/// stays registered while the window runs.
#[derive(Clone)]
pub struct NetworkService {
    system: Arc<tokio::sync::OnceCell<zbus::Connection>>,
    agent: Arc<tokio::sync::Mutex<Option<Agent>>>,
    /// The waiting request and the id its question carries.
    pending: Arc<Mutex<Option<(u64, SecretRequest)>>>,
    questions: watch::Sender<Option<Question>>,
    plugins: PathBuf,
    nmcli: PathBuf,
    /// The rfkill device ([`rfkill::device`]).
    rfkill: PathBuf,
    /// Airplane mode as last reported, so states read after a change need
    /// not open the device again.
    airplane: Arc<Mutex<Option<Airplane>>>,
}

impl Default for NetworkService {
    fn default() -> Self {
        Self {
            system: Arc::default(),
            agent: Arc::default(),
            pending: Arc::default(),
            questions: watch::channel(None).0,
            plugins: manager::VPN_PLUGINS.into(),
            nmcli: "nmcli".into(),
            rfkill: rfkill::device(),
            airplane: Arc::default(),
        }
    }
}

fn failure(error: canopa_services::Error) -> ServiceError {
    use canopa_services::Error;
    match error {
        Error::Unavailable => ServiceError::Unavailable(no_service()),
        Error::NotAuthorized => ServiceError::Failed(fl!("settings-error-not-authorized")),
        Error::Changed => ServiceError::Failed(fl!("settings-network-error-changed")),
        Error::TimedOut => ServiceError::Failed(fl!("settings-network-error-timed-out")),
        Error::Invalid(message) => ServiceError::Failed(crate::service_text::invalid(message)),
        Error::Refused(message) => ServiceError::Failed(message),
    }
}

/// The NetworkManager VPN plugin that reads a VPN file, from its name and
/// contents: `wireguard` (read here), `openvpn` or `vpnc`.
pub fn vpn_kind(path: &Path, text: &str) -> Option<&'static str> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let lines = || text.lines().map(|line| line.trim().to_ascii_lowercase());
    if lines().any(|line| line == "[interface]") && lines().any(|line| line == "[peer]") {
        return Some("wireguard");
    }
    if extension.as_deref() == Some("ovpn")
        || lines().any(|line| line == "client" || line.starts_with("remote "))
    {
        return Some("openvpn");
    }
    if extension.as_deref() == Some("pcf") || lines().any(|line| line == "[main]") {
        return Some("vpnc");
    }
    None
}

impl NetworkService {
    /// A service on an existing connection, with VPN plugins under `plugins`,
    /// `nmcli` at `nmcli` and no radios (tests).
    pub fn with(system: zbus::Connection, plugins: PathBuf, nmcli: PathBuf) -> Self {
        Self {
            system: Arc::new(tokio::sync::OnceCell::new_with(Some(system))),
            plugins,
            nmcli,
            rfkill: "/nonexistent/rfkill".into(),
            ..Default::default()
        }
    }

    /// The same service with its rfkill device at `path` (tests).
    pub fn with_rfkill(self, path: PathBuf) -> Self {
        Self {
            rfkill: path,
            ..self
        }
    }

    async fn connection(&self) -> Result<zbus::Connection, ServiceError> {
        self.system
            .get_or_try_init(canopa_services::bus::system)
            .await
            .cloned()
            .map_err(|_| ServiceError::Unavailable(fl!("settings-error-bus")))
    }

    /// The stored password of the saved Wi-Fi profile at `path`, to share
    /// it. NetworkManager may ask polkit first.
    pub async fn wifi_password(&self, path: String) -> Result<Option<String>, ServiceError> {
        let system = self.connection().await?;
        manager::wifi_password(&system, &path)
            .await
            .map_err(failure)
    }

    /// Register the agent once, and relay its questions to the page.
    async fn agent(&self, system: &zbus::Connection) -> bool {
        let mut agent = self.agent.lock().await;
        if agent.is_some() {
            return true;
        }
        let Ok((registration, mut requests)) =
            secret_agent::register(system, "org.canopa.Settings").await
        else {
            return false;
        };
        let pending = self.pending.clone();
        let questions = self.questions.clone();
        tokio::spawn(async move {
            let mut id = 0;
            while let Some(request) = requests.recv().await {
                id += 1;
                let question = Question {
                    id,
                    connection: request.connection.clone(),
                    uuid: request.uuid.clone(),
                    setting: request.setting.clone(),
                    fields: request.fields.clone(),
                    retry: request.retry,
                };
                let previous = {
                    let mut pending = pending.lock().unwrap_or_else(|error| error.into_inner());
                    let previous = pending.replace((id, request)).map(|(_, request)| request);
                    questions.send_replace(Some(question));
                    previous
                };
                if let Some(previous) = previous {
                    previous.cancel();
                }
            }
        });
        *agent = Some(Agent {
            _registration: registration,
        });
        true
    }

    /// Airplane mode as last reported, or as the rfkill device reports it now.
    async fn airplane(&self) -> Airplane {
        if let Some(airplane) = *self.lock_airplane() {
            return airplane;
        }
        let mut states = rfkill::watch_at(self.rfkill.clone());
        let airplane = match tokio::time::timeout(Duration::from_secs(1), states.next()).await {
            Ok(Some(ServiceState::Available(airplane))) => airplane,
            _ => Airplane::default(),
        };
        *self.lock_airplane() = Some(airplane);
        airplane
    }

    fn lock_airplane(&self) -> std::sync::MutexGuard<'_, Option<Airplane>> {
        self.airplane
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    async fn read(&self) -> Result<NetworkState, ServiceError> {
        let backend = self.read_backend().await?;
        Ok(NetworkState {
            backend,
            airplane: self.airplane().await,
        })
    }

    async fn read_backend(&self) -> Result<Backend, ServiceError> {
        let system = self.connection().await?;
        let bundle = Bundle::resolve(&system)
            .await
            .map_err(|_| ServiceError::Unavailable(no_service()))?;
        match Stack::of(&bundle) {
            Stack::Manager => {
                let overview = manager::read_with_plugins(&system, &self.plugins)
                    .await
                    .map_err(failure)?;
                let agent = self.agent(&system).await;
                Ok(Backend::Manager(ManagerState {
                    overview,
                    question: self.questions.borrow().clone(),
                    agent,
                }))
            }
            Stack::Iwd { wifi, links } => {
                let wifi = match wifi {
                    true => Some(iwd::read(&system).await.map_err(failure)?),
                    false => None,
                };
                let links = match links {
                    true => Some(networkd::read(&system).await.map_err(failure)?),
                    false => None,
                };
                Ok(Backend::Iwd(IwdState { wifi, links }))
            }
            Stack::None => Err(ServiceError::Unavailable(no_service())),
        }
    }

    /// Changes from the daemons `stack` names, as whole states.
    fn stack_updates(
        &self,
        system: zbus::Connection,
        stack: Stack,
    ) -> BoxStream<'static, Result<Backend, ServiceError>> {
        match stack {
            Stack::Manager => self.manager_updates(system),
            Stack::Iwd { wifi, links } => iwd_updates(system, wifi, links),
            // Wait for a daemon to appear.
            Stack::None => {
                futures_util::stream::once(async { Err(ServiceError::Unavailable(no_service())) })
                    .chain(futures_util::stream::pending())
                    .boxed()
            }
        }
    }

    /// The waiting request when its question is `id`; a request that
    /// replaced it stays for its own answer.
    fn take_question(&self, id: u64) -> Option<SecretRequest> {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if pending.as_ref().is_none_or(|(waiting, _)| *waiting != id) {
            return None;
        }
        self.questions.send_replace(None);
        pending.take().map(|(_, request)| request)
    }

    async fn import(&self, path: &Path) -> Result<(), ServiceError> {
        let text = std::fs::read(path)
            .ok()
            .filter(|bytes| bytes.len() <= 256 * 1024)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| ServiceError::Failed(fl!("settings-network-import-unknown-kind")))?;
        let kind = vpn_kind(path, &text)
            .ok_or_else(|| ServiceError::Failed(fl!("settings-network-import-unknown-kind")))?;
        if kind == "wireguard" {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("VPN");
            let tunnel = profiles::parse_wireguard(&text, name).map_err(failure)?;
            let settings = profiles::wireguard(&tunnel).map_err(failure)?;
            manager::add(&self.connection().await?, settings)
                .await
                .map_err(failure)?;
            return Ok(());
        }
        if !manager::vpn_plugins(&self.plugins)
            .iter()
            .any(|plugin| plugin.name == kind)
        {
            return Err(ServiceError::Failed(fl!(
                "settings-network-import-needs-plugin",
                kind = kind
            )));
        }
        // The D-Bus API cannot import; nmcli uses the installed plugin to read the file.
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::new(&self.nmcli)
                .args(["connection", "import", "type", kind, "file"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| ServiceError::Failed(fl!("settings-network-import-timed-out")))?
        .map_err(|_| ServiceError::Failed(fl!("settings-network-import-needs-nmcli")))?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            let message: String = message
                .trim()
                .lines()
                .last()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            return Err(ServiceError::Failed(fl!(
                "settings-network-import-failed",
                error = message
            )));
        }
        Ok(())
    }

    async fn run(&self, action: NetworkAction) -> Result<(), ServiceError> {
        match action {
            NetworkAction::Answer(id, values) => {
                return match self.take_question(id) {
                    Some(request) => {
                        request.answer(values);
                        Ok(())
                    }
                    None => Err(ServiceError::Failed(fl!("settings-network-question-gone"))),
                };
            }
            NetworkAction::Cancel(id) => {
                if let Some(request) = self.take_question(id) {
                    request.cancel();
                }
                return Ok(());
            }
            NetworkAction::Airplane(enabled) => {
                rfkill::set_at(self.rfkill.clone(), enabled)
                    .await
                    .map_err(failure)?;
                // The device reports the change shortly; the state read
                // after this shows it already.
                if let Some(airplane) = self.lock_airplane().as_mut() {
                    airplane.enabled = enabled && airplane.radios;
                }
                return Ok(());
            }
            NetworkAction::Import(path) => return self.import(&path).await,
            _ => {}
        }
        let system = self.connection().await?;
        let result = match action {
            NetworkAction::Iwd(action) => run_iwd(&system, action).await,
            NetworkAction::WifiEnabled(enabled) => {
                canopa_services::network::set_wifi_enabled(&system, enabled).await
            }
            NetworkAction::Connect(ap) => {
                let overview = manager::read(&system).await.map_err(failure)?;
                if let Some(saved) = overview.saved_for(&ap) {
                    manager::activate(&system, &Target::from(saved), &ap.device, &ap.path)
                        .await
                        .map(drop)
                } else if ap.security == Security::Open {
                    let settings =
                        profiles::wifi(&ap.ssid, &WifiSecurity::Open, false).map_err(failure)?;
                    manager::add_and_activate(&system, settings, &ap.device, &ap.path)
                        .await
                        .map(drop)
                } else {
                    return Err(ServiceError::Failed(fl!("settings-network-needs-password")));
                }
            }
            NetworkAction::Join {
                ssid,
                security,
                hidden,
                device,
            } => {
                let settings = profiles::wifi(&ssid, &security, hidden).map_err(failure)?;
                manager::add_and_activate(&system, settings, &device, "/")
                    .await
                    .map(drop)
            }
            NetworkAction::Activate(target) => manager::activate(&system, &target, "/", "/")
                .await
                .map(drop),
            NetworkAction::Deactivate(active) => manager::deactivate(&system, &active).await,
            NetworkAction::Forget(target) => manager::delete(&system, &target).await,
            NetworkAction::Change(target, change) => {
                manager::update(&system, &target, &change).await
            }
            NetworkAction::AddWireGuard(tunnel) => {
                let settings = profiles::wireguard(&tunnel).map_err(failure)?;
                manager::add(&system, settings).await.map(drop)
            }
            NetworkAction::Hotspot {
                ssid,
                password,
                device,
            } => {
                let settings = profiles::hotspot(&ssid, &password).map_err(failure)?;
                manager::add_and_activate(&system, settings, &device, "/")
                    .await
                    .map(drop)
            }
            NetworkAction::Answer(..)
            | NetworkAction::Cancel(_)
            | NetworkAction::Airplane(_)
            | NetworkAction::Import(_) => unreachable!("handled above"),
        };
        result.map_err(failure)
    }

    /// The daemons' states as the bundle changes, without airplane mode.
    fn backend_updates(&self) -> BoxStream<'static, Result<Backend, ServiceError>> {
        let service = self.clone();
        futures_util::stream::once(async move {
            let unavailable = |message| {
                futures_util::stream::iter([Err(ServiceError::Unavailable(message))]).boxed()
            };
            let Ok(system) = service.connection().await else {
                return unavailable(fl!("settings-error-bus"));
            };
            let Ok(watch) = bundle::Watch::new(&system).await else {
                return unavailable(no_service());
            };
            futures_util::stream::unfold(
                (watch, None::<(Stack, BoxStream<'static, _>)>),
                move |(mut watch, mut current)| {
                    let service = service.clone();
                    let system = system.clone();
                    async move {
                        loop {
                            let stack = Stack::of(&watch.current());
                            if current.as_ref().is_none_or(|(shown, _)| *shown != stack) {
                                current =
                                    Some((stack, service.stack_updates(system.clone(), stack)));
                            }
                            let (_, states) = current.as_mut()?;
                            tokio::select! {
                                changed = watch.changed() => changed.ok()?,
                                state = states.next() => return Some((state?, (watch, current))),
                            }
                        }
                    }
                },
            )
            .boxed()
        })
        .flatten()
        .boxed()
    }
}

/// Which daemons the page talks to; `Iwd` says which of iwd and networkd run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stack {
    Manager,
    Iwd { wifi: bool, links: bool },
    None,
}

impl Stack {
    fn of(bundle: &Bundle) -> Self {
        let kind = |owner: &Option<bundle::Owner>| owner.as_ref().map(|owner| owner.kind);
        match (kind(&bundle.status), kind(&bundle.control)) {
            (Some(bundle::Kind::NetworkManager), _) | (_, Some(bundle::Kind::NetworkManager)) => {
                Self::Manager
            }
            (None, None) => Self::None,
            (status, control) => Self::Iwd {
                wifi: control.is_some(),
                links: status.is_some(),
            },
        }
    }
}

async fn run_iwd(
    system: &zbus::Connection,
    action: IwdAction,
) -> Result<(), canopa_services::Error> {
    match action {
        IwdAction::Connect(network, passphrase) => {
            if passphrase.is_none() && network.known.is_none() && network.kind != "open" {
                return Err(canopa_services::Error::Invalid("Enter the password."));
            }
            let typed = passphrase.is_some();
            match iwd::connect(system, &network, passphrase.as_deref()).await {
                // iwd reports a refused passphrase as a plain failure, which
                // other causes share: name both.
                Err(canopa_services::Error::Refused(_)) if typed => Err(
                    canopa_services::Error::Refused(fl!("settings-network-connect-failed")),
                ),
                result => result,
            }
        }
        IwdAction::JoinHidden {
            device,
            name,
            passphrase,
        } => iwd::connect_hidden(system, &device, &name, passphrase.as_deref()).await,
        IwdAction::Disconnect(network) => iwd::disconnect(system, &network).await,
        IwdAction::Forget(known) => iwd::forget(system, &known).await,
        IwdAction::Autoconnect(known, on) => iwd::set_autoconnect(system, &known, on).await,
    }
}

/// iwd's and networkd's observers as whole states, once each expected
/// daemon has answered.
fn iwd_updates(
    system: zbus::Connection,
    wifi: bool,
    links: bool,
) -> BoxStream<'static, Result<Backend, ServiceError>> {
    enum Part {
        Wifi(Option<iwd::Overview>),
        Links(Option<Vec<networkd::Link>>),
    }
    let mut parts = futures_util::stream::SelectAll::new();
    if wifi {
        parts.push(
            iwd::watch(system.clone())
                .map(|state| Part::Wifi(state.available().cloned()))
                .boxed(),
        );
    }
    if links {
        parts.push(
            networkd::watch(system)
                .map(|state| Part::Links(state.available().cloned()))
                .boxed(),
        );
    }
    let start = (
        (!wifi).then_some(None::<iwd::Overview>),
        (!links).then_some(None::<Vec<networkd::Link>>),
    );
    parts
        .scan(start, |(wifi, links), part| {
            match part {
                Part::Wifi(value) => *wifi = Some(value),
                Part::Links(value) => *links = Some(value),
            }
            let state = match (wifi.clone(), links.clone()) {
                (Some(wifi), Some(links)) => Some(Ok(Backend::Iwd(IwdState { wifi, links }))),
                _ => None,
            };
            std::future::ready(Some(state))
        })
        .filter_map(std::future::ready)
        .boxed()
}

impl NetworkService {
    fn manager_updates(
        &self,
        system: zbus::Connection,
    ) -> BoxStream<'static, Result<Backend, ServiceError>> {
        enum Part {
            Overview(ServiceState<Overview>),
            Question(Option<Question>),
        }
        let mut questions = self.questions.subscribe();
        questions.mark_unchanged();
        let questions = futures_util::stream::unfold(questions, |mut questions| async move {
            questions.changed().await.ok()?;
            let question = questions.borrow_and_update().clone();
            Some((Part::Question(question), questions))
        });
        let overviews = manager::watch(system).map(Part::Overview);
        let plugins = self.plugins.clone();
        futures_util::stream::select(overviews.boxed(), questions.boxed())
            .scan(
                (None::<Overview>, self.questions.borrow().clone()),
                move |(overview, question), part| {
                    let next = match part {
                        Part::Overview(ServiceState::Available(mut value)) => {
                            value.vpn_plugins = manager::vpn_plugins(&plugins);
                            *overview = Some(value);
                            None
                        }
                        Part::Overview(ServiceState::Unavailable) => {
                            Some(Err(ServiceError::Unavailable(no_service())))
                        }
                        Part::Question(value) => {
                            *question = value;
                            None
                        }
                    };
                    let item = next.or_else(|| {
                        overview.clone().map(|overview| {
                            Ok(Backend::Manager(ManagerState {
                                overview,
                                question: question.clone(),
                                agent: true,
                            }))
                        })
                    });
                    std::future::ready(Some(item))
                },
            )
            .filter_map(std::future::ready)
            .take_while(|item| std::future::ready(item.is_ok()))
            .chain(futures_util::stream::once(async {
                Err(ServiceError::Unavailable(no_service()))
            }))
            .boxed()
    }
}

impl LiveService for NetworkService {
    type State = NetworkState;
    type Action = NetworkAction;

    fn name(&self) -> String {
        fl!("settings-network-service")
    }

    fn snapshot(&self) -> BoxFuture<'static, Result<NetworkState, ServiceError>> {
        let service = self.clone();
        async move {
            let state = service.read().await?;
            // iwd does not scan by itself while connected: look once per visit.
            if let Backend::Iwd(IwdState {
                wifi: Some(wifi), ..
            }) = &state.backend
                && let Ok(system) = service.connection().await
            {
                for device in wifi.devices.iter().filter(|device| device.state.is_some()) {
                    let _ = iwd::scan(&system, device).await;
                }
            }
            Ok(state)
        }
        .boxed()
    }

    /// Follows the daemon bundle: when NetworkManager, iwd or networkd come
    /// or go, the page switches to the states of the daemons now running.
    /// Airplane mode joins each state as rfkill reports it.
    fn updates(&self) -> BoxStream<'static, Result<NetworkState, ServiceError>> {
        enum Part {
            // Boxed: a reading is far larger than the other parts.
            Backend(Box<Result<Backend, ServiceError>>),
            Airplane(Airplane),
            /// The daemons' stream ended: so do the page's updates.
            End,
        }
        let backends = self
            .backend_updates()
            .map(|reading| Part::Backend(Box::new(reading)))
            .chain(futures_util::stream::once(async { Part::End }));
        let cache = self.airplane.clone();
        let airplane = rfkill::watch_at(self.rfkill.clone()).map(move |state| {
            let airplane = state.available().copied().unwrap_or_default();
            *cache.lock().unwrap_or_else(|error| error.into_inner()) = Some(airplane);
            Part::Airplane(airplane)
        });
        futures_util::stream::select(backends, airplane)
            .scan(
                (None::<Backend>, Airplane::default()),
                |(backend, airplane), part| {
                    let item = match part {
                        Part::Backend(reading) => match *reading {
                            Err(error) => {
                                *backend = None;
                                Some(Err(error))
                            }
                            Ok(value) => {
                                *backend = Some(value);
                                None
                            }
                        },
                        Part::Airplane(value) => {
                            *airplane = value;
                            None
                        }
                        Part::End => return std::future::ready(None),
                    };
                    let item = item.or_else(|| {
                        backend.clone().map(|backend| {
                            Ok(NetworkState {
                                backend,
                                airplane: *airplane,
                            })
                        })
                    });
                    std::future::ready(Some(item))
                },
            )
            .filter_map(std::future::ready)
            .boxed()
    }

    fn apply(
        &self,
        action: NetworkAction,
    ) -> BoxFuture<'static, Result<Option<NetworkState>, ServiceError>> {
        let service = self.clone();
        async move {
            service.run(action).await?;
            Ok(Some(service.read().await?))
        }
        .boxed()
    }
}

/// Ask the desktop portal for a file. `None` when the person cancels.
pub async fn choose_file(title: &str) -> anyhow::Result<Option<PathBuf>> {
    open_file(title, None).await
}

/// Ask the desktop portal for a JPEG or PNG picture.
pub async fn choose_picture(title: &str, filter: &str) -> anyhow::Result<Option<PathBuf>> {
    open_file(title, Some(filter)).await
}

async fn open_file(title: &str, pictures: Option<&str>) -> anyhow::Result<Option<PathBuf>> {
    use zbus::zvariant::{OwnedValue, Value};
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let bus = zbus::Connection::session().await?;
    let token = format!(
        "canopa_settings_{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let sender = bus
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    // Subscribe before asking, so the answer cannot arrive first.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(request.as_str())?
        .build();
    let mut responses = zbus::MessageStream::for_match_rule(rule, &bus, Some(4)).await?;
    let chooser = zbus::Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await?;
    let mut options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("modal", Value::from(true)),
    ]);
    if let Some(name) = pictures {
        // One filter of MIME types (kind 1), the only ones a wallpaper reads.
        let filter = (
            name.to_owned(),
            vec![
                (1_u32, "image/jpeg".to_owned()),
                (1, "image/png".to_owned()),
            ],
        );
        options.insert("filters", Value::new(vec![filter.clone()]));
        options.insert("current_filter", Value::new(filter));
    }
    let _: zbus::zvariant::OwnedObjectPath =
        chooser.call("OpenFile", &("", title, options)).await?;
    let Some(message) = responses.next().await.transpose()? else {
        return Ok(None);
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let uri = results
        .get("uris")
        .and_then(|value| Vec::<String>::try_from(value.try_clone().ok()?).ok())
        .and_then(|uris| uris.into_iter().next());
    Ok(uri.and_then(|uri| file_path(&uri)))
}

/// A local path from a `file://` URI, with percent escapes decoded.
pub fn file_path(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let encoded = uri.strip_prefix("file://")?;
    let encoded = encoded.strip_prefix("localhost").unwrap_or(encoded);
    let mut bytes = Vec::new();
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = (input.next()? as char).to_digit(16)?;
            let low = (input.next()? as char).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_services::testing::{TestBus, network::*};
    use std::time::Duration;

    /// The NetworkManager part of a state.
    fn manager(state: NetworkState) -> ManagerState {
        match state.backend {
            Backend::Manager(state) => state,
            other => panic!("not NetworkManager: {other:?}"),
        }
    }

    async fn state(service: &NetworkService) -> ManagerState {
        manager(service.snapshot().await.unwrap())
    }

    #[test]
    fn vpn_files_are_recognised_by_their_contents() {
        let kind = |name: &str, text: &str| vpn_kind(Path::new(name), text);
        assert_eq!(
            kind(
                "office.conf",
                "[Interface]\nPrivateKey = k\n\n[Peer]\nPublicKey = p\n"
            ),
            Some("wireguard")
        );
        assert_eq!(
            kind("work.conf", "client\nremote vpn.example.com 1194\n"),
            Some("openvpn")
        );
        assert_eq!(kind("work.ovpn", "dev tun\n"), Some("openvpn"));
        assert_eq!(
            kind("cisco.pcf", "[main]\nHost=vpn.example.com\n"),
            Some("vpnc")
        );
        assert_eq!(kind("notes.txt", "hello\n"), None);
    }

    #[tokio::test]
    async fn airplane_mode_follows_rfkill_and_switches_every_radio() {
        use canopa_services::testing::rfkill::FakeRfkill;
        let bus = TestBus::new();
        let _nm = FakeNetworkManager::serve(&bus).await;
        let rfkill = FakeRfkill::serve_demo();
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into())
            .with_rfkill(rfkill.path.clone());
        let mut updates = service.updates();
        let mut until = async |done: fn(&Airplane) -> bool| {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if let Some(Ok(state)) = updates.next().await
                        && done(&state.airplane)
                    {
                        return state;
                    }
                }
            })
            .await
            .unwrap()
        };
        until(|airplane| airplane.radios && !airplane.enabled).await;
        service.apply(NetworkAction::Airplane(true)).await.unwrap();
        assert_eq!(rfkill.soft_blocks(), [true, true]);
        let on = until(|airplane| airplane.enabled).await;
        assert!(on.manager().is_some());
    }

    #[test]
    fn portal_uris_become_paths() {
        assert_eq!(
            file_path("file:///home/me/My%20CA.pem"),
            Some(PathBuf::from("/home/me/My CA.pem"))
        );
        assert_eq!(file_path("https://example.com/x"), None);
        assert_eq!(file_path("file://relative"), None);
    }

    #[tokio::test]
    async fn the_page_is_unavailable_without_a_network_service_and_recovers() {
        let bus = TestBus::new();
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        assert!(matches!(
            service.snapshot().await,
            Err(ServiceError::Unavailable(_))
        ));
        let mut updates = service.updates();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(3), updates.next()).await,
            Ok(Some(Err(ServiceError::Unavailable(_))))
        ));
        let _nm = FakeNetworkManager::serve(&bus).await;
        let state = state(&service).await;
        assert!(state.agent, "the agent registers with NetworkManager");
        assert_eq!(state.overview.devices.len(), 2);
    }

    #[tokio::test]
    async fn each_page_action_reaches_network_manager() {
        let bus = TestBus::new();
        let nm = FakeNetworkManager::serve(&bus).await;
        let root = tempfile::tempdir().unwrap();
        // A stand-in for nmcli that records its arguments.
        let nmcli = root.path().join("nmcli");
        let record = root.path().join("nmcli.args");
        std::fs::write(
            &nmcli,
            format!("#!/bin/sh\necho \"$@\" > {}\n", record.display()),
        )
        .unwrap();
        std::fs::set_permissions(&nmcli, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), nmcli);
        let overview = state(&service).await.overview;
        let apply = async |action| {
            service
                .apply(action)
                .await
                .map(|state| manager(state.unwrap()))
        };

        let off = apply(NetworkAction::WifiEnabled(false)).await.unwrap();
        assert!(!off.overview.wireless_enabled);
        apply(NetworkAction::WifiEnabled(true)).await.unwrap();

        // Saved and open networks connect directly; a secured one needs a form.
        let home = overview.access_points[0].clone();
        apply(NetworkAction::Connect(home)).await.unwrap();
        assert!(nm.calls().contains(&format!("Activate {HOME_PROFILE}")));
        let eduroam = overview.access_points[1].clone();
        assert!(matches!(
            apply(NetworkAction::Connect(eduroam)).await,
            Err(ServiceError::Failed(_))
        ));
        let cafe = overview.access_points[2].clone();
        apply(NetworkAction::Connect(cafe)).await.unwrap();
        assert!(nm.calls().contains(&"AddAndActivate Cafe".to_string()));

        // WPA-Enterprise with a CA certificate.
        let ca = root.path().join("ca.pem");
        std::fs::write(&ca, "certificate").unwrap();
        let joined = apply(NetworkAction::Join {
            ssid: b"eduroam".to_vec(),
            security: WifiSecurity::Enterprise(profiles::Enterprise {
                method: Some(profiles::EapMethod::Ttls),
                phase2: Some(profiles::Phase2::Pap),
                identity: "me@example.edu".into(),
                ca_certificate: Some(ca),
                password: "typed".into(),
                ..Default::default()
            }),
            hidden: false,
            device: WIFI.into(),
        })
        .await
        .unwrap();
        let eduroam = nm.profile("eduroam").unwrap();
        assert_eq!(
            <&str>::try_from(&eduroam["802-1x"]["phase2-auth"]).unwrap(),
            "pap"
        );
        assert!(
            joined
                .overview
                .connections
                .iter()
                .any(|c| c.id == "eduroam" && c.active.is_some())
        );

        // Forget, VPN connect and disconnect, settings changes.
        let saved = Target::from(overview.connection(HOME_PROFILE).unwrap());
        apply(NetworkAction::Forget(saved)).await.unwrap();
        let vpn = Target::from(overview.connection(VPN).unwrap());
        let connected = apply(NetworkAction::Activate(vpn.clone())).await.unwrap();
        let active = connected
            .overview
            .connection(VPN)
            .unwrap()
            .active
            .clone()
            .unwrap()
            .0;
        apply(NetworkAction::Deactivate(active)).await.unwrap();
        let wired = Target::from(overview.connection(WIRED).unwrap());
        apply(NetworkAction::Change(
            wired.clone(),
            Change::Metered(manager::Metered::Yes),
        ))
        .await
        .unwrap();
        assert!(matches!(
            apply(NetworkAction::Change(
                wired,
                Change::Ip("ipv4", manager::IpConfig { method: "manual".into(), ..Default::default() })
            ))
            .await,
            Err(ServiceError::Failed(message)) if message.contains("address")
        ));

        // VPN files: WireGuard is parsed here, others go to nmcli.
        let conf = root.path().join("office.conf");
        std::fs::write(
            &conf,
            "[Interface]\nPrivateKey = yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=\nAddress = 10.0.0.2/24\n[Peer]\nPublicKey = xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=\nAllowedIPs = 0.0.0.0/0\n",
        )
        .unwrap();
        apply(NetworkAction::Import(conf)).await.unwrap();
        assert!(nm.profile("office").is_some());
        let ovpn = root.path().join("work.ovpn");
        std::fs::write(&ovpn, "client\nremote vpn.example.com\n").unwrap();
        // OpenVPN files need NetworkManager's plugin.
        assert!(matches!(
            apply(NetworkAction::Import(ovpn.clone())).await,
            Err(ServiceError::Failed(message)) if message.contains("openvpn")
        ));
        std::fs::write(
            root.path().join("nm-openvpn-service.name"),
            "[VPN Connection]\nname=openvpn\nservice=org.freedesktop.NetworkManager.openvpn\n",
        )
        .unwrap();
        apply(NetworkAction::Import(ovpn.clone())).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&record).unwrap().trim(),
            format!("connection import type openvpn file {}", ovpn.display())
        );

        // A hotspot.
        apply(NetworkAction::Hotspot {
            ssid: "Share".into(),
            password: "share this".into(),
            device: WIFI.into(),
        })
        .await
        .unwrap();
        assert!(nm.calls().contains(&"AddAndActivate Hotspot".to_string()));
    }

    #[tokio::test]
    async fn network_manager_questions_reach_the_page_and_its_answer_goes_back() {
        let bus = TestBus::new();
        let nm = FakeNetworkManager::serve(&bus).await;
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        assert!(state(&service).await.agent);
        let mut updates = service.updates();
        let ask = nm.ask_agent("Office VPN", "vpn", &["password"], 0x1);
        let answer = async {
            let question = tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if let Some(Ok(NetworkState {
                        backend: Backend::Manager(state),
                        ..
                    })) = updates.next().await
                        && let Some(question) = state.question
                    {
                        return question;
                    }
                }
            })
            .await
            .unwrap();
            assert_eq!(question.connection, "Office VPN");
            assert_eq!(question.fields[0].key, "password");
            let after = manager(
                service
                    .apply(NetworkAction::Answer(
                        question.id,
                        HashMap::from([("password".into(), "one-time".into())]),
                    ))
                    .await
                    .unwrap()
                    .unwrap(),
            );
            assert!(after.question.is_none());
        };
        let (secrets, ()) = tokio::join!(ask, answer);
        let secrets = secrets.unwrap();
        let values: HashMap<String, String> = secrets["vpn"]["secrets"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(values["password"], "one-time");
        // Nothing waits any more.
        assert!(matches!(
            service
                .apply(NetworkAction::Answer(1, HashMap::new()))
                .await,
            Err(ServiceError::Failed(_))
        ));
        assert!(
            format!(
                "{:?}",
                NetworkAction::Answer(1, HashMap::from([("a".into(), "secret".into())]))
            ) == "secret"
        );
    }

    #[tokio::test]
    async fn an_answer_reaches_only_the_question_it_was_typed_for() {
        let bus = TestBus::new();
        let nm = FakeNetworkManager::serve(&bus).await;
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        assert!(state(&service).await.agent);
        let mut updates = service.updates();
        let mut question = async |after: u64| {
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if let Some(Ok(NetworkState {
                        backend: Backend::Manager(state),
                        ..
                    })) = updates.next().await
                        && let Some(question) = state.question
                        && question.id > after
                    {
                        return question;
                    }
                }
            })
            .await
            .unwrap()
        };
        let first = nm.ask_agent("Office VPN", "vpn", &["password"], 0x1);
        let replaced = async {
            let old = question(0).await;
            // The profile carries its UUID, whatever its name.
            assert!(!old.uuid.is_empty());
            let second = nm.ask_agent("Office VPN", "vpn", &["password"], 0x3);
            let answer = async {
                let new = question(old.id).await;
                assert!(new.retry);
                // An answer typed for the replaced question is refused, and
                // the new one still waits.
                assert!(matches!(
                    service
                        .apply(NetworkAction::Answer(old.id, HashMap::new()))
                        .await,
                    Err(ServiceError::Failed(_))
                ));
                service
                    .apply(NetworkAction::Answer(
                        new.id,
                        HashMap::from([("password".into(), "second".into())]),
                    ))
                    .await
                    .unwrap();
            };
            let (secrets, ()) = tokio::join!(second, answer);
            secrets.unwrap()
        };
        let (first, secrets) = tokio::join!(first, replaced);
        // The first request was declined when the second replaced it.
        assert!(first.is_err() || first.unwrap().is_empty());
        let values: HashMap<String, String> = secrets["vpn"]["secrets"]
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();
        assert_eq!(values["password"], "second");
    }

    fn iwd_state(state: NetworkState) -> IwdState {
        match state.backend {
            Backend::Iwd(state) => state,
            other => panic!("not iwd: {other:?}"),
        }
    }

    #[tokio::test]
    async fn on_iwd_and_networkd_the_page_shows_wifi_saved_networks_and_wired_links() {
        use canopa_services::testing::iwd::{FakeIwd, FakeNetworkd, WIRED};
        let bus = TestBus::new();
        let iwd = FakeIwd::serve(&bus).await;
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        // Without networkd, wired links are unknown rather than absent.
        let state = iwd_state(service.snapshot().await.unwrap());
        assert_eq!(state.links, None);
        let _networkd = FakeNetworkd::serve(&bus, WIRED).await;
        let state = iwd_state(service.snapshot().await.unwrap());
        let wifi = state.wifi.unwrap();
        assert_eq!(wifi.networks.len(), 4);
        assert_eq!(wifi.known.len(), 2);
        let links = state.links.unwrap();
        let wired: Vec<_> = links.iter().filter(|link| link.kind == "ether").collect();
        assert_eq!(wired[0].name, "enp5s0");
        assert_eq!(wired[0].gateways, ["192.168.1.1"]);
        // Opening the page asks the station for fresh results.
        assert!(iwd.calls().contains(&"Scan".to_string()));
    }

    #[tokio::test]
    async fn each_iwd_page_action_reaches_iwd() {
        use canopa_services::testing::iwd::FakeIwd;
        let bus = TestBus::new();
        let iwd = FakeIwd::serve(&bus).await;
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        let wifi = iwd_state(service.snapshot().await.unwrap()).wifi.unwrap();
        let network = |name: &str| {
            wifi.networks
                .iter()
                .find(|n| n.name == name)
                .unwrap()
                .clone()
        };
        let apply = async |action| {
            service
                .apply(NetworkAction::Iwd(action))
                .await
                .map(|state| iwd_state(state.unwrap()))
        };

        let off = iwd_state(
            service
                .apply(NetworkAction::WifiEnabled(false))
                .await
                .unwrap()
                .unwrap(),
        );
        assert!(!off.wifi.unwrap().devices[0].powered);
        apply(IwdAction::Disconnect(network("Home"))).await.unwrap();
        // A new secured network needs its password; a known one does not.
        assert!(matches!(
            apply(IwdAction::Connect(network("Neighbour"), None)).await,
            Err(ServiceError::Failed(_))
        ));
        apply(IwdAction::Connect(
            network("Neighbour"),
            Some("next door".into()),
        ))
        .await
        .unwrap();
        apply(IwdAction::Connect(network("Home"), None))
            .await
            .unwrap();
        apply(IwdAction::JoinHidden {
            device: wifi.devices[0].clone(),
            name: "Attic".into(),
            passphrase: Some("up the stairs".into()),
        })
        .await
        .unwrap();
        apply(IwdAction::Autoconnect(wifi.known[1].clone(), true))
            .await
            .unwrap();
        let after = apply(IwdAction::Forget(wifi.known[0].clone()))
            .await
            .unwrap();
        assert!(
            !after
                .wifi
                .unwrap()
                .known
                .iter()
                .any(|known| known.name == "Home")
        );
        assert_eq!(
            iwd.calls()[1..],
            [
                "Powered false",
                "Disconnect",
                "Connect Neighbour next door",
                "Connect Home",
                "ConnectHidden Attic up the stairs",
                "AutoConnect Hotel true",
                "Forget Home",
            ]
        );
        // The typed password never reaches logs.
        assert_eq!(
            format!(
                "{:?}",
                NetworkAction::Iwd(IwdAction::Connect(network("Cafe"), Some("secret".into())))
            ),
            "wifi-open-Cafe"
        );
    }

    #[tokio::test]
    async fn the_page_follows_the_daemons_as_they_come_and_go() {
        use canopa_services::testing::iwd::FakeIwd;
        let bus = TestBus::new();
        let root = tempfile::tempdir().unwrap();
        let service = NetworkService::with(bus.connect().await, root.path().into(), "nmcli".into());
        let mut updates = service.updates();
        let mut next = async || {
            tokio::time::timeout(Duration::from_secs(3), updates.next())
                .await
                .unwrap()
                .unwrap()
        };
        assert!(matches!(next().await, Err(ServiceError::Unavailable(_))));
        let _iwd = FakeIwd::serve(&bus).await;
        assert!(matches!(
            next().await,
            Ok(NetworkState {
                backend: Backend::Iwd(IwdState {
                    wifi: Some(_),
                    links: None
                }),
                ..
            })
        ));
        // NetworkManager takes over both status and Wi-Fi when it appears.
        let _nm = FakeNetworkManager::serve(&bus).await;
        let manager = loop {
            if let Ok(NetworkState {
                backend: Backend::Manager(state),
                ..
            }) = next().await
            {
                break state;
            }
        };
        assert_eq!(manager.overview.devices.len(), 2);
    }
}
