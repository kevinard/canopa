//! The Wi-Fi panel in Canopa's rich format: one compact row per network.
//!
//! The network in use leads with its status ("Connected", "No internet",
//! "Sign in required"); clicking it expands Disconnect, Forget and Details.
//! Clicking another row joins it; an unknown secured network first expands a
//! password field inside its row, and an unknown enterprise network points to
//! Settings, as does "Join other network…". The last list stays on screen
//! while a scan runs in the background (`busy`); a failed scan leaves a quiet
//! note that retries.
//!
//! Item ids are the backend's network handles, plus [`NOTE`] for the scan
//! note. Action keys are the constants
//! below; the host returns them in `Invoke` events.
use super::*;
use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelAction, PanelContent, PanelInput, PanelItem,
    PanelSection,
};
use canopa_services::network::{Connectivity, signal_bars, wifi::passphrase_is_valid};

/// The item that says a scan failed and retries it.
pub(super) const NOTE: &str = "note";

// Action keys.
const RADIO: &str = "radio";
const CONNECT: &str = "connect";
const MORE: &str = "more";
const PASSWORD: &str = "password";
const CANCEL: &str = "cancel";
const DISCONNECT: &str = "disconnect";
const FORGET: &str = "forget";
const DETAILS: &str = "details";
const SET_UP: &str = "set-up";
const PORTAL: &str = "portal";
const RETRY: &str = "retry";
/// Turns airplane mode off, from the panel that says it is on.
const AIRPLANE_OFF: &str = "airplane-off";
/// Looks for a Wi-Fi daemon again, when none controls Wi-Fi.
const REFRESH: &str = "refresh";
const JOIN_OTHER: &str = "join-other";
const SETTINGS: &str = "settings";

/// The shortest WPA passphrase, in bytes.
const MIN_PASSWORD_BYTES: u16 = 8;
/// The longest WPA passphrase: 63 bytes, or 64 hexadecimal digits.
const MAX_PASSWORD_BYTES: u16 = 64;

/// Opens a program (Settings, the sign-in page) as a desktop application;
/// the future ends once the session has it.
pub type Launcher =
    Box<dyn FnMut(Vec<String>) -> futures_util::future::BoxFuture<'static, ()> + Send>;

/// How long closing waits for programs the panel is still opening.
const LAUNCH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// The rich panel's own state, beside the snapshot the form shares.
pub(super) struct State {
    expanded: Option<Expanded>,
    /// A scan runs in the background.
    scanning: bool,
    /// The last scan failed; the list is the one before it.
    scan_failed: bool,
    /// A scan was asked for (the note's retry) and has not started yet.
    rescan: bool,
    /// Why the last operation failed, until the next one.
    error: Option<String>,
    /// What the Wi-Fi link itself reaches (NetworkManager); `None` when the
    /// daemon does not say (iwd), which reads as plain "Connected".
    connectivity: Option<Connectivity>,
    /// The network of an open password field that left the list, kept so its
    /// row stays with a note until the person dismisses it.
    held: Option<WifiNetwork>,
    /// Airplane mode, from rfkill; `None` when not watched (tests).
    airplane: Option<tokio::sync::watch::Receiver<canopa_services::rfkill::Airplane>>,
    /// The address NetworkManager checks connectivity with, which a captive
    /// portal intercepts: the sign-in page. `None` without one.
    portal_uri: Option<String>,
    /// Reads connectivity; `None` in tests.
    status: Option<zbus::Connection>,
    launch: Launcher,
    /// Programs on their way to the session: the panel closes as they open,
    /// so the provider waits for them before it exits.
    launches: tokio::task::JoinSet<()>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            expanded: None,
            scanning: false,
            scan_failed: false,
            rescan: false,
            error: None,
            connectivity: None,
            held: None,
            airplane: None,
            portal_uri: None,
            status: None,
            launch: Box::new(launch),
            launches: tokio::task::JoinSet::new(),
        }
    }
}

/// What a row shows below itself.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expanded {
    /// The network in use: Disconnect, Forget, Details.
    More(String),
    /// A password for an unknown secured network.
    Password {
        network: String,
        error: Option<String>,
    },
    /// An unknown enterprise network, which Settings joins.
    Enterprise(String),
    /// Joining failed for a reason other than the password.
    Failed { network: String, message: String },
}

impl<B> WifiPanelProvider<B>
where
    B: WifiControlBackend,
{
    /// Read connectivity from `system` for the status line and the portal.
    pub fn watch_status(&mut self, system: zbus::Connection) {
        self.rich.status = Some(system);
    }

    /// Follow airplane mode, to say so instead of "Wi-Fi is off".
    pub fn watch_airplane(
        &mut self,
        airplane: tokio::sync::watch::Receiver<canopa_services::rfkill::Airplane>,
    ) {
        self.rich.airplane = Some(airplane);
    }

    fn airplane_mode(&self) -> bool {
        self.rich
            .airplane
            .as_ref()
            .is_some_and(|airplane| airplane.borrow().enabled)
    }

    /// Replace how the panel opens Settings and sign-in pages (tests).
    pub fn set_launcher(&mut self, launch: Launcher) {
        self.rich.launch = launch;
    }

    /// Wait, for a bounded time, until the programs the panel opened have
    /// reached the session: their actions close the panel, and so the
    /// provider, right after they are sent.
    pub async fn finish_launches(&mut self) {
        let launches = &mut self.rich.launches;
        let _ = tokio::time::timeout(LAUNCH_DEADLINE, async {
            while launches.join_next().await.is_some() {}
        })
        .await;
    }

    fn open(&mut self, argv: Vec<String>) {
        let launch = (self.rich.launch)(argv);
        self.rich.launches.spawn(launch);
    }

    /// The first panel: the networks the daemon already knows, while the
    /// scan that follows runs.
    pub async fn rich_initial(&mut self) -> Result<PanelContent, WifiBackendError> {
        self.radio = self.backend.radio().await.unwrap_or(None);
        self.snapshot = normalize_snapshot(self.backend.initial_snapshot().await?);
        self.read_connectivity().await;
        self.rich.scanning = self.radio != Some(false);
        Ok(self.panel())
    }

    /// Show background progress before [`Self::rich_scan`]; nothing while
    /// a field is open, so the host keeps what is typed and where it is.
    pub fn begin_scan(&mut self) -> Option<View> {
        self.rich.rescan = false;
        self.rich.scanning = self.radio != Some(false);
        (!self.input_open()).then(|| View::Panel(self.panel()))
    }

    /// Whether a scan was asked for since the last one began.
    pub fn take_rescan(&mut self) -> bool {
        std::mem::take(&mut self.rich.rescan)
    }

    /// Scan without hiding the list: a failure keeps it and leaves a note.
    pub async fn rich_scan(&mut self) -> Result<Vec<View>, WifiBackendError> {
        if self.radio != Some(false) {
            match self.backend.scan().await {
                Ok(snapshot) => {
                    self.take_snapshot(snapshot);
                    self.rich.scan_failed = false;
                }
                Err(_) => self.rich.scan_failed = true,
            }
        }
        self.rich.scanning = false;
        self.read_connectivity().await;
        Ok(self.republish())
    }

    /// Follow the daemon after it changed: the list, the radio, connectivity.
    pub async fn rich_synchronize(&mut self) -> Result<Vec<View>, WifiBackendError> {
        self.radio = self.backend.radio().await.unwrap_or(None);
        match self.backend.initial_snapshot().await {
            Ok(snapshot) => self.take_snapshot(snapshot),
            Err(error) => self.rich.error = Some(user_message_for_error(error.category())),
        }
        self.read_connectivity().await;
        self.retire_expansion();
        Ok(self.republish())
    }

    /// A background reading of the list. An open password field whose
    /// network left keeps it, to say so in its row.
    fn take_snapshot(&mut self, snapshot: WifiSnapshot) {
        let snapshot = normalize_snapshot(snapshot);
        if let Some(Expanded::Password { network, .. }) = &self.rich.expanded
            && !snapshot.networks.iter().any(|n| n.id == *network)
            && let Some(previous) = self.network(network)
        {
            self.rich.held = Some(previous.clone());
        }
        self.snapshot = snapshot;
    }

    /// Whether a row holds a text field the person may be typing into.
    fn input_open(&self) -> bool {
        matches!(self.rich.expanded, Some(Expanded::Password { .. }))
    }

    /// The panel after a background change. While a field is open the
    /// change waits for it to close or be submitted, so a submission never
    /// races a replacement; only the network leaving the list is said, in
    /// its row.
    fn republish(&mut self) -> Vec<View> {
        if let Some(Expanded::Password { network, error }) = &mut self.rich.expanded {
            let gone = !self.snapshot.networks.iter().any(|n| n.id == *network);
            if gone && error.is_none() {
                *error = Some(fl!("shell-wifi-out-of-range"));
                return vec![View::Panel(self.panel())];
            }
        }
        if self.input_open() {
            return Vec::new();
        }
        vec![View::Panel(self.panel())]
    }

    /// One action from the panel.
    pub async fn handle_rich(
        &mut self,
        event: InteractionEvent,
    ) -> Result<Vec<View>, WifiBackendError> {
        let InteractionEvent::Invoke {
            target,
            action_key,
            value,
        } = event;
        self.rich.error = None;
        let mut views = Vec::new();
        match (target, action_key.as_str()) {
            (InteractionTarget::Content, RADIO) => {
                let enable = self.radio == Some(false);
                self.rich.expanded = None;
                match self.backend.set_radio(enable).await {
                    Ok(snapshot) => {
                        self.radio = Some(enable);
                        self.snapshot = normalize_snapshot(snapshot);
                        // A radio that just came on has no list yet.
                        self.rich.rescan = enable;
                    }
                    Err(error) => self.fail(error),
                }
            }
            // Settings joins hidden networks, with every security they use.
            (InteractionTarget::Content, JOIN_OTHER) => self.open_settings_view("hidden"),
            (InteractionTarget::Content, SETTINGS) => self.open_settings(None),
            (InteractionTarget::Content, REFRESH) => self.rich.rescan = true,
            (InteractionTarget::Content, AIRPLANE_OFF) => {
                if let Err(error) = canopa_services::rfkill::set(false).await {
                    self.rich.error = Some(fl!(
                        "shell-network-airplane-refused",
                        reason = error.to_string()
                    ));
                }
            }
            (InteractionTarget::Item { id }, key) => {
                views = self.item_action(id, key, value).await;
            }
            _ => return Ok(Vec::new()),
        }
        views.push(View::Panel(self.panel()));
        Ok(views)
    }

    async fn item_action(&mut self, id: String, key: &str, value: Option<String>) -> Vec<View> {
        match key {
            CONNECT => return self.join(&id, None).await,
            MORE => {
                self.rich.expanded = match self.rich.expanded {
                    Some(Expanded::More(ref open)) if *open == id => None,
                    _ => Some(Expanded::More(id)),
                }
            }
            CANCEL => self.rich.expanded = None,
            PASSWORD => return self.join(&id, Some(value.unwrap_or_default())).await,
            RETRY if id == NOTE => self.rich.rescan = true,
            DISCONNECT => {
                if let Some(device) = self.snapshot.device_id.clone() {
                    self.rich.expanded = None;
                    match self.backend.disconnect(device).await {
                        Ok(snapshot) => self.snapshot = normalize_snapshot(snapshot),
                        Err(error) => self.fail(error),
                    }
                }
            }
            FORGET => {
                if let Some(request) = self.request(&id, None) {
                    self.rich.expanded = None;
                    match self.backend.forget(request).await {
                        Ok(snapshot) => self.snapshot = normalize_snapshot(snapshot),
                        Err(error) => self.fail(error),
                    }
                }
            }
            DETAILS | SET_UP => {
                if let Some(network) = self.network(&id).cloned() {
                    let view = if key == DETAILS { "details" } else { "join" };
                    self.open_settings(Some((&network, view)));
                }
            }
            PORTAL => self.open_portal(),
            _ => {}
        }
        Vec::new()
    }

    /// Join a network from its row, with a password typed into it.
    async fn join(&mut self, id: &str, credential: Option<String>) -> Vec<View> {
        let Some(network) = self.network(id).cloned() else {
            // Still out of range: the row keeps saying so.
            if let Some(Expanded::Password { network, error }) = &mut self.rich.expanded
                && network == id
            {
                *error = Some(fl!("shell-wifi-out-of-range"));
            }
            return Vec::new();
        };
        if credential
            .as_deref()
            .is_some_and(|password| !passphrase_is_valid(password))
        {
            self.rich.expanded = Some(Expanded::Password {
                network: network.id,
                error: Some(fl!("shell-wifi-password-length")),
            });
            return Vec::new();
        }
        if self.connecting_network_id.is_some() {
            return Vec::new();
        }
        if network.active {
            // The row of the network in use opens its actions.
            self.rich.expanded = Some(Expanded::More(network.id));
            return Vec::new();
        }
        if credential.is_none() && !network.known {
            match network.security {
                WifiSecurity::Enterprise => {
                    self.rich.expanded = Some(Expanded::Enterprise(network.id));
                    return Vec::new();
                }
                WifiSecurity::Personal => {
                    self.rich.expanded = Some(Expanded::Password {
                        network: network.id,
                        error: None,
                    });
                    return Vec::new();
                }
                WifiSecurity::Open => {}
            }
        }
        let Some(request) = self.request(id, credential) else {
            return Vec::new();
        };
        self.connect(request, &network).await
    }

    /// One connection attempt, with the row's spinner while it runs.
    async fn connect(&mut self, request: WifiConnectRequest, network: &WifiNetwork) -> Vec<View> {
        let typed = request.credential.is_some();
        self.connecting_network_id = Some(network.id.clone());
        // A field stays open while its join runs, so the panel holds still
        // and a refusal lands under it.
        if !self.input_open() {
            self.rich.expanded = None;
        }
        self.publish_progress();
        let result = self.backend.connect(request).await;
        self.connecting_network_id = None;
        match result {
            Ok(snapshot) => {
                self.snapshot = normalize_snapshot(snapshot);
                self.rich.expanded = None;
                self.read_connectivity().await;
            }
            // iwd reports a refused passphrase as a failed handshake, like
            // any other failure; after a typed password it is the likely one.
            Err(error)
                if network.security == WifiSecurity::Personal
                    && (error.category() == WifiBackendErrorCategory::CredentialRejected
                        || typed
                            && self.backend.name() == BackendName::Iwd
                            && error.category() == WifiBackendErrorCategory::ConnectionFailed) =>
            {
                // Only a refusal of the secret itself is a wrong password;
                // iwd's plain failure may be one, or not.
                let message =
                    if error.category() == WifiBackendErrorCategory::CredentialRejected && typed {
                        fl!("shell-wifi-wrong-password")
                    } else if typed {
                        fl!("shell-wifi-check-password")
                    } else {
                        // A saved password stopped working: ask for it again.
                        fl!("shell-wifi-password-needed")
                    };
                self.rich.expanded = Some(Expanded::Password {
                    network: network.id.clone(),
                    error: Some(message),
                });
            }
            Err(error) => {
                self.rich.expanded = Some(Expanded::Failed {
                    network: network.id.clone(),
                    message: user_message_for_error(error.category()),
                });
            }
        }
        Vec::new()
    }

    fn publish_progress(&self) {
        if let Some(sender) = &self.progress {
            let _ = sender.send(View::Panel(self.panel()));
        }
    }

    fn fail(&mut self, error: WifiBackendError) {
        self.rich.error = Some(user_message_for_error(error.category()));
    }

    fn network(&self, id: &str) -> Option<&WifiNetwork> {
        self.snapshot
            .networks
            .iter()
            .find(|network| network.id == id)
    }

    fn request(&self, id: &str, credential: Option<String>) -> Option<WifiConnectRequest> {
        let network = self.network(id)?;
        Some(WifiConnectRequest {
            device_id: self.snapshot.device_id.clone()?,
            network_id: Some(network.id.clone()),
            label: network.label.clone(),
            credential,
            hidden: false,
        })
    }

    /// Collapse a row whose network left the list. An open password field
    /// stays, with a note ([`Self::republish`]), until the person closes it.
    fn retire_expansion(&mut self) {
        let network = match &self.rich.expanded {
            Some(
                Expanded::More(network)
                | Expanded::Enterprise(network)
                | Expanded::Failed { network, .. },
            ) => network,
            Some(Expanded::Password { .. }) | None => return,
        };
        let present = self.network(network).is_some_and(|found| {
            // "⋯" belongs to the network in use.
            !matches!(self.rich.expanded, Some(Expanded::More(_))) || found.active
        });
        if !present || self.radio == Some(false) {
            self.rich.expanded = None;
        }
    }

    async fn read_connectivity(&mut self) {
        let Some(system) = &self.rich.status else {
            return;
        };
        use canopa_services::ServiceState;
        // The Wi-Fi link's own reachability, never the status-wide one,
        // which may describe Ethernet.
        self.rich.connectivity = match canopa_services::network::status::read(system).await {
            Ok(ServiceState::Available(status)) => status.wifi.and_then(|wifi| wifi.connectivity),
            _ => None,
        };
        self.rich.portal_uri = None;
        if self.rich.connectivity == Some(Connectivity::Portal)
            && let Ok(manager) = zbus::Proxy::new(
                system,
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
            )
            .await
        {
            self.rich.portal_uri = manager
                .get_property::<String>("ConnectivityCheckUri")
                .await
                .ok()
                .filter(|uri| uri.starts_with("http://") || uri.starts_with("https://"));
        }
    }

    /// `canopa-settings --page network`, at a network's details or its
    /// join form when one is given.
    fn open_settings(&mut self, network: Option<(&WifiNetwork, &str)>) {
        let mut argv = vec!["canopa-settings".into(), "--page".into(), "network".into()];
        if let Some((network, view)) = network {
            let security = match network.security {
                WifiSecurity::Open => "open",
                WifiSecurity::Personal => "personal",
                WifiSecurity::Enterprise => "enterprise",
            };
            // One argument each, so a name that starts with "-" stays a name.
            argv.extend([
                format!("--network={}", network.label),
                format!("--security={security}"),
                "--view".into(),
                view.into(),
            ]);
        }
        self.open(argv);
    }

    /// `canopa-settings --page network --view VIEW`, such as the hidden
    /// network form.
    fn open_settings_view(&mut self, view: &str) {
        let argv = ["canopa-settings", "--page", "network", "--view", view];
        self.open(argv.map(str::to_owned).to_vec());
    }

    /// Open the captive portal's sign-in page in the browser, through the
    /// address NetworkManager checks connectivity with.
    fn open_portal(&mut self) {
        if let Some(uri) = self.rich.portal_uri.clone() {
            self.open(vec!["xdg-open".into(), uri]);
        }
    }

    /// The panel for the current state.
    pub fn panel(&self) -> PanelContent {
        let mut content = PanelContent::new(fl!("shell-wifi-title"));
        content.error = self.rich.error.clone();
        if self.backend.name() == BackendName::Unavailable {
            content.error = Some(user_message_for_error(WifiBackendErrorCategory::NoControl));
            content
                .actions
                .push(PanelAction::new(REFRESH, fl!("shell-wifi-check-again")));
            content.actions.push(settings_action());
            return content;
        }
        if let Some(on) = self.radio {
            content.actions.push(
                PanelAction::new(RADIO, fl!("shell-wifi-title"))
                    .pressed(on)
                    .secondary(),
            );
        }
        if self.radio == Some(false) {
            let row = if self.airplane_mode() {
                // Airplane mode switched Wi-Fi off: say so, and offer to end it.
                content.actions.push(PanelAction::new(
                    AIRPLANE_OFF,
                    fl!("shell-wifi-airplane-off"),
                ));
                status_row("off", symbol::AIRPLANE, fl!("shell-network-airplane"))
            } else {
                status_row("off", symbol::WIFI_OFF, fl!("shell-wifi-off"))
            };
            content
                .sections
                .push(section("status", String::new(), vec![row]));
            content.actions.push(settings_action());
            return content;
        }
        content.busy = self.rich.scanning;
        let (current, nearby): (Vec<_>, Vec<_>) =
            self.snapshot.networks.iter().partition(|n| n.active);
        let current: Vec<_> = current.into_iter().map(|n| self.row(n)).collect();
        let has_current = !current.is_empty();
        if has_current {
            content
                .sections
                .push(section("current", String::new(), current));
        }
        let mut rows: Vec<_> = nearby.into_iter().map(|n| self.row(n)).collect();
        // An open password field whose network left the list keeps its row.
        if let (Some(Expanded::Password { network, .. }), Some(held)) =
            (&self.rich.expanded, &self.rich.held)
            && held.id == *network
            && self.network(network).is_none()
        {
            rows.push(self.row(&WifiNetwork {
                signal_strength: 0,
                active: false,
                ..held.clone()
            }));
        }
        if rows.is_empty() && !has_current {
            rows.push(if self.rich.scanning {
                status_row("empty", symbol::signal(0), fl!("shell-wifi-looking"))
            } else {
                status_row("empty", symbol::signal(0), fl!("shell-wifi-none-found"))
            });
        }
        if !rows.is_empty() {
            content
                .sections
                .push(section("nearby", String::new(), rows));
        }
        if self.rich.scan_failed && !self.rich.scanning {
            let mut note = status_row(NOTE, symbol::signal(0), fl!("shell-wifi-scan-failed"));
            note.symbol = Some("view-refresh-symbolic".into());
            note.actions
                .push(PanelAction::new(RETRY, fl!("shell-wifi-try-again")).primary());
            content
                .sections
                .push(section("note", String::new(), vec![note]));
        }
        content
            .actions
            .push(PanelAction::new(JOIN_OTHER, fl!("shell-wifi-join-other-action")).dismisses());
        content.actions.push(settings_action());
        content
    }

    fn row(&self, network: &WifiNetwork) -> PanelItem {
        let connecting = self.connecting_network_id.as_deref();
        let busy = connecting == Some(network.id.as_str());
        let mut row = PanelItem {
            id: network.id.clone(),
            title: network.label.clone(),
            symbol: Some(symbol::signal(signal_bars(network.signal_strength)).into()),
            badge: (network.security != WifiSecurity::Open).then(|| symbol::LOCK.into()),
            current: network.active,
            busy,
            ..Default::default()
        };
        // One status beside the name, whatever the state.
        if busy {
            row.body = Some(fl!("shell-wifi-status-connecting"));
        } else if network.known && !network.active {
            row.body = Some(fl!("shell-wifi-saved"));
        } else if network.active {
            row.body = Some(match self.rich.connectivity {
                Some(Connectivity::Portal) => fl!("shell-wifi-sign-in"),
                Some(Connectivity::Limited | Connectivity::None) => {
                    fl!("shell-wifi-no-internet")
                }
                _ => fl!("shell-wifi-status-connected"),
            });
        }
        // While a network joins, the other rows keep their actions: its row
        // is busy, so the host holds the panel and shows them disabled. The
        // joining row itself has nothing to start.
        if network.active {
            row.actions
                .push(PanelAction::new(MORE, fl!("shell-wifi-more")).primary());
        } else if !busy {
            row.actions
                .push(PanelAction::new(CONNECT, fl!("shell-wifi-connect")).primary());
        }
        match &self.rich.expanded {
            Some(Expanded::More(id)) if *id == network.id && network.active => {
                if self.rich.connectivity == Some(Connectivity::Portal)
                    && self.rich.portal_uri.is_some()
                {
                    row.actions
                        .push(PanelAction::new(PORTAL, fl!("shell-wifi-open-sign-in")).dismisses());
                }
                row.actions
                    .push(PanelAction::new(DISCONNECT, fl!("shell-wifi-disconnect")));
                row.actions
                    .push(PanelAction::new(FORGET, fl!("shell-wifi-forget-action")).destructive());
                row.actions
                    .push(PanelAction::new(DETAILS, fl!("shell-wifi-details")).dismisses());
            }
            Some(Expanded::Password { network: id, error }) if *id == network.id => {
                let mut input = password_input(&network.label, error.clone());
                row.actions
                    .push(PanelAction::new(PASSWORD, fl!("shell-wifi-join")));
                // While the password is tried, the row stays as it is: the
                // host shows Join and Cancel disabled (the row is busy), and
                // Escape promises nothing.
                if busy {
                    input.cancel = None;
                }
                row.actions
                    .push(PanelAction::new(CANCEL, fl!("shell-wifi-cancel")));
                row.input = Some(input);
            }
            // NetworkManager joins enterprise networks from Settings; iwd
            // needs a provisioning file, as Settings says too.
            Some(Expanded::Enterprise(id))
                if *id == network.id && self.backend.name() == BackendName::Iwd =>
            {
                // Too long for the status beside the name: a note under it.
                row.metadata.push(canopa_panel_protocol::PanelMetadata {
                    key: "note".into(),
                    label: fl!(
                        "shell-wifi-needs-provisioning",
                        network = network.label.clone()
                    ),
                    value: String::new(),
                });
            }
            Some(Expanded::Enterprise(id)) if *id == network.id => {
                row.actions.push(
                    PanelAction::new(SET_UP, fl!("shell-wifi-set-up-in-settings")).dismisses(),
                );
            }
            Some(Expanded::Failed {
                network: id,
                message,
            }) if *id == network.id => {
                row.body = Some(message.clone());
                if network.known {
                    row.actions.push(
                        PanelAction::new(FORGET, fl!("shell-wifi-forget-action")).destructive(),
                    );
                }
            }
            _ => {}
        }
        row
    }
}

fn password_input(network: &str, error: Option<String>) -> PanelInput {
    PanelInput {
        key: PASSWORD.into(),
        label: fl!("shell-wifi-password-for", network = network.to_owned()),
        secret: true,
        error,
        max_bytes: MAX_PASSWORD_BYTES,
        // Join waits for the shortest passphrase WPA accepts.
        min_bytes: MIN_PASSWORD_BYTES,
        too_short: Some(fl!("shell-wifi-password-too-short")),
        cancel: Some(CANCEL.into()),
    }
}

fn settings_action() -> PanelAction {
    PanelAction::new(SETTINGS, fl!("shell-wifi-network-settings")).dismisses()
}

/// A row that only informs: no action.
fn status_row(id: &str, symbol: &str, title: String) -> PanelItem {
    PanelItem {
        id: id.into(),
        title,
        symbol: Some(symbol.into()),
        ..Default::default()
    }
}

/// The freedesktop symbolic icon names the rows' glyphs go by. The Shell
/// draws them with `canopa_ui::network_glyphs`, which this headless provider
/// does not link.
mod symbol {
    pub const WIFI_OFF: &str = "network-wireless-disabled-symbolic";
    pub const AIRPLANE: &str = "airplane-mode-symbolic";
    pub const LOCK: &str = "network-wireless-encrypted-symbolic";
    pub const SIGNAL: [&str; 5] = [
        "network-wireless-signal-none-symbolic",
        "network-wireless-signal-weak-symbolic",
        "network-wireless-signal-ok-symbolic",
        "network-wireless-signal-good-symbolic",
        "network-wireless-signal-excellent-symbolic",
    ];

    /// Signal with 0 to 4 lit bars.
    pub fn signal(bars: u8) -> &'static str {
        SIGNAL[usize::from(bars.min(4))]
    }
}

fn section(id: &str, title: String, items: Vec<PanelItem>) -> PanelSection {
    PanelSection {
        id: id.into(),
        title,
        icon: None,
        items,
        controls: Vec::new(),
    }
}

/// Open `argv` (Settings, the sign-in page) as a desktop application, as the
/// launcher does: the Shell kills the provider's process group when the panel
/// closes, which must not take the window with it. The session's launch
/// brings its own activation token.
fn launch(argv: Vec<String>) -> futures_util::future::BoxFuture<'static, ()> {
    Box::pin(async move {
        if let Err(error) = crate::app_launch::launch(&argv).await {
            eprintln!("canopa-wifi-provider: cannot start {}: {error}", argv[0]);
        }
    })
}

#[cfg(test)]
#[path = "rich_tests.rs"]
mod tests;
