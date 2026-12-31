//! The Wi-Fi panel: one compact row per network.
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
//! below; the shell returns them in `Invoke` events.
use super::*;
use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelAction, PanelContent, PanelInput,
};
use canopa_services::{
    network::{
        Connectivity, signal_bars,
        wifi::{
            BackendName, WifiBackendError, WifiBackendErrorCategory, WifiConnectRequest,
            WifiControlBackend, WifiNetwork, WifiSecurity, WifiSnapshot, passphrase_is_valid,
        },
    },
    rfkill::Airplane,
};
use std::time::Duration;
use tokio::sync::mpsc;

mod session;

pub(super) use session::run;

/// The item that says a scan failed and retries it.
const NOTE: &str = "note";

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
type Launcher = Box<dyn FnMut(Vec<String>) -> BoxFuture<'static, ()> + Send>;

/// How long the panel waits for the daemon's list before it says so.
const READ_LIMIT: Duration = Duration::from_secs(2);

/// The panel over one control backend, and what is open in it.
struct WifiPanel<B> {
    backend: B,
    snapshot: WifiSnapshot,
    /// Whether the radio is on; `None` when the backend cannot tell.
    radio: Option<bool>,
    connecting_network_id: Option<String>,
    /// Takes the panel while a connection attempt runs.
    progress: mpsc::UnboundedSender<PanelContent>,
    expanded: Option<Expanded>,
    /// A scan runs in the background, or will as soon as the panel opens.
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
    /// Airplane mode, to say so instead of "Wi-Fi is off".
    airplane: watch::Receiver<Airplane>,
    /// The address NetworkManager checks connectivity with, which a captive
    /// portal intercepts: the sign-in page. `None` without one.
    portal_uri: Option<String>,
    /// Reads connectivity for the status line and the portal.
    status: Option<zbus::Connection>,
    launch: Launcher,
}

/// What a row shows below itself.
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

impl<B: WifiControlBackend> WifiPanel<B> {
    fn new(
        backend: B,
        airplane: watch::Receiver<Airplane>,
        progress: mpsc::UnboundedSender<PanelContent>,
    ) -> Self {
        Self {
            backend,
            snapshot: WifiSnapshot {
                device_id: None,
                networks: Vec::new(),
                scanning: true,
            },
            radio: None,
            connecting_network_id: None,
            progress,
            expanded: None,
            scanning: false,
            scan_failed: false,
            rescan: false,
            error: None,
            connectivity: None,
            held: None,
            airplane,
            portal_uri: None,
            status: None,
            launch: Box::new(launch),
        }
    }

    /// Start a program on its own task: the panel closes as it opens.
    fn open(&mut self, argv: Vec<String>) {
        tokio::spawn((self.launch)(argv));
    }

    /// The panel as it opens: the networks the daemon already knows, for the
    /// scan that follows to complete.
    async fn read(&mut self) -> PanelContent {
        let networks = async {
            self.radio = self.backend.radio().await.unwrap_or(None);
            self.snapshot = normalize_snapshot(self.backend.initial_snapshot().await?);
            self.read_connectivity().await;
            Ok::<_, WifiBackendError>(())
        };
        let read = tokio::time::timeout(READ_LIMIT, networks).await;
        self.scanning = self.radio != Some(false);
        match read {
            Ok(Ok(())) => self.panel(),
            Ok(Err(error)) => unavailable(error.category()),
            Err(_) => unavailable(WifiBackendErrorCategory::NoControl),
        }
    }

    /// Forget what the person had open, for the next time the panel opens.
    fn close(&mut self) -> PanelContent {
        self.connecting_network_id = None;
        self.expanded = None;
        self.held = None;
        self.error = None;
        self.scan_failed = false;
        self.rescan = false;
        self.scanning = self.radio != Some(false);
        self.panel()
    }

    /// Show background progress before [`Self::scan`]; nothing while
    /// a field is open, so the shell keeps what is typed and where it is.
    fn begin_scan(&mut self) -> Option<PanelContent> {
        self.rescan = false;
        self.scanning = self.radio != Some(false);
        (!self.input_open()).then(|| self.panel())
    }

    /// Whether a scan was asked for since the last one began.
    fn take_rescan(&mut self) -> bool {
        std::mem::take(&mut self.rescan)
    }

    /// Scan without hiding the list: a failure keeps it and leaves a note.
    async fn scan(&mut self) -> Option<PanelContent> {
        if self.radio != Some(false) {
            match self.backend.scan().await {
                Ok(snapshot) => {
                    self.take_snapshot(snapshot);
                    self.scan_failed = false;
                }
                Err(_) => self.scan_failed = true,
            }
        }
        self.scanning = false;
        self.read_connectivity().await;
        self.republish()
    }

    /// Follow the daemon after it changed: the list, the radio, connectivity.
    async fn synchronize(&mut self) -> Option<PanelContent> {
        self.radio = self.backend.radio().await.unwrap_or(None);
        match self.backend.initial_snapshot().await {
            Ok(snapshot) => self.take_snapshot(snapshot),
            Err(error) => self.error = Some(user_message_for_error(error.category())),
        }
        self.read_connectivity().await;
        self.retire_expansion();
        self.republish()
    }

    /// A background reading of the list. An open password field whose
    /// network left keeps it, to say so in its row.
    fn take_snapshot(&mut self, snapshot: WifiSnapshot) {
        let snapshot = normalize_snapshot(snapshot);
        if let Some(Expanded::Password { network, .. }) = &self.expanded
            && !snapshot.networks.iter().any(|n| n.id == *network)
            && let Some(previous) = self.network(network)
        {
            self.held = Some(previous.clone());
        }
        self.snapshot = snapshot;
    }

    /// Whether a row holds a text field the person may be typing into.
    fn input_open(&self) -> bool {
        matches!(self.expanded, Some(Expanded::Password { .. }))
    }

    /// The panel after a background change. While a field is open the
    /// change waits for it to close or be submitted, so a submission never
    /// races a replacement; only the network leaving the list is said, in
    /// its row.
    fn republish(&mut self) -> Option<PanelContent> {
        if let Some(Expanded::Password { network, error }) = &mut self.expanded {
            let gone = !self.snapshot.networks.iter().any(|n| n.id == *network);
            if gone && error.is_none() {
                *error = Some(fl!("shell-wifi-out-of-range"));
                return Some(self.panel());
            }
        }
        (!self.input_open()).then(|| self.panel())
    }

    /// One action from the panel, and what it shows then.
    async fn act(&mut self, event: InteractionEvent) -> Option<PanelContent> {
        let InteractionEvent::Invoke {
            target,
            action_key,
            value,
        } = event;
        self.error = None;
        match (target, action_key.as_str()) {
            (InteractionTarget::Content, RADIO) => {
                let enable = self.radio == Some(false);
                self.expanded = None;
                match self.backend.set_radio(enable).await {
                    Ok(snapshot) => {
                        self.radio = Some(enable);
                        self.snapshot = normalize_snapshot(snapshot);
                        // A radio that just came on has no list yet.
                        self.rescan = enable;
                    }
                    Err(error) => self.fail(error),
                }
            }
            // Settings joins hidden networks, with every security they use.
            (InteractionTarget::Content, JOIN_OTHER) => self.open_settings_view("hidden"),
            (InteractionTarget::Content, SETTINGS) => self.open_settings(None),
            (InteractionTarget::Content, REFRESH) => self.rescan = true,
            (InteractionTarget::Content, AIRPLANE_OFF) => {
                if let Err(error) = canopa_services::rfkill::set(false).await {
                    self.error = Some(fl!(
                        "shell-network-airplane-refused",
                        reason = error.to_string()
                    ));
                }
            }
            (InteractionTarget::Item { id }, key) => self.item_action(id, key, value).await,
            _ => return None,
        }
        Some(self.panel())
    }

    async fn item_action(&mut self, id: String, key: &str, value: Option<String>) {
        match key {
            CONNECT => self.join(&id, None).await,
            MORE => {
                self.expanded = match self.expanded {
                    Some(Expanded::More(ref open)) if *open == id => None,
                    _ => Some(Expanded::More(id)),
                }
            }
            CANCEL => self.expanded = None,
            PASSWORD => self.join(&id, Some(value.unwrap_or_default())).await,
            RETRY if id == NOTE => self.rescan = true,
            DISCONNECT => {
                if let Some(device) = self.snapshot.device_id.clone() {
                    self.expanded = None;
                    match self.backend.disconnect(device).await {
                        Ok(snapshot) => self.snapshot = normalize_snapshot(snapshot),
                        Err(error) => self.fail(error),
                    }
                }
            }
            FORGET => {
                if let Some(request) = self.request(&id, None) {
                    self.expanded = None;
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
    }

    /// Join a network from its row, with a password typed into it.
    async fn join(&mut self, id: &str, credential: Option<String>) {
        let Some(network) = self.network(id).cloned() else {
            // Still out of range: the row keeps saying so.
            if let Some(Expanded::Password { network, error }) = &mut self.expanded
                && network == id
            {
                *error = Some(fl!("shell-wifi-out-of-range"));
            }
            return;
        };
        if credential
            .as_deref()
            .is_some_and(|password| !passphrase_is_valid(password))
        {
            self.expanded = Some(Expanded::Password {
                network: network.id,
                error: Some(fl!("shell-wifi-password-length")),
            });
            return;
        }
        if self.connecting_network_id.is_some() {
            return;
        }
        if network.active {
            // The row of the network in use opens its actions.
            self.expanded = Some(Expanded::More(network.id));
            return;
        }
        if credential.is_none() && !network.known {
            match network.security {
                WifiSecurity::Enterprise => {
                    self.expanded = Some(Expanded::Enterprise(network.id));
                    return;
                }
                WifiSecurity::Personal => {
                    self.expanded = Some(Expanded::Password {
                        network: network.id,
                        error: None,
                    });
                    return;
                }
                WifiSecurity::Open => {}
            }
        }
        let Some(request) = self.request(id, credential) else {
            return;
        };
        self.connect(request, &network).await;
    }

    /// One connection attempt, with the row's spinner while it runs.
    async fn connect(&mut self, request: WifiConnectRequest, network: &WifiNetwork) {
        let typed = request.credential.is_some();
        self.connecting_network_id = Some(network.id.clone());
        // A field stays open while its join runs, so the panel holds still
        // and a refusal lands under it.
        if !self.input_open() {
            self.expanded = None;
        }
        let _ = self.progress.send(self.panel());
        let result = self.backend.connect(request).await;
        self.connecting_network_id = None;
        match result {
            Ok(snapshot) => {
                self.snapshot = normalize_snapshot(snapshot);
                self.expanded = None;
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
                self.expanded = Some(Expanded::Password {
                    network: network.id.clone(),
                    error: Some(message),
                });
            }
            Err(error) => {
                self.expanded = Some(Expanded::Failed {
                    network: network.id.clone(),
                    message: user_message_for_error(error.category()),
                });
            }
        }
    }

    fn fail(&mut self, error: WifiBackendError) {
        self.error = Some(user_message_for_error(error.category()));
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
        let network = match &self.expanded {
            Some(
                Expanded::More(network)
                | Expanded::Enterprise(network)
                | Expanded::Failed { network, .. },
            ) => network,
            Some(Expanded::Password { .. }) | None => return,
        };
        let present = self.network(network).is_some_and(|found| {
            // "⋯" belongs to the network in use.
            !matches!(self.expanded, Some(Expanded::More(_))) || found.active
        });
        if !present || self.radio == Some(false) {
            self.expanded = None;
        }
    }

    async fn read_connectivity(&mut self) {
        let Some(system) = &self.status else {
            return;
        };
        use canopa_services::ServiceState;
        // The Wi-Fi link's own reachability, never the status-wide one,
        // which may describe Ethernet.
        self.connectivity = match canopa_services::network::status::read(system).await {
            Ok(ServiceState::Available(status)) => status.wifi.and_then(|wifi| wifi.connectivity),
            _ => None,
        };
        self.portal_uri = None;
        if self.connectivity == Some(Connectivity::Portal)
            && let Ok(manager) = zbus::Proxy::new(
                system,
                "org.freedesktop.NetworkManager",
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.NetworkManager",
            )
            .await
        {
            self.portal_uri = manager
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
        if let Some(uri) = self.portal_uri.clone() {
            self.open(vec!["xdg-open".into(), uri]);
        }
    }

    /// The panel for the current state.
    fn panel(&self) -> PanelContent {
        let mut content = PanelContent::new(fl!("shell-wifi-title"));
        content.error = self.error.clone();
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
            let row = if self.airplane.borrow().enabled {
                // Airplane mode switched Wi-Fi off: say so, and offer to end it.
                content.actions.push(PanelAction::new(
                    AIRPLANE_OFF,
                    fl!("shell-wifi-airplane-off"),
                ));
                status_row("off", symbol::AIRPLANE, fl!("shell-network-airplane"))
            } else {
                status_row("off", symbol::WIFI_OFF, fl!("shell-wifi-off"))
            };
            content.sections.push(section("status", "", vec![row]));
            content.actions.push(settings_action());
            return content;
        }
        content.busy = self.scanning;
        let (current, nearby): (Vec<_>, Vec<_>) =
            self.snapshot.networks.iter().partition(|n| n.active);
        let current: Vec<_> = current.into_iter().map(|n| self.row(n)).collect();
        let has_current = !current.is_empty();
        if has_current {
            content.sections.push(section("current", "", current));
        }
        let mut rows: Vec<_> = nearby.into_iter().map(|n| self.row(n)).collect();
        // An open password field whose network left the list keeps its row.
        if let (Some(Expanded::Password { network, .. }), Some(held)) = (&self.expanded, &self.held)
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
            rows.push(if self.scanning {
                status_row("empty", symbol::signal(0), fl!("shell-wifi-looking"))
            } else {
                status_row("empty", symbol::signal(0), fl!("shell-wifi-none-found"))
            });
        }
        if !rows.is_empty() {
            content.sections.push(section("nearby", "", rows));
        }
        if self.scan_failed && !self.scanning {
            let mut note = status_row(NOTE, symbol::signal(0), fl!("shell-wifi-scan-failed"));
            note.symbol = Some("view-refresh-symbolic".into());
            note.actions
                .push(PanelAction::new(RETRY, fl!("shell-wifi-try-again")).primary());
            content.sections.push(section("note", "", vec![note]));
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
            row.body = Some(match self.connectivity {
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
        match &self.expanded {
            Some(Expanded::More(id)) if *id == network.id && network.active => {
                if self.connectivity == Some(Connectivity::Portal) && self.portal_uri.is_some() {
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
/// draws them with `canopa_ui::network_glyphs`.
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

/// What the panel says when the daemon's list cannot be read.
fn unavailable(category: WifiBackendErrorCategory) -> PanelContent {
    PanelContent::error(
        fl!("shell-wifi-unavailable"),
        user_message_for_error(category),
    )
}

fn normalize_snapshot(mut snapshot: WifiSnapshot) -> WifiSnapshot {
    let mut collapsed: std::collections::HashMap<String, WifiNetwork> =
        std::collections::HashMap::new();

    for network in snapshot.networks {
        match collapsed.get_mut(&network.id) {
            Some(current) if better_representative(&network, current) => *current = network,
            Some(_) => {}
            None => {
                collapsed.insert(network.id.clone(), network);
            }
        }
    }

    let mut networks: Vec<_> = collapsed.into_values().collect();
    networks.sort_by(compare_network_rows);
    snapshot.networks = networks;
    snapshot
}

fn better_representative(candidate: &WifiNetwork, current: &WifiNetwork) -> bool {
    candidate
        .active
        .cmp(&current.active)
        .then(candidate.known.cmp(&current.known))
        .then(candidate.signal_strength.cmp(&current.signal_strength))
        .then_with(|| current.id.cmp(&candidate.id))
        .is_gt()
}

fn compare_network_rows(left: &WifiNetwork, right: &WifiNetwork) -> std::cmp::Ordering {
    right
        .active
        .cmp(&left.active)
        .then(right.known.cmp(&left.known))
        .then(right.signal_strength.cmp(&left.signal_strength))
        .then(left.label.cmp(&right.label))
        .then(left.id.cmp(&right.id))
}

fn user_message_for_error(category: WifiBackendErrorCategory) -> String {
    match category {
        WifiBackendErrorCategory::TargetChanged => fl!("shell-wifi-error-target-changed"),
        WifiBackendErrorCategory::NoControl => fl!("shell-wifi-error-no-control"),
        WifiBackendErrorCategory::ScanFailed => fl!("shell-wifi-error-scan-failed"),
        WifiBackendErrorCategory::ConnectionFailed => fl!("shell-wifi-error-connection-failed"),
        WifiBackendErrorCategory::CredentialRejected => fl!("shell-wifi-error-credential-rejected"),
        WifiBackendErrorCategory::UnsupportedNetwork => fl!("shell-wifi-error-unsupported"),
        WifiBackendErrorCategory::AuthorizationRequired => {
            fl!("shell-wifi-error-authorization-required")
        }
    }
}

/// Open `argv` (Settings, the sign-in page) as a desktop application, as the
/// launcher does.
fn launch(argv: Vec<String>) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        if let Err(error) = crate::app_launch::launch(&argv).await {
            tracing::warn!(target: "canopa_shell::panels", "cannot start {}: {error}", argv[0]);
        }
    })
}

#[cfg(test)]
mod tests;
