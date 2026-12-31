//! The panel's task: one operation at a time, streamed progress, and input
//! that is never kept waiting by a scan.
use super::*;
use canopa_services::{
    ServiceState,
    network::wifi::backends::{RuntimeBackend, choose_backend},
    rfkill,
};
use futures_util::StreamExt;
use link::Event;

enum Step {
    /// Read the list as the panel shows it when it opens.
    Read,
    Scan,
    /// Follow a change while the panel is open.
    Synchronize,
    Act(InteractionEvent),
}

/// Reasons to read the daemon again.
struct Changes {
    /// The network's status, as the bar reads it.
    status: watch::Receiver<()>,
    airplane: watch::Receiver<Airplane>,
    /// Every signal of the daemon. Access points come and go all the time,
    /// so only an open panel follows them.
    daemon: mpsc::Receiver<()>,
}

impl Changes {
    async fn next(&mut self, open: bool) {
        tokio::select! {
            Ok(()) = self.status.changed() => {}
            Ok(()) = self.airplane.changed() => {}
            Some(()) = self.daemon.recv(), if open => {}
            else => std::future::pending().await,
        }
    }
}

/// `status` marks each change of the network's status.
pub(crate) async fn run(mut host: Host, status: watch::Receiver<()>) {
    let mut open = false;
    let (backend, daemon) = loop {
        if let Some(control) = control().await {
            break control;
        }
        let mut content = PanelContent::error(
            fl!("shell-wifi-title"),
            user_message_for_error(WifiBackendErrorCategory::NoControl),
        );
        content
            .actions
            .push(PanelAction::new(REFRESH, fl!("shell-wifi-check-again")));
        host.publish(content);
        // Try again when the panel opens or its action asks to.
        loop {
            let Some(event) = host.next().await else {
                return;
            };
            open = event != Event::Close;
            if open {
                break;
            }
        }
    };
    let airplane = airplane();
    let (progress, joining) = mpsc::unbounded_channel();
    let mut panel = WifiPanel::new(backend, airplane.clone(), progress);
    panel.status = canopa_services::bus::system().await.ok();
    let changes = Changes {
        status,
        airplane,
        daemon,
    };
    serve(panel, host, changes, joining, open).await;
}

/// The daemon in control of Wi-Fi and its changes; `None` when the system
/// bus is out of reach.
async fn control() -> Option<(RuntimeBackend, mpsc::Receiver<()>)> {
    let backend = choose_backend().await?;
    let daemon = backend.changes().await.ok()?;
    Some((backend, daemon))
}

/// Airplane mode from rfkill, for as long as someone reads it.
fn airplane() -> watch::Receiver<Airplane> {
    let (sender, airplane) = watch::channel(Airplane::default());
    tokio::spawn(async move {
        let mut radios = rfkill::watch();
        loop {
            let state = tokio::select! {
                () = sender.closed() => return,
                state = radios.next() => match state {
                    Some(ServiceState::Available(state)) => state,
                    Some(ServiceState::Unavailable) => Airplane::default(),
                    None => return,
                },
            };
            sender.send_if_modified(|current| std::mem::replace(current, state) != state);
        }
    });
    airplane
}

/// Serve the panel until the shell drops it. Opening it shows the list at once
/// and scans in the background: input interrupts the scan, which runs again
/// afterwards. A connection attempt streams progress and holds input until it
/// ends, so no second attempt starts. Closing drops whatever runs, and the
/// backend rolls back an unfinished attempt by itself.
async fn serve<B: WifiControlBackend>(
    mut panel: WifiPanel<B>,
    mut host: Host,
    mut changes: Changes,
    mut joining: mpsc::UnboundedReceiver<PanelContent>,
    mut open: bool,
) {
    let mut next = Some(Step::Read);
    let mut dirty = false;
    let mut rescan = false;
    loop {
        let step = match next.take() {
            Some(step) => step,
            None => tokio::select! {
                biased;
                event = host.next() => match event {
                    None => return,
                    Some(Event::Open) => {
                        open = true;
                        Step::Read
                    }
                    Some(Event::Close) => {
                        open = false;
                        host.publish(panel.close());
                        continue;
                    }
                    Some(Event::Rich { event, .. }) => Step::Act(event),
                    Some(Event::Form(_)) => continue,
                },
                () = changes.next(open) => {
                    if open { Step::Synchronize } else { Step::Read }
                }
            },
        };
        let reading = matches!(step, Step::Read);
        let scanning = matches!(step, Step::Scan);
        if scanning && let Some(content) = panel.begin_scan() {
            host.publish(content);
        }
        let mut closed = false;
        let finished = {
            let work = async {
                match step {
                    Step::Read => Some(panel.read().await),
                    Step::Scan => panel.scan().await,
                    Step::Synchronize => panel.synchronize().await,
                    Step::Act(event) => panel.act(event).await,
                }
            };
            tokio::pin!(work);
            // Only a connection attempt streams progress.
            let mut busy = false;
            loop {
                tokio::select! {
                    biased;
                    content = &mut work => {
                        while let Ok(content) = joining.try_recv() {
                            busy = true;
                            host.publish(content);
                        }
                        // What was sent during the attempt is stale, but a close counts.
                        while busy && !closed && let Some(event) = host.try_next() {
                            closed = event == Event::Close;
                        }
                        if let Some(content) = content && !closed {
                            host.publish(content);
                        }
                        break true;
                    }
                    Some(content) = joining.recv() => {
                        busy = true;
                        host.publish(content);
                    }
                    event = host.next() => match event {
                        None => return,
                        Some(Event::Close) => {
                            closed = true;
                            break false;
                        }
                        Some(Event::Open) => {
                            open = true;
                            next = Some(Step::Read);
                            break false;
                        }
                        // A background reading yields to input and runs again.
                        Some(Event::Rich { event, .. }) if !busy => {
                            dirty = true;
                            rescan |= scanning || reading;
                            next = Some(Step::Act(event));
                            break false;
                        }
                        // During an attempt the busy row holds the panel.
                        Some(Event::Rich { .. } | Event::Form(_)) => {}
                    },
                    () = changes.next(open) => dirty = true,
                }
            }
        };
        if closed {
            open = false;
            (dirty, rescan) = (false, false);
            while joining.try_recv().is_ok() {}
            host.publish(panel.close());
            // What was cut short is read again for the next opening.
            next = Some(Step::Read);
        } else if finished {
            let changed = std::mem::take(&mut dirty);
            if open && (reading || std::mem::take(&mut rescan) || panel.take_rescan()) {
                next = Some(Step::Scan);
            } else if changed {
                next = Some(if open { Step::Synchronize } else { Step::Read });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{link::testing::Shell, *};
    use canopa_panel_protocol::PanelItem;
    use canopa_services::{
        network::wifi::{BackendCapabilities, WifiBackendFuture},
        testing::{TestBus, wifi},
    };
    use std::sync::{Arc, Mutex, atomic::Ordering::SeqCst};

    /// One unknown secured network, whose joins never end.
    #[derive(Default)]
    struct Stuck {
        passwords: Arc<Mutex<Vec<Option<String>>>>,
    }

    impl WifiControlBackend for Stuck {
        fn name(&self) -> BackendName {
            BackendName::Iwd
        }
        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities {
                can_scan_while_connecting: false,
            }
        }
        fn initial_snapshot(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
            Box::pin(async {
                Ok(WifiSnapshot {
                    device_id: Some("device".into()),
                    networks: vec![WifiNetwork {
                        id: "home".into(),
                        label: "Home".into(),
                        signal_strength: 80,
                        security: WifiSecurity::Personal,
                        known: false,
                        active: false,
                    }],
                    scanning: false,
                })
            })
        }
        fn scan(&mut self) -> WifiBackendFuture<'_, WifiSnapshot> {
            self.initial_snapshot()
        }
        fn connect(&mut self, request: WifiConnectRequest) -> WifiBackendFuture<'_, WifiSnapshot> {
            self.passwords.lock().unwrap().push(request.credential);
            Box::pin(std::future::pending())
        }
    }

    fn start<B: WifiControlBackend + Send + 'static>(
        backend: B,
        daemon: mpsc::Receiver<()>,
        launch: Launcher,
    ) -> Shell {
        let (link, host) = link();
        let airplane = watch::channel(Airplane::default()).1;
        let (progress, joining) = mpsc::unbounded_channel();
        let mut panel = WifiPanel::new(backend, airplane.clone(), progress);
        panel.launch = launch;
        let changes = Changes {
            status: watch::channel(()).1,
            airplane,
            daemon,
        };
        tokio::spawn(serve(panel, host, changes, joining, false));
        Shell::new(link)
    }

    fn row(content: &PanelContent) -> &PanelItem {
        &content.sections[0].items[0]
    }

    fn listed(content: &PanelContent) -> bool {
        !content.busy && !row(content).actions.is_empty()
    }

    #[tokio::test]
    async fn a_typed_password_is_submitted_once_and_closing_forgets_the_attempt() {
        let _english = crate::i18n_testing::english();
        let passwords = Arc::default();
        let backend = Stuck {
            passwords: Arc::clone(&passwords),
        };
        let mut shell = start(backend, mpsc::channel(1).1, Box::new(launch));
        // There before the panel opens, and unchanged as it does.
        let (at_rest, content) = shell.rich(|_| true).await;
        assert!(content.busy && row(&content).title == "Home");
        shell.open();
        let (list, _) = shell.rich(listed).await;
        assert_eq!(
            list,
            at_rest + 1,
            "opening replaces only what the scan changed"
        );
        shell.item(list, "home", CONNECT, None);
        let (prompt, _) = shell.rich(|c| row(c).input.is_some()).await;
        shell.item(prompt, "home", PASSWORD, Some("test-password"));
        shell.item(prompt, "home", PASSWORD, Some("again-again"));
        shell.rich(|c| row(c).busy).await;
        shell.close();
        let (_, closed) = shell.rich(|c| !row(c).busy).await;
        assert!(row(&closed).input.is_none(), "nothing stays open");
        assert_eq!(
            *passwords.lock().unwrap(),
            [Some("test-password".to_owned())]
        );
    }

    #[tokio::test]
    async fn closing_right_after_network_settings_still_opens_them() {
        let _english = crate::i18n_testing::english();
        let (opened, mut launches) = mpsc::unbounded_channel();
        // The session takes a moment to accept the program.
        let launch: Launcher = Box::new(move |argv| {
            let opened = opened.clone();
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                opened.send(argv).unwrap();
            })
        });
        let mut shell = start(Stuck::default(), mpsc::channel(1).1, launch);
        shell.open();
        let (list, _) = shell.rich(listed).await;
        shell.invoke(list, InteractionTarget::Content, SETTINGS, None);
        shell.close();
        assert_eq!(
            launches.recv().await.unwrap(),
            ["canopa-settings", "--page", "network"]
        );
    }

    #[tokio::test]
    async fn closing_during_an_attempt_rolls_its_profile_back() {
        let _english = crate::i18n_testing::english();
        // An activation that never completes, closed before NetworkManager
        // has answered with the profile it created, or after.
        for delay_reply in [true, false] {
            roll_back(delay_reply).await;
        }
    }

    async fn roll_back(delay_reply: bool) {
        let bus = TestBus::new();
        let manager = wifi::NetworkManager::serve(&bus, 1, delay_reply).await;
        // A network that is neither saved nor in use.
        let cafe = wifi::path("/accesspoints/cafe");
        let access_point = wifi::AccessPoint {
            ssid: b"Cafe".to_vec(),
            rsn: 0x100,
        };
        let server = manager.service.object_server();
        server.at(&cafe, access_point).await.unwrap();
        manager.aps.lock().unwrap().push(cafe);
        let backend = RuntimeBackend::with_connection(bus.connect().await)
            .await
            .unwrap();
        let daemon = backend.changes().await.unwrap();
        let mut shell = start(backend, daemon, Box::new(launch));
        shell.open();
        let network = |content: &PanelContent| {
            content
                .sections
                .iter()
                .flat_map(|section| &section.items)
                .find(|item| item.title == "Cafe")
                .cloned()
        };
        let (list, content) = shell
            .rich(|c| !c.busy && network(c).is_some_and(|row| !row.actions.is_empty()))
            .await;
        let id = network(&content).unwrap().id;
        shell.item(list, &id, CONNECT, None);
        let (prompt, _) = shell
            .rich(|c| network(c).is_some_and(|row| row.input.is_some()))
            .await;
        shell.item(prompt, &id, PASSWORD, Some("test-passphrase"));
        let until = async |flag: &std::sync::atomic::AtomicBool| {
            tokio::time::timeout(Duration::from_secs(5), async {
                while !flag.load(SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("NetworkManager did not get the call")
        };
        let begun = if delay_reply {
            &manager.created
        } else {
            &manager.observed
        };
        until(begun).await;
        assert!(manager.created.load(SeqCst) && !manager.deleted.load(SeqCst));
        shell.close();
        until(&manager.deleted).await;
        until(&manager.deactivated).await;
    }
}
