//! The panel against a fake BlueZ on a private bus.
use super::{link::testing::Shell, *};
use crate::test_bus::TestBus;
use canopa_panel_protocol::v5::{Content, Interaction};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::SeqCst},
};
use zbus::{Proxy, fdo};

const ADAPTER: &str = "/org/bluez/hci0";
const DEVICE: &str = "/org/bluez/hci0/dev_00_11_22_33_44_55";
const AGENT: &str = "/org/canopa/BluetoothAgent";

#[derive(Default)]
struct State {
    scanning: AtomicBool,
    paired: AtomicBool,
    connected: AtomicBool,
    trusted: AtomicBool,
    agent_owner: std::sync::Mutex<Option<String>>,
    registered: AtomicBool,
}
struct Manager(Arc<State>);
struct Adapter(Arc<State>);
struct Device(Arc<State>);

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl Manager {
    fn register_agent(
        &self,
        agent: OwnedObjectPath,
        capability: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        assert_eq!(agent.as_str(), AGENT);
        assert_eq!(capability, "KeyboardDisplay");
        assert!(!self.0.registered.swap(true, SeqCst));
        *self.0.agent_owner.lock().unwrap() = Some(header.sender().unwrap().to_string());
    }
}

#[zbus::interface(name = "org.bluez.Adapter1")]
impl Adapter {
    fn start_discovery(&self) {
        self.0.scanning.store(true, SeqCst);
    }

    fn stop_discovery(&self) {
        self.0.scanning.store(false, SeqCst);
    }

    fn remove_device(&self, device: OwnedObjectPath) {
        assert_eq!(device.as_str(), DEVICE);
        self.0.connected.store(false, SeqCst);
        self.0.paired.store(false, SeqCst);
    }

    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn alias(&self) -> &str {
        "Test adapter"
    }
}

#[zbus::interface(name = "org.bluez.Device1")]
impl Device {
    async fn pair(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> fdo::Result<()> {
        assert!(self.0.registered.load(SeqCst));
        let sender = header.sender().unwrap().to_owned();
        let agent = Proxy::new(connection, sender, AGENT, "org.bluez.Agent1").await?;
        agent
            .call::<_, _, ()>(
                "RequestConfirmation",
                &(OwnedObjectPath::try_from(DEVICE).unwrap(), 42_u32),
            )
            .await?;
        self.0.paired.store(true, SeqCst);
        Ok(())
    }

    fn connect(&self) {
        assert!(self.0.paired.load(SeqCst));
        self.0.connected.store(true, SeqCst);
    }

    fn disconnect(&self) {
        self.0.connected.store(false, SeqCst);
    }

    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(ADAPTER).unwrap()
    }

    #[zbus(property)]
    fn alias(&self) -> &str {
        "Test headphones"
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        self.0.paired.load(SeqCst)
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.0.connected.load(SeqCst)
    }

    #[zbus(property)]
    fn trusted(&self) -> bool {
        self.0.trusted.load(SeqCst)
    }

    #[zbus(property)]
    fn set_trusted(&self, trusted: bool) {
        self.0.trusted.store(trusted, SeqCst);
    }
}

fn has_action(content: &PanelContent, id: &str, key: &str) -> bool {
    content
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .any(|item| item.id == id && item.actions.iter().any(|action| action.key == key))
}

fn confirms(content: &Content) -> bool {
    matches!(content, Content::Form(form) if form.elements.iter().any(
        |element| matches!(element, FormElement::Text { text } if text.contains("000042"))))
}

async fn serve(bus: &TestBus, state: &Arc<State>) -> Connection {
    zbus::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .name("org.bluez")
        .unwrap()
        .serve_at("/", fdo::ObjectManager)
        .unwrap()
        .serve_at("/org/bluez", Manager(state.clone()))
        .unwrap()
        .serve_at(ADAPTER, Adapter(state.clone()))
        .unwrap()
        .serve_at(DEVICE, Device(state.clone()))
        .unwrap()
        .build()
        .await
        .unwrap()
}

/// The panel, with the reading the bar has of `bus`.
async fn panel(bus: &TestBus) -> (Shell, tokio::task::JoinHandle<()>) {
    let (_, snapshots) = watch::channel(Some(Snapshot::read(&bus.connect().await).await));
    let (link, host) = link();
    let panel = tokio::spawn(run(host, snapshots, Some(bus.address.clone())));
    (Shell::new(link), panel)
}

#[tokio::test]
async fn bluetooth_pairs_only_after_confirm_then_reconnects_and_forgets() {
    let _english = crate::i18n_testing::english();
    let bus = TestBus::new();
    let state = Arc::new(State::default());
    let _service = serve(&bus, &state).await;
    let (mut shell, panel) = panel(&bus).await;
    // The very first content already shows the running service.
    let (radio, content) = shell.rich(|_| true).await;
    assert!(has_action(&content, ADAPTER, "scan"));
    assert!(!has_action(&content, DEVICE, "pair"));
    shell.item(radio, ADAPTER, "scan", None);
    let (discovered, _) = shell.rich(|c| has_action(c, DEVICE, "pair")).await;
    shell.item(discovered, DEVICE, "pair", None);
    let question = shell.shown(confirms).await;
    let confirm = Interaction::Form(FormEvent::ButtonActivated {
        element_id: "confirm".into(),
    });
    shell.interact(discovered, confirm.clone());
    assert!(!state.paired.load(SeqCst));
    shell.interact(question.revision, confirm);
    let (connected, _) = shell.rich(|c| has_action(c, DEVICE, "disconnect")).await;
    assert!(state.trusted.load(SeqCst));
    shell.item(connected, DEVICE, "disconnect", None);
    let (disconnected, _) = shell.rich(|c| has_action(c, DEVICE, "connect")).await;
    shell.item(disconnected, DEVICE, "connect", None);
    let (reconnected, _) = shell.rich(|c| has_action(c, DEVICE, "disconnect")).await;
    assert!(state.connected.load(SeqCst));
    // Forgetting removes the pairing, so the row leaves My devices.
    shell.item(reconnected, DEVICE, "forget", None);
    shell.rich(|c| !has_action(c, DEVICE, "forget")).await;
    assert!(!state.paired.load(SeqCst));
    drop(shell);
    panel.await.unwrap();
}

#[tokio::test]
async fn a_pairing_code_leaves_the_panel_before_bluez_has_answered() {
    let _english = crate::i18n_testing::english();
    let (events, _prompts) = mpsc::channel(1);
    let (stop, _stopped) = oneshot::channel();
    let owner = zbus::names::OwnedUniqueName::try_from(":1.1").unwrap();
    let mut bluetooth = Bluetooth {
        snapshot: Snapshot::default(),
        scanning: HashSet::new(),
        pairing: Some(Pairing {
            attempt: Attempt {
                serial: 1,
                owner,
                device: Path::try_from(DEVICE).unwrap(),
            },
            label: "Test headphones".into(),
            // BlueZ never answers.
            task: tokio::spawn(std::future::pending()),
            stop,
            prompt: Some(Prompt {
                question: Question::Confirm(42),
                reply: None,
                entry: String::new(),
                invalid: false,
            }),
        }),
        events,
        serial: 1,
        error: None,
        connection: None,
        bus: None,
    };
    let (link, mut host) = link();
    let mut shell = Shell::new(link);
    bluetooth.publish(&mut host);
    shell.shown(confirms).await;
    let closing = timeout(Duration::from_millis(20), bluetooth.close(&mut host));
    assert!(closing.await.is_err(), "it still waits for BlueZ");
    timeout(Duration::from_millis(20), shell.rich(|_| true))
        .await
        .expect("the list is back");
}

#[tokio::test]
async fn closing_bluetooth_rejects_the_prompt_and_leaves_no_search_or_agent() {
    let _english = crate::i18n_testing::english();
    let bus = TestBus::new();
    let state = Arc::new(State::default());
    let _service = serve(&bus, &state).await;
    let (mut shell, _panel) = panel(&bus).await;
    let (frame, _) = shell.rich(|c| has_action(c, ADAPTER, "scan")).await;
    shell.item(frame, ADAPTER, "scan", None);
    let (frame, _) = shell.rich(|c| has_action(c, DEVICE, "pair")).await;
    shell.item(frame, DEVICE, "pair", None);
    shell.shown(confirms).await;
    shell.close();
    // The panel is back to what it shows when it opens next.
    shell.rich(|c| has_action(c, ADAPTER, "scan")).await;
    let owner = state.agent_owner.lock().unwrap().clone().unwrap();
    let observer = bus.connect().await;
    let dbus = fdo::DBusProxy::new(&observer).await.unwrap();
    assert!(
        !dbus
            .name_has_owner(owner.as_str().try_into().unwrap())
            .await
            .unwrap()
    );
    assert!(!state.paired.load(SeqCst));
}
