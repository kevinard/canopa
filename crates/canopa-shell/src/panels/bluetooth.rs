//! BlueZ discovery and application-local pairing through
//! [`canopa_services::bluetooth`]. The agent is never made the default agent
//! and accepts requests only for the device the user selected.
use super::{link::Event, *};
use anyhow::{Context, Result, ensure};
use canopa_panel_protocol::{
    PanelAction, PanelContent,
    v5::{FormContent, FormElement, FormEvent},
};
use canopa_services::bluetooth::{
    self as bluez, AgentEvent, Attempt, PairingRequest, Question, Snapshot,
};
use std::{collections::HashSet, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use zbus::{Connection, zvariant::OwnedObjectPath};

const QUERY_TIMEOUT: Duration = Duration::from_secs(1);

type Path = OwnedObjectPath;

fn content(snapshot: &Snapshot, scanning: &HashSet<Path>, error: Option<&str>) -> PanelContent {
    let mut content = PanelContent::new(fl!("shell-bluetooth-title"));
    content.error = error.map(str::to_owned);
    if snapshot.adapters.is_empty() {
        let message = if snapshot.owner.is_some() {
            fl!("shell-bluetooth-no-adapters")
        } else {
            fl!("shell-bluetooth-unavailable")
        };
        content
            .sections
            .push(section("status", "", vec![item("unavailable", message)]));
    }
    let several = snapshot.adapters.len() > 1;
    for adapter in &snapshot.adapters {
        let active_scan = scanning.contains(&adapter.path);
        // The radio: a switch, and the search for devices to pair.
        let title = if several {
            adapter.label.clone()
        } else {
            fl!("shell-bluetooth-title")
        };
        let mut radio = item(adapter.path.as_str(), title);
        radio.body = Some(if active_scan {
            fl!("shell-bluetooth-searching")
        } else if adapter.powered {
            fl!("shell-bluetooth-visible-as", name = adapter.label.clone())
        } else {
            fl!("shell-switch-off")
        });
        radio.actions.push(
            PanelAction::new(
                if adapter.powered { "off" } else { "on" },
                fl!("shell-bluetooth-title"),
            )
            .pressed(adapter.powered),
        );
        if adapter.powered {
            radio.actions.push(if active_scan {
                PanelAction::new("stop", fl!("shell-bluetooth-stop-searching"))
            } else {
                PanelAction::new("scan", fl!("shell-bluetooth-find-devices"))
            });
        }
        content
            .sections
            .push(section(adapter.path.as_str(), "", vec![radio]));
        if !adapter.powered {
            continue;
        }
        let devices: Vec<_> = snapshot
            .devices
            .iter()
            .filter(|d| d.adapter == adapter.path)
            .collect();
        // Paired devices, connected first: connect, disconnect or forget each.
        let mut mine: Vec<PanelItem> = devices
            .iter()
            .filter(|d| d.paired || d.connected)
            .map(|device| {
                let mut row = item(device.path.as_str(), device.label.as_str());
                let mut status = vec![if device.connected {
                    fl!("shell-bluetooth-connected")
                } else {
                    fl!("shell-bluetooth-not-connected")
                }];
                if let Some(battery) = device.battery {
                    status.push(fl!(
                        "shell-bluetooth-battery",
                        level = canopa_i18n::format::percent(f64::from(battery))
                    ));
                }
                row.body = Some(status.join(" · "));
                row.actions.push(if device.connected {
                    PanelAction::new("disconnect", fl!("shell-bluetooth-disconnect"))
                } else {
                    PanelAction::new("connect", fl!("shell-bluetooth-connect"))
                });
                if device.paired {
                    row.actions.push(
                        PanelAction::new("forget", fl!("shell-bluetooth-forget")).destructive(),
                    );
                }
                row
            })
            .collect();
        if mine.is_empty() {
            let mut empty = item(
                format!("{}/none", adapter.path.as_str()),
                fl!("shell-bluetooth-no-paired"),
            );
            empty.body = Some(fl!("shell-bluetooth-no-paired-hint"));
            mine.push(empty);
        }
        content.sections.push(section(
            &format!("{}/mine", adapter.path.as_str()),
            &fl!("shell-bluetooth-my-devices"),
            mine,
        ));
        // Devices in range that are not paired yet, while searching.
        if active_scan {
            let mut others: Vec<PanelItem> = devices
                .iter()
                .filter(|d| !d.paired && !d.connected)
                .map(|device| {
                    let mut row = item(device.path.as_str(), device.label.as_str());
                    row.body = Some(fl!("shell-bluetooth-available"));
                    row.actions
                        .push(PanelAction::new("pair", fl!("shell-bluetooth-pair")));
                    row
                })
                .collect();
            if others.is_empty() {
                others.push(item(
                    format!("{}/searching", adapter.path.as_str()),
                    fl!("shell-bluetooth-searching"),
                ));
            }
            content.sections.push(section(
                &format!("{}/others", adapter.path.as_str()),
                &fl!("shell-bluetooth-other-devices"),
                others,
            ));
        }
    }
    content
}

fn question_label(question: &Question) -> String {
    match question {
        // Codes are passed as text: they keep their leading zeros and no grouping.
        Question::Confirm(code) => {
            fl!("shell-bluetooth-confirm-code", code = format!("{code:06}"))
        }
        Question::Authorize => fl!("shell-bluetooth-authorize"),
        Question::Service => fl!("shell-bluetooth-service"),
        Question::Pin => fl!("shell-bluetooth-enter-pin"),
        Question::Passkey => fl!("shell-bluetooth-enter-passkey"),
        Question::DisplayPinCode(pincode) => {
            fl!("shell-bluetooth-type-pin", pin = pincode.to_string())
        }
        Question::DisplayPasskey { passkey, entered } => fl!(
            "shell-bluetooth-type-passkey",
            passkey = format!("{passkey:06}"),
            entered = u64::from(*entered.min(&6))
        ),
    }
}

struct Prompt {
    question: Question,
    reply: Option<oneshot::Sender<String>>,
    entry: String,
    invalid: bool,
}

impl Prompt {
    fn submit(&mut self) -> bool {
        if let Some(value) = self.question.accepts(&self.entry) {
            if let Some(reply) = self.reply.take() {
                let _ = reply.send(value);
            }
            true
        } else {
            self.invalid = true;
            self.entry.clear();
            false
        }
    }
}

impl From<PairingRequest> for Prompt {
    fn from(request: PairingRequest) -> Self {
        Self {
            question: request.question,
            reply: request.reply,
            entry: String::new(),
            invalid: false,
        }
    }
}

struct Pairing {
    attempt: Attempt,
    label: String,
    task: JoinHandle<Result<(), canopa_services::Error>>,
    stop: oneshot::Sender<()>,
    prompt: Option<Prompt>,
}

impl Pairing {
    fn content(&self) -> FormContent {
        let mut elements = vec![FormElement::Text {
            text: fl!("shell-bluetooth-pair-with", device = self.label.clone()),
        }];
        if let Some(prompt) = &self.prompt {
            elements.push(FormElement::Text {
                text: question_label(&prompt.question),
            });
            if prompt.question.needs_entry() {
                elements.push(FormElement::TextInput {
                    id: "code".into(),
                    label: fl!("shell-bluetooth-pairing-code"),
                    value: String::new(),
                    secret: true,
                    error: prompt.invalid.then(|| fl!("shell-bluetooth-invalid-code")),
                });
            }
        } else {
            elements.push(FormElement::Text {
                text: fl!("shell-bluetooth-waiting"),
            });
        }
        elements.push(FormElement::Button {
            id: "cancel".into(),
            label: fl!("shell-bluetooth-cancel-pairing"),
        });
        if self
            .prompt
            .as_ref()
            .is_some_and(|prompt| prompt.reply.is_some())
        {
            elements.push(FormElement::Button {
                id: "confirm".into(),
                label: fl!("shell-bluetooth-confirm"),
            });
        }
        FormContent { elements }
    }
}

struct Bluetooth {
    snapshot: Snapshot,
    scanning: HashSet<Path>,
    pairing: Option<Pairing>,
    events: mpsc::Sender<AgentEvent>,
    serial: u64,
    error: Option<String>,
    /// The open panel's own connection, from its first action until it
    /// closes: BlueZ ends the searches of a connection that leaves.
    connection: Option<Connection>,
    bus: Option<String>,
}

impl Bluetooth {
    fn publish(&self, host: &mut Host) {
        match &self.pairing {
            Some(pairing) => host.publish(pairing.content()),
            None => host.publish(content(
                &self.snapshot,
                &self.scanning,
                self.error.as_deref(),
            )),
        }
    }

    fn take(&mut self, next: Snapshot) {
        if self.snapshot.owner != next.owner {
            self.scanning.clear();
        } else {
            self.scanning
                .retain(|path| next.adapters.iter().any(|a| a.powered && &a.path == path));
        }
        self.snapshot = next;
    }

    async fn connect(&mut self) -> Result<Connection> {
        if let Some(connection) = &self.connection {
            return Ok(connection.clone());
        }
        let connection = system_bus(self.bus.as_deref()).await?;
        Ok(self.connection.insert(connection).clone())
    }

    /// End what only the open panel needs.
    async fn close(&mut self, host: &mut Host) {
        self.scanning.clear();
        self.error = None;
        self.stop_pair(host).await;
        if let Some(connection) = self.connection.take() {
            let _ = timeout(QUERY_TIMEOUT, connection.close()).await;
        }
    }

    /// End the pairing. Its code leaves the panel at once, not when BlueZ has
    /// answered: the panel may open again before that.
    async fn stop_pair(&mut self, host: &mut Host) {
        if let Some(Pairing {
            stop, prompt, task, ..
        }) = self.pairing.take()
        {
            let _ = stop.send(());
            drop(prompt);
            self.publish(host);
            let _ = timeout(QUERY_TIMEOUT * 2, task).await;
        }
    }

    async fn apply(&mut self, connection: &Connection, id: &str, key: &str) -> Result<()> {
        let snapshot = &self.snapshot;
        let owner = snapshot
            .owner
            .as_ref()
            .context("Bluetooth is unavailable.")?;
        if let Some(adapter) = snapshot.adapters.iter().find(|a| a.path.as_str() == id) {
            match key {
                "on" | "off" => {
                    bluez::set_powered(connection, owner, id, key == "on").await?;
                    if key == "off" {
                        self.scanning.remove(&adapter.path);
                    }
                }
                "scan" if adapter.powered && !self.scanning.contains(&adapter.path) => {
                    bluez::start_discovery(connection, owner, id).await?;
                    self.scanning.insert(adapter.path.clone());
                }
                "stop" if self.scanning.contains(&adapter.path) => {
                    bluez::stop_discovery(connection, owner, id).await?;
                    self.scanning.remove(&adapter.path);
                }
                _ => {}
            }
        } else if let Some(device) = snapshot.devices.iter().find(|d| d.path.as_str() == id) {
            ensure!(
                device.paired || device.connected || self.scanning.contains(&device.adapter),
                "Device is not visible."
            );
            match key {
                "pair" if !device.paired && !device.connected => {
                    self.serial += 1;
                    let attempt = Attempt {
                        serial: self.serial,
                        owner: owner.clone(),
                        device: device.path.clone(),
                    };
                    let (stop, canceled) = oneshot::channel();
                    let task = tokio::spawn(pair(
                        attempt.clone(),
                        self.events.clone(),
                        canceled,
                        self.bus.clone(),
                    ));
                    self.pairing = Some(Pairing {
                        attempt,
                        label: device.label.clone(),
                        task,
                        stop,
                        prompt: None,
                    });
                }
                "connect" if device.paired && !device.connected => {
                    bluez::connect(connection, owner, id).await?
                }
                "disconnect" if device.connected => {
                    bluez::disconnect(connection, owner, id).await?
                }
                "forget" if device.paired => {
                    bluez::remove_device(connection, owner, device.adapter.as_str(), id).await?
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether the panel shows something else afterwards.
    async fn event(&mut self, event: Event, host: &mut Host) -> bool {
        let Some(pairing) = self.pairing.as_mut() else {
            let Some((id, key, None)) = event.item() else {
                return false;
            };
            let result = timeout(Duration::from_secs(8), self.act(id, key)).await;
            self.error =
                (!matches!(result, Ok(Ok(())))).then(|| fl!("shell-bluetooth-change-failed"));
            return true;
        };
        let Event::Form(event) = event else {
            return false;
        };
        match event {
            FormEvent::ButtonActivated { element_id } if element_id == "cancel" => {
                self.error = Some(fl!("shell-bluetooth-pairing-canceled"));
                self.stop_pair(host).await;
            }
            FormEvent::TextInputChanged { element_id, value } if element_id == "code" => {
                if let Some(prompt) = pairing.prompt.as_mut() {
                    prompt.entry = value.chars().take(17).collect();
                }
                return false;
            }
            FormEvent::ButtonActivated { element_id } if element_id == "confirm" => {
                if pairing.prompt.as_mut().is_some_and(Prompt::submit) {
                    pairing.prompt = None;
                }
            }
            FormEvent::TextInputSubmitted { element_id, value } if element_id == "code" => {
                if let Some(prompt) = pairing.prompt.as_mut() {
                    prompt.entry = value;
                    if prompt.submit() {
                        pairing.prompt = None;
                    }
                }
            }
            _ => return false,
        }
        true
    }

    async fn act(&mut self, id: &str, key: &str) -> Result<()> {
        let connection = self.connect().await?;
        // A path from an older daemon or a removed device is never retried.
        let shown = self.snapshot.clone();
        self.take(Snapshot::read(&connection).await);
        let device = shown.devices.iter().find(|d| d.path.as_str() == id);
        let adapter = shown.adapters.iter().find(|a| a.path.as_str() == id);
        if self.snapshot.owner != shown.owner
            || device.is_some_and(|device| !self.snapshot.devices.contains(device))
            || adapter.is_some_and(|adapter| !self.snapshot.adapters.contains(adapter))
        {
            return Ok(());
        }
        let result = self.apply(&connection, id, key).await;
        if self.pairing.is_none() {
            self.take(Snapshot::read(&connection).await);
        }
        result
    }
}

/// Each attempt has a connection of its own, which BlueZ watches.
async fn pair(
    attempt: Attempt,
    events: mpsc::Sender<AgentEvent>,
    stop: oneshot::Receiver<()>,
    bus: Option<String>,
) -> Result<(), canopa_services::Error> {
    bluez::pair_with(attempt, events, stop, || async move {
        system_bus(bus.as_deref()).await
    })
    .await
}

/// `bus` is the address of the system bus, or `None` for the machine's own.
pub(super) async fn run(
    mut host: Host,
    mut snapshots: watch::Receiver<Option<Snapshot>>,
    bus: Option<String>,
) {
    let (events, mut prompts) = mpsc::channel(8);
    first(&mut snapshots).await;
    let mut bluetooth = Bluetooth {
        snapshot: snapshots.borrow_and_update().clone().unwrap_or_default(),
        scanning: HashSet::new(),
        pairing: None,
        events,
        serial: 0,
        error: None,
        connection: None,
        bus,
    };
    bluetooth.publish(&mut host);
    loop {
        let paired = async {
            match bluetooth.pairing.as_mut() {
                Some(pairing) => (&mut pairing.task).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            Ok(()) = snapshots.changed() => {
                let next = snapshots.borrow_and_update().clone().unwrap_or_default();
                bluetooth.take(next);
                // A code being typed stays while the device's state moves on.
                if bluetooth.pairing.is_some() {
                    continue;
                }
            }
            event = host.next() => match event {
                None => return bluetooth.close(&mut host).await,
                Some(Event::Close) => bluetooth.close(&mut host).await,
                Some(event) => {
                    if !bluetooth.event(event, &mut host).await {
                        continue;
                    }
                }
            },
            Some(event) = prompts.recv() => {
                let Some(pairing) = bluetooth.pairing.as_mut() else {
                    continue;
                };
                match event {
                    AgentEvent::Request(serial, request) if serial == pairing.attempt.serial => {
                        pairing.prompt = Some(request.into());
                    }
                    AgentEvent::Dismiss(serial) if serial == pairing.attempt.serial => {
                        pairing.prompt = None;
                    }
                    _ => continue,
                }
            }
            result = paired => {
                bluetooth.pairing = None;
                bluetooth.error = (!matches!(result, Ok(Ok(()))))
                    .then(|| fl!("shell-bluetooth-pairing-failed"));
                // Its code leaves the panel before BlueZ is read again.
                bluetooth.publish(&mut host);
                if let Some(connection) = bluetooth.connection.clone() {
                    bluetooth.take(Snapshot::read(&connection).await);
                }
            }
        }
        bluetooth.publish(&mut host);
    }
}

#[cfg(test)]
mod tests;
