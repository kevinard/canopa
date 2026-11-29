use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// A daemon with a fixed list. Joins succeed unless `refusals` says otherwise;
/// a joined network becomes the active, saved one.
#[derive(Default)]
struct Fake {
    /// NetworkManager rather than iwd.
    network_manager: bool,
    networks: Vec<WifiNetwork>,
    scan_fails: bool,
    refusals: VecDeque<WifiBackendErrorCategory>,
    calls: Arc<Mutex<Vec<String>>>,
}

fn network(label: &str, security: WifiSecurity, strength: u8, known: bool) -> WifiNetwork {
    WifiNetwork {
        id: label.to_lowercase(),
        label: label.into(),
        signal_strength: strength,
        security,
        known,
        active: false,
    }
}

impl Fake {
    fn home() -> Self {
        let mut home = network("Home", WifiSecurity::Personal, 80, true);
        home.active = true;
        Self {
            networks: vec![
                network("Neighbour", WifiSecurity::Personal, 30, false),
                network("Cafe", WifiSecurity::Open, 60, false),
                home,
                network("eduroam", WifiSecurity::Enterprise, 40, false),
            ],
            ..Default::default()
        }
    }

    fn snapshot(&self) -> WifiSnapshot {
        WifiSnapshot {
            device_id: Some("device".into()),
            networks: self.networks.clone(),
            scanning: false,
        }
    }
}

impl WifiControlBackend for Fake {
    fn name(&self) -> BackendName {
        if self.network_manager {
            BackendName::NetworkManager
        } else {
            BackendName::Iwd
        }
    }
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            can_scan_while_connecting: false,
        }
    }
    fn initial_snapshot(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
        let snapshot = self.snapshot();
        Box::pin(async move { Ok(snapshot) })
    }
    fn scan(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
        let result = if self.scan_fails {
            Err(WifiBackendError::new(WifiBackendErrorCategory::ScanFailed))
        } else {
            Ok(self.snapshot())
        };
        Box::pin(async move { result })
    }
    fn radio(&mut self) -> WifiBackendFuture<'_, Option<bool>> {
        Box::pin(async { Ok(Some(true)) })
    }
    fn connect(&mut self, request: WifiConnectRequest) -> WifiBackendFuture<'_, WifiSnapshot> {
        self.calls.lock().unwrap().push(format!(
            "connect {} {}",
            request.label,
            request.credential.as_deref().unwrap_or("-")
        ));
        if let Some(refusal) = self.refusals.pop_front() {
            return Box::pin(async move { Err(WifiBackendError::new(refusal)) });
        }
        for network in &mut self.networks {
            network.active = network.label == request.label;
            network.known |= network.active;
        }
        let snapshot = self.snapshot();
        Box::pin(async move { Ok(snapshot) })
    }
}

type Launched = Arc<Mutex<Vec<Vec<String>>>>;

async fn provider(fake: Fake) -> (WifiPanelProvider<Fake>, Launched) {
    let launched = Launched::default();
    let mut provider = WifiPanelProvider::new(fake);
    let record = launched.clone();
    provider.set_launcher(Box::new(move |argv| {
        record.lock().unwrap().push(argv);
        Box::pin(async {})
    }));
    provider.rich_initial().await.unwrap();
    provider.rich_scan().await.unwrap();
    (provider, launched)
}

fn invoke(item: &str, key: &str, value: Option<&str>) -> InteractionEvent {
    InteractionEvent::Invoke {
        target: InteractionTarget::Item { id: item.into() },
        action_key: key.into(),
        value: value.map(Into::into),
    }
}

fn row<'a>(panel: &'a PanelContent, id: &str) -> &'a PanelItem {
    panel
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find(|item| item.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn keys(item: &PanelItem) -> Vec<&str> {
    item.actions
        .iter()
        .map(|action| action.key.as_str())
        .collect()
}

#[tokio::test]
async fn the_network_in_use_leads_and_each_other_row_joins_on_click() {
    let _english = crate::i18n_testing::english();
    let (provider, _) = provider(Fake::home()).await;
    let panel = provider.panel();
    assert!(panel.validate().is_ok());
    assert_eq!(panel.actions[0].key, RADIO);
    assert_eq!(panel.actions[0].pressed, Some(true));
    let sections: Vec<_> = panel
        .sections
        .iter()
        .map(|section| {
            section
                .items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        sections,
        [vec!["Home"], vec!["Cafe", "eduroam", "Neighbour"]]
    );
    let home = row(&panel, "home");
    assert!(home.current);
    assert_eq!(home.body.as_deref(), Some("Connected"));
    assert_eq!(keys(home), [MORE]);
    let cafe = row(&panel, "cafe");
    assert_eq!((cafe.body.as_ref(), cafe.badge.as_ref()), (None, None));
    assert_eq!(keys(cafe), [CONNECT]);
    assert!(row(&panel, "neighbour").badge.is_some());
    let footer: Vec<_> = panel.actions[1..].iter().map(|a| a.key.as_str()).collect();
    assert_eq!(footer, [JOIN_OTHER, SETTINGS]);
}

#[tokio::test]
async fn more_offers_the_network_in_use_its_actions() {
    let _english = crate::i18n_testing::english();
    let (mut provider, launched) = provider(Fake::home()).await;
    provider
        .handle_rich(invoke("home", MORE, None))
        .await
        .unwrap();
    let panel = provider.panel();
    let home = row(&panel, "home");
    assert_eq!(keys(home), [MORE, DISCONNECT, FORGET, DETAILS]);
    provider
        .handle_rich(invoke("home", DETAILS, None))
        .await
        .unwrap();
    let launched = launched.lock().unwrap();
    assert_eq!(
        launched[0],
        [
            "canopa-settings",
            "--page",
            "network",
            "--network=Home",
            "--security=personal",
            "--view",
            "details"
        ]
    );
}

#[tokio::test]
async fn a_password_opens_in_the_row_says_when_it_is_wrong_and_cancels() {
    let _english = crate::i18n_testing::english();
    let mut fake = Fake::home();
    // iwd reports a wrong passphrase as a plain failed connection, which may
    // be something else; NetworkManager says the secret was refused.
    fake.refusals
        .push_back(WifiBackendErrorCategory::ConnectionFailed);
    fake.refusals
        .push_back(WifiBackendErrorCategory::CredentialRejected);
    let calls = fake.calls.clone();
    let (mut provider, _) = provider(fake).await;
    provider
        .handle_rich(invoke("neighbour", CONNECT, None))
        .await
        .unwrap();
    let input = row(&provider.panel(), "neighbour").input.clone().unwrap();
    assert!(input.secret && input.error.is_none());
    assert_eq!(input.cancel.as_deref(), Some(CANCEL));
    assert!(
        calls.lock().unwrap().is_empty(),
        "nothing joins before the password"
    );

    // Too short: said at once, without a spinner or an attempt.
    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("nope")))
        .await
        .unwrap();
    let neighbour = row(&provider.panel(), "neighbour").clone();
    assert!(!neighbour.busy);
    assert_eq!(
        neighbour.input.unwrap().error,
        Some(fl!("shell-wifi-password-length"))
    );
    assert!(calls.lock().unwrap().is_empty());

    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("wrongpass")))
        .await
        .unwrap();
    let neighbour = row(&provider.panel(), "neighbour").clone();
    assert_eq!(
        neighbour.input.as_ref().unwrap().error,
        Some(fl!("shell-wifi-check-password"))
    );
    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("wrongpass")))
        .await
        .unwrap();
    let neighbour = row(&provider.panel(), "neighbour").clone();
    assert_eq!(
        neighbour.input.as_ref().unwrap().error,
        Some(fl!("shell-wifi-wrong-password"))
    );
    assert_eq!(keys(&neighbour), [CONNECT, PASSWORD, CANCEL]);
    assert_eq!(neighbour.actions[1].label, "Join");

    provider
        .handle_rich(invoke("neighbour", CANCEL, None))
        .await
        .unwrap();
    assert!(row(&provider.panel(), "neighbour").input.is_none());

    provider
        .handle_rich(invoke("neighbour", CONNECT, None))
        .await
        .unwrap();
    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("rightpass")))
        .await
        .unwrap();
    assert!(row(&provider.panel(), "neighbour").current);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            "connect Neighbour wrongpass",
            "connect Neighbour wrongpass",
            "connect Neighbour rightpass"
        ]
    );
}

#[tokio::test]
async fn an_unknown_enterprise_network_is_set_up_in_settings() {
    let _english = crate::i18n_testing::english();
    // iwd needs a provisioning file, which the panel says as Settings does.
    let (mut iwd, _) = provider(Fake::home()).await;
    iwd.handle_rich(invoke("eduroam", CONNECT, None))
        .await
        .unwrap();
    let eduroam = row(&iwd.panel(), "eduroam").clone();
    // A note under the row: too long for the status beside the name.
    assert_eq!(eduroam.body, None);
    assert_eq!(
        eduroam.metadata[0].label,
        fl!("shell-wifi-needs-provisioning", network = "eduroam")
    );
    assert_eq!(keys(&eduroam), [CONNECT]);

    let (mut provider, launched) = provider(Fake {
        network_manager: true,
        ..Fake::home()
    })
    .await;
    provider
        .handle_rich(invoke("eduroam", CONNECT, None))
        .await
        .unwrap();
    let eduroam = row(&provider.panel(), "eduroam").clone();
    assert_eq!(eduroam.body, None, "no claim about what it needs");
    assert_eq!(keys(&eduroam), [CONNECT, SET_UP]);
    provider
        .handle_rich(invoke("eduroam", SET_UP, None))
        .await
        .unwrap();
    assert_eq!(
        launched.lock().unwrap()[0][3..],
        [
            "--network=eduroam",
            "--security=enterprise",
            "--view",
            "join"
        ]
    );
}

#[tokio::test]
async fn while_one_network_joins_everything_stays_published_for_the_host_to_hold() {
    let _english = crate::i18n_testing::english();
    let (mut provider, _) = provider(Fake::home()).await;
    let (sender, mut progress) = tokio::sync::mpsc::unbounded_channel();
    provider.stream_progress(sender);
    provider
        .handle_rich(invoke("cafe", CONNECT, None))
        .await
        .unwrap();
    let Ok(View::Panel(joining)) = progress.try_recv() else {
        panic!("progress while joining")
    };
    // The busy row is what holds the panel; nothing disappears, so the
    // host can show the rest disabled and nothing shifts.
    let cafe = row(&joining, "cafe");
    assert!(cafe.busy && cafe.actions.is_empty());
    assert_eq!(keys(row(&joining, "home")), [MORE]);
    assert_eq!(keys(row(&joining, "neighbour")), [CONNECT]);
    let content_keys: Vec<_> = joining
        .actions
        .iter()
        .map(|action| action.key.as_str())
        .collect();
    assert_eq!(content_keys, [RADIO, JOIN_OTHER, SETTINGS]);
    assert!(row(&provider.panel(), "cafe").current);
}

#[tokio::test]
async fn a_failed_scan_keeps_the_list_and_offers_to_retry() {
    let _english = crate::i18n_testing::english();
    let mut fake = Fake::home();
    fake.scan_fails = true;
    let (mut provider, _) = provider(fake).await;
    let Some(View::Panel(scanning)) = provider.begin_scan() else {
        panic!("rich")
    };
    assert!(scanning.busy);
    assert_eq!(scanning.sections.len(), 2, "the list stays while scanning");
    provider.rich_scan().await.unwrap();
    let panel = provider.panel();
    assert!(!panel.busy && panel.error.is_none());
    assert_eq!(panel.sections[1].items.len(), 3);
    let note = row(&panel, NOTE);
    assert_eq!(keys(note), [RETRY]);
    provider
        .handle_rich(invoke(NOTE, RETRY, None))
        .await
        .unwrap();
    assert!(provider.take_rescan());
}

#[tokio::test]
async fn a_portal_asks_to_sign_in() {
    let _english = crate::i18n_testing::english();
    let (mut provider, launched) = provider(Fake::home()).await;
    // The Wi-Fi link's own reachability, not the status-wide one.
    provider.rich.connectivity = Some(Connectivity::Portal);
    provider
        .handle_rich(invoke("home", MORE, None))
        .await
        .unwrap();
    assert_eq!(
        row(&provider.panel(), "home").actions[1].key,
        DISCONNECT,
        "no sign-in page without NetworkManager's check address"
    );
    provider.rich.portal_uri = Some("http://check.example/".into());
    let panel = provider.panel();
    let home = row(&panel, "home");
    assert_eq!(home.body, Some(fl!("shell-wifi-sign-in")));
    assert_eq!(home.actions[1].key, PORTAL);
    provider
        .handle_rich(invoke("home", PORTAL, None))
        .await
        .unwrap();
    assert_eq!(
        launched.lock().unwrap()[0],
        ["xdg-open", "http://check.example/"]
    );
}

#[tokio::test]
async fn saved_networks_say_so_and_hidden_networks_open_settings() {
    let _english = crate::i18n_testing::english();
    let (mut provider, launched) = provider(Fake {
        networks: vec![network("Atelier", WifiSecurity::Personal, 60, true)],
        ..Default::default()
    })
    .await;
    assert_eq!(
        row(&provider.panel(), "atelier").body,
        Some(fl!("shell-wifi-saved"))
    );
    let panel = provider.panel();
    let join_other = panel
        .actions
        .iter()
        .find(|action| action.key == JOIN_OTHER)
        .unwrap();
    assert_eq!(join_other.label, "Join other network…");
    let invoke = InteractionEvent::Invoke {
        target: InteractionTarget::Content,
        action_key: JOIN_OTHER.into(),
        value: None,
    };
    provider.handle_rich(invoke).await.unwrap();
    let launched = launched.lock().unwrap();
    assert_eq!(
        launched[0],
        ["canopa-settings", "--page", "network", "--view", "hidden"]
    );
    assert_eq!(panel.sections.len(), 1, "no form in the panel");
}

#[tokio::test]
async fn an_open_field_holds_background_changes_until_it_closes() {
    let _english = crate::i18n_testing::english();
    for synchronize in [false, true] {
        let (mut provider, _) = provider(Fake::home()).await;
        provider
            .handle_rich(invoke("neighbour", CONNECT, None))
            .await
            .unwrap();
        // A scan or a daemon change while the password is typed publishes
        // nothing, so an Enter already on its way meets its content.
        assert!(provider.begin_scan().is_none());
        assert!(provider.rich_scan().await.unwrap().is_empty());
        assert!(provider.rich_synchronize().await.unwrap().is_empty());

        // The network leaving the list keeps its row, which says so.
        provider
            .backend
            .networks
            .retain(|network| network.label != "Neighbour");
        let views = if synchronize {
            provider.rich_synchronize().await.unwrap()
        } else {
            provider.rich_scan().await.unwrap()
        };
        let [View::Panel(panel)] = views.as_slice() else {
            panic!("the row says the network left")
        };
        let input = row(panel, "neighbour").input.clone().unwrap();
        assert_eq!(input.error, Some(fl!("shell-wifi-out-of-range")));

        // Joining again says it again; dismissing closes the row.
        provider
            .handle_rich(invoke("neighbour", PASSWORD, Some("password1")))
            .await
            .unwrap();
        assert!(row(&provider.panel(), "neighbour").input.is_some());
        provider
            .handle_rich(invoke("neighbour", CANCEL, None))
            .await
            .unwrap();
        let panel = provider.panel();
        assert!(
            panel
                .sections
                .iter()
                .flat_map(|section| &section.items)
                .all(|item| item.id != "neighbour")
        );
        assert_eq!(provider.rich_scan().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn password_fields_wait_for_a_passphrase_long_enough_to_join() {
    let _english = crate::i18n_testing::english();
    let (mut provider, _) = provider(Fake::home()).await;
    provider
        .handle_rich(invoke("neighbour", CONNECT, None))
        .await
        .unwrap();
    let input = row(&provider.panel(), "neighbour").input.clone().unwrap();
    assert_eq!(input.min_bytes, 8);
    assert_eq!(input.too_short, Some(fl!("shell-wifi-password-too-short")));
    assert!(!input.accepts("seven77") && input.accepts("eight888"));
    // A multibyte passphrase counts bytes, as WPA does.
    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("ééé")))
        .await
        .unwrap();
    assert_eq!(
        row(&provider.panel(), "neighbour")
            .input
            .clone()
            .unwrap()
            .error,
        Some(fl!("shell-wifi-password-length"))
    );
}

#[tokio::test]
async fn a_password_being_tried_keeps_its_row_with_join_and_cancel_inert() {
    let _english = crate::i18n_testing::english();
    let (mut provider, _) = provider(Fake::home()).await;
    let (sender, mut progress) = tokio::sync::mpsc::unbounded_channel();
    provider.stream_progress(sender);
    provider
        .handle_rich(invoke("neighbour", CONNECT, None))
        .await
        .unwrap();
    provider
        .handle_rich(invoke("neighbour", PASSWORD, Some("rightpass")))
        .await
        .unwrap();
    let Ok(View::Panel(trying)) = progress.try_recv() else {
        panic!("progress while the password is tried")
    };
    let neighbour = row(&trying, "neighbour");
    assert!(
        neighbour.busy,
        "the host draws Join and Cancel inert on a busy row"
    );
    let input = neighbour
        .input
        .as_ref()
        .expect("the field and its text stay");
    assert_eq!(input.cancel, None, "Escape promises nothing");
    assert_eq!(keys(neighbour), [PASSWORD, CANCEL], "both stay, disabled");
}

#[cfg(feature = "desktop")]
#[test]
fn symbols_name_the_glyphs_the_shell_draws() {
    use canopa_ui::network_glyphs::Glyph;
    for (bars, name) in (0..).zip(symbol::SIGNAL) {
        assert_eq!(Glyph::from_symbol(name), Some(Glyph::Signal(bars)));
    }
    assert_eq!(Glyph::from_symbol(symbol::WIFI_OFF), Some(Glyph::WifiOff));
    assert_eq!(Glyph::from_symbol(symbol::AIRPLANE), Some(Glyph::Airplane));
    assert_eq!(Glyph::from_symbol(symbol::LOCK), Some(Glyph::Lock));
}
