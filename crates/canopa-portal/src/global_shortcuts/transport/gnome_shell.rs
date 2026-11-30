//! Serve one shortcut lease from Niri's `org.gnome.Shell` accelerators.
//!
//! The transport speaks the framed lease protocol (`wire`) over a socket; this
//! task is its compositor end. Each `replace` grabs the new or changed
//! triggers before ungrabbing the ones they replace, so a commit never leaves
//! a gap, and a refused trigger rolls the whole mutation back. Niri does not
//! check grabs against its own binds, so refusals are triggers it cannot
//! parse. Closing the lease socket ungrabs everything this lease holds.
use super::wire;
use anyhow::{Context, Result, anyhow, bail, ensure};
use futures_util::StreamExt;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use tokio::{io::AsyncWriteExt, net::UnixStream};
use zbus::{Connection, names::OwnedUniqueName, zvariant::OwnedValue};

pub const SERVICE: &str = "org.gnome.Shell";
const PATH: &str = "/org/gnome/Shell";
/// Niri answers a grab it refuses with this action id, like GNOME Shell.
const INVALID_ACTION: u32 = 0;

/// The lease protocol command the transport sends.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    sequence: u64,
    command: Command,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    List,
    Replace {
        generation: u64,
        bindings: Vec<(u32, String)>,
    },
}

/// A binding's trigger and the accelerator action Niri gave it.
struct Grab {
    trigger: String,
    action: u32,
}

/// Serve `socket` until it closes, the pinned owner leaves, or a call fails.
pub async fn serve(socket: UnixStream, connection: Connection, owner: OwnedUniqueName) {
    // A failure closes the socket, which the transport reports as the lease ending.
    let Ok(shell) = proxy(&connection, owner).await else {
        return;
    };
    let mut lease = Lease {
        shell,
        generation: 0,
        grabs: BTreeMap::new(),
        active: BTreeSet::new(),
    };
    let _ = lease.run(socket).await;
    // Authority ends with the lease, whatever ended it.
    let actions: Vec<u32> = lease.grabs.values().map(|grab| grab.action).collect();
    let _ = tokio::time::timeout(super::CALL_TIME, lease.ungrab(&actions)).await;
}

async fn proxy(connection: &Connection, owner: OwnedUniqueName) -> zbus::Result<zbus::Proxy<'_>> {
    zbus::proxy::Builder::<zbus::Proxy<'_>>::new(connection)
        .destination(owner)?
        .path(PATH)?
        .interface(SERVICE)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
}

struct Lease<'a> {
    shell: zbus::Proxy<'a>,
    generation: u64,
    /// Committed bindings by id.
    grabs: BTreeMap<u32, Grab>,
    /// Bindings activated and not yet deactivated.
    active: BTreeSet<u32>,
}

impl Lease<'_> {
    async fn run(&mut self, socket: UnixStream) -> Result<()> {
        // One stream keeps each press ahead of its release.
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(self.shell.destination().to_owned())?
            .path(PATH)?
            .interface(SERVICE)?
            .build();
        let mut signals =
            zbus::MessageStream::for_match_rule(rule, self.shell.connection(), Some(64)).await?;
        let (read, mut write) = socket.into_split();
        let mut commands = Commands::default();
        loop {
            tokio::select! {
                ready = read.readable() => {
                    ready?;
                    while let Some(request) = commands.next(read.as_ref())? {
                        let event = self.answer(request).await?;
                        write.write_all(&event).await?;
                    }
                }
                signal = signals.next() => {
                    let signal = signal.ok_or_else(|| anyhow!("Accelerator owner left"))??;
                    let pressed = match signal.header().member().map(|member| member.as_str()) {
                        Some("AcceleratorActivated") => true,
                        Some("AcceleratorDeactivated") => false,
                        _ => continue,
                    };
                    if let Some(event) = self.activation(&signal, pressed)? {
                        write.write_all(&event).await?;
                    }
                }
            }
        }
    }

    async fn answer(&mut self, request: Request) -> Result<Vec<u8>> {
        let sequence = request.sequence;
        match request.command {
            Command::List => self.reply(sequence, None, Vec::new()),
            Command::Replace {
                generation,
                bindings,
            } => {
                let proposed = wire::bindings(bindings)?;
                if generation != self.generation {
                    return self.reply(sequence, Some("Shortcuts changed meanwhile"), Vec::new());
                }
                if !self.active.is_empty() {
                    return self.reply(sequence, Some("A shortcut is held"), Vec::new());
                }
                self.replace(sequence, proposed).await
            }
        }
    }

    /// Grab what changed, then retire what it replaces; any refusal undoes the grabs.
    async fn replace(&mut self, sequence: u64, proposed: BTreeMap<u32, String>) -> Result<Vec<u8>> {
        let changed: Vec<(u32, &String)> = proposed
            .iter()
            .filter(|(id, trigger)| {
                self.grabs
                    .get(id)
                    .is_none_or(|grab| &grab.trigger != *trigger)
            })
            .map(|(id, trigger)| (*id, trigger))
            .collect();
        let mut refused: Vec<u32> = Vec::new();
        let mut requested: Vec<(u32, String)> = Vec::new();
        for (id, trigger) in &changed {
            match accelerator(trigger) {
                Some(accelerator) => requested.push((*id, accelerator)),
                None => refused.push(*id),
            }
        }
        let actions = self.grab(&requested).await?;
        let mut grabbed: Vec<(u32, u32)> = Vec::new();
        for ((id, _), action) in requested.iter().zip(actions) {
            if action == INVALID_ACTION {
                refused.push(*id);
            } else {
                grabbed.push((*id, action));
            }
        }
        if !refused.is_empty() {
            let undo: Vec<u32> = grabbed.iter().map(|(_, action)| *action).collect();
            self.ungrab(&undo).await?;
            refused.sort_unstable();
            return self.reply(sequence, Some("Shortcut unavailable"), refused);
        }

        let retired: Vec<u32> = self
            .grabs
            .iter()
            .filter(|(id, grab)| proposed.get(id) != Some(&grab.trigger))
            .map(|(_, grab)| grab.action)
            .collect();
        self.ungrab(&retired).await?;
        self.grabs
            .retain(|id, grab| proposed.get(id) == Some(&grab.trigger));
        for (id, action) in grabbed {
            let trigger = proposed[&id].clone();
            self.grabs.insert(id, Grab { trigger, action });
        }
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or_else(|| anyhow!("Shortcut generation exhausted"))?;
        self.reply(sequence, None, Vec::new())
    }

    async fn grab(&self, accelerators: &[(u32, String)]) -> Result<Vec<u32>> {
        if accelerators.is_empty() {
            return Ok(Vec::new());
        }
        // Mode and grab flags are GNOME Shell's; Niri ignores them.
        let grabs: Vec<(&str, u32, u32)> = accelerators
            .iter()
            .map(|(_, accelerator)| (accelerator.as_str(), 0, 0))
            .collect();
        let actions: Vec<u32> = tokio::time::timeout(
            super::CALL_TIME,
            self.shell.call("GrabAccelerators", &(grabs,)),
        )
        .await
        .context("Shortcut grab timed out")??;
        ensure!(
            actions.len() == accelerators.len(),
            "Invalid accelerator grab reply"
        );
        Ok(actions)
    }

    async fn ungrab(&self, actions: &[u32]) -> Result<()> {
        if !actions.is_empty() {
            let _: bool = self.shell.call("UngrabAccelerators", &(actions,)).await?;
        }
        Ok(())
    }

    fn reply(&self, sequence: u64, error: Option<&str>, failed: Vec<u32>) -> Result<Vec<u8>> {
        let bindings: Vec<(u32, &String)> = self
            .grabs
            .iter()
            .map(|(id, grab)| (*id, &grab.trigger))
            .collect();
        event(serde_json::json!({
            "event": "reply",
            "sequence": sequence,
            "generation": self.generation,
            "error": error,
            "bindings": bindings,
            "failed": failed,
        }))
    }

    /// The lease event for an accelerator signal, if it is one of this lease's bindings.
    fn activation(&mut self, signal: &zbus::Message, pressed: bool) -> Result<Option<Vec<u8>>> {
        let (action, parameters): (u32, HashMap<String, OwnedValue>) =
            signal.body().deserialize()?;
        let Some(binding) = self
            .grabs
            .iter()
            .find_map(|(id, grab)| (grab.action == action).then_some(*id))
        else {
            // Another lease on this connection owns it.
            return Ok(None);
        };
        // Presses and releases pair up; a stray one is not forwarded.
        let paired = if pressed {
            self.active.insert(binding)
        } else {
            self.active.remove(&binding)
        };
        if !paired {
            return Ok(None);
        }
        let timestamp_ms = parameters
            .get("timestamp")
            .and_then(|value| u32::try_from(value).ok())
            .map_or(0, u64::from);
        let name = if pressed { "activated" } else { "deactivated" };
        event(serde_json::json!({
            "event": name,
            "generation": self.generation,
            "binding": binding,
            "timestamp_ms": timestamp_ms,
        }))
        .map(Some)
    }
}

fn event(value: serde_json::Value) -> Result<Vec<u8>> {
    let payload = serde_json::to_vec(&value)?;
    ensure!(
        payload.len() <= wire::MAX_FRAME,
        "Shortcut event exceeds limits"
    );
    let mut bytes = (payload.len() as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

/// Reads the transport's length-prefixed commands without blocking.
#[derive(Default)]
struct Commands {
    header: [u8; 4],
    header_bytes: usize,
    payload: Vec<u8>,
    payload_bytes: usize,
}
impl Commands {
    fn next(&mut self, stream: &UnixStream) -> Result<Option<Request>> {
        loop {
            let target = if self.header_bytes < 4 {
                &mut self.header[self.header_bytes..]
            } else {
                &mut self.payload[self.payload_bytes..]
            };
            match stream.try_read(target) {
                Ok(0) => bail!("Shortcut lease closed"),
                Ok(n) if self.header_bytes < 4 => {
                    self.header_bytes += n;
                    if self.header_bytes == 4 {
                        let length = u32::from_le_bytes(self.header) as usize;
                        ensure!(
                            length > 0 && length <= wire::MAX_FRAME,
                            "Invalid shortcut command length"
                        );
                        self.payload.resize(length, 0);
                    }
                }
                Ok(n) => {
                    self.payload_bytes += n;
                    if self.payload_bytes == self.payload.len() {
                        let request = serde_json::from_slice(&self.payload)?;
                        self.header_bytes = 0;
                        self.payload_bytes = 0;
                        self.payload.clear();
                        return Ok(Some(request));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// The GTK accelerator for a portal trigger (`CTRL+ALT+a`, `LOGO+F9`), as
/// GNOME Shell takes it (`<Control><Alt>a`). Niri matches binds whatever the
/// Num Lock state, so `NUM` (recorded with Num Lock on) adds nothing. `None`
/// for a trigger with no key or more than one.
pub fn accelerator(trigger: &str) -> Option<String> {
    let mut accelerator = String::new();
    let mut key = None;
    for token in trigger.split('+') {
        let modifier = match token.to_ascii_uppercase().as_str() {
            "CTRL" => "<Control>",
            "ALT" => "<Alt>",
            "SHIFT" => "<Shift>",
            "LOGO" => "<Super>",
            "NUM" => "",
            _ => {
                if token.is_empty() || key.replace(token).is_some() {
                    return None;
                }
                continue;
            }
        };
        accelerator.push_str(modifier);
    }
    accelerator.push_str(key?);
    Some(accelerator)
}

#[cfg(test)]
mod tests {
    use super::super::{Notice, initialize};
    use super::{PATH, SERVICE, accelerator, serve};
    use futures_util::StreamExt;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::net::UnixStream;
    use zbus::{Connection, object_server::SignalEmitter, zvariant::Value};

    struct Bus(Child);
    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Niri's accelerator service as far as the portal sees it: numbered
    /// grabs, with `<Super>` standing for a trigger Niri cannot parse.
    #[derive(Clone, Default)]
    struct Shell {
        grabbed: Arc<Mutex<HashMap<u32, String>>>,
        next: Arc<Mutex<u32>>,
    }
    #[zbus::interface(name = "org.gnome.Shell")]
    impl Shell {
        fn grab_accelerators(&self, accelerators: Vec<(String, u32, u32)>) -> Vec<u32> {
            let mut next = self.next.lock().unwrap();
            let mut grabbed = self.grabbed.lock().unwrap();
            accelerators
                .into_iter()
                .map(|(accelerator, _, _)| {
                    if accelerator.contains("<Super>") {
                        return 0;
                    }
                    *next += 1;
                    grabbed.insert(*next, accelerator);
                    *next
                })
                .collect()
        }
        fn ungrab_accelerators(&self, actions: Vec<u32>) -> bool {
            let mut grabbed = self.grabbed.lock().unwrap();
            let before = grabbed.len();
            grabbed.retain(|action, _| !actions.contains(action));
            grabbed.len() != before
        }
        #[zbus(signal)]
        async fn accelerator_activated(
            emitter: &SignalEmitter<'_>,
            action: u32,
            parameters: HashMap<&str, Value<'_>>,
        ) -> zbus::Result<()>;
        #[zbus(signal)]
        async fn accelerator_deactivated(
            emitter: &SignalEmitter<'_>,
            action: u32,
            parameters: HashMap<&str, Value<'_>>,
        ) -> zbus::Result<()>;
    }
    impl Shell {
        fn grabbed(&self) -> Vec<String> {
            let mut grabbed: Vec<_> = self.grabbed.lock().unwrap().values().cloned().collect();
            grabbed.sort();
            grabbed
        }
        fn action(&self, accelerator: &str) -> u32 {
            let grabbed = self.grabbed.lock().unwrap();
            *grabbed
                .iter()
                .find(|(_, value)| *value == accelerator)
                .unwrap()
                .0
        }
    }

    async fn bus() -> (Bus, Connection, Connection, Shell) {
        let mut bus = Bus(Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap());
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim();
        let shell = Shell::default();
        let niri = zbus::connection::Builder::address(address)
            .unwrap()
            .serve_at(PATH, shell.clone())
            .unwrap()
            .name(SERVICE)
            .unwrap()
            .build()
            .await
            .unwrap();
        let portal = zbus::connection::Builder::address(address)
            .unwrap()
            .build()
            .await
            .unwrap();
        (bus, niri, portal, shell)
    }

    async fn notice(events: &mut tokio::sync::mpsc::Receiver<Notice>) -> Notice {
        tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn a_lease_holds_its_accelerators_in_niri_until_it_closes() {
        let (_bus, niri, portal, shell) = bus().await;
        let owner = niri.unique_name().unwrap().to_owned();
        let (client, server) = UnixStream::pair().unwrap();
        tokio::spawn(serve(server, portal.clone(), owner.clone()));
        let mut lease = initialize(
            client,
            futures_util::stream::pending().boxed(),
            owner.to_string(),
        )
        .await
        .unwrap();
        let mut events = lease.events().unwrap();
        let control = lease.control();

        let commit = control
            .replace(0, vec![(1, "CTRL+a".into()), (2, "F9".into())])
            .await
            .unwrap();
        assert_eq!(commit.error, None);
        assert_eq!(shell.grabbed(), ["<Control>a", "F9"]);
        assert!(matches!(notice(&mut events).await, Notice::Changed(_)));

        // Niri's accelerator signals become the lease's activations.
        let emitter = SignalEmitter::new(&niri, PATH).unwrap();
        let parameters = HashMap::from([("timestamp", Value::from(1234u32))]);
        let action = shell.action("F9");
        Shell::accelerator_activated(&emitter, action, parameters.clone())
            .await
            .unwrap();
        Shell::accelerator_deactivated(&emitter, action, parameters)
            .await
            .unwrap();
        let generation = commit.snapshot.generation;
        assert_eq!(
            notice(&mut events).await,
            Notice::Activated {
                generation,
                binding: 2,
                timestamp_ms: 1234
            }
        );
        assert!(matches!(
            notice(&mut events).await,
            Notice::Deactivated { binding: 2, .. }
        ));

        // A refused trigger leaves the committed bindings as they were.
        let refused = control
            .replace(generation, vec![(1, "CTRL+b".into()), (3, "LOGO+x".into())])
            .await
            .unwrap();
        assert!(refused.error.is_some());
        assert_eq!(refused.failed, [3]);
        assert_eq!(shell.grabbed(), ["<Control>a", "F9"]);

        // A change grabs the new trigger and retires the old ones.
        let commit = control
            .replace(generation, vec![(1, "CTRL+b".into())])
            .await
            .unwrap();
        assert_eq!(commit.error, None);
        assert_eq!(shell.grabbed(), ["<Control>b"]);

        lease.stop().await;
        tokio::time::timeout(Duration::from_secs(2), async {
            while !shell.grabbed().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[test]
    fn portal_triggers_become_gtk_accelerators() {
        assert_eq!(accelerator("F9").as_deref(), Some("F9"));
        assert_eq!(
            accelerator("CTRL+ALT+a").as_deref(),
            Some("<Control><Alt>a")
        );
        assert_eq!(
            accelerator("logo+shift+Return").as_deref(),
            Some("<Super><Shift>Return")
        );
        assert_eq!(accelerator("CTRL+NUM+a").as_deref(), Some("<Control>a"));
        assert_eq!(accelerator("CTRL"), None);
        assert_eq!(accelerator("a+b"), None);
        assert_eq!(accelerator("CTRL++a"), None);
    }
}
