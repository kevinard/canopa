//! Declarative controls for the shell-owned media selection.
use crate::media::{self, Operation, PlayerId, Request, Snapshot};
use crate::provider_io::write_v5 as write;
use canopa_panel_protocol::v5::{self, Content, HostMessage, Interaction, Session, Update};
use canopa_panel_protocol::{
    InteractionTarget, PanelAction, PanelContent, PanelControl, PanelControlOption, PanelItem,
    PanelSection,
};
use canopa_services::mpris::Position;
use futures_util::StreamExt;
use std::{collections::HashMap, time::Duration};
use tokio::io::{AsyncBufRead, AsyncWrite};

#[derive(Default)]
struct MediaPanel {
    session: Session,
    requests: HashMap<(String, Option<String>), Request>,
    /// The player and track the slider moves.
    seek: Option<(PlayerId, String)>,
}

/// An MPRIS playback status as people read it.
fn status(status: &str) -> String {
    match status {
        "Playing" => fl!("shell-media-playing"),
        "Paused" => fl!("shell-media-paused"),
        "Stopped" => fl!("shell-media-stopped"),
        other => other.to_owned(),
    }
}

impl MediaPanel {
    fn publish(
        &mut self,
        snapshot: &Snapshot,
        error: Option<String>,
    ) -> anyhow::Result<v5::Response> {
        self.requests.clear();
        let mut content = PanelContent::new(fl!("shell-media-title"));
        content.error = error;
        let mut section = PanelSection {
            id: "media".into(),
            title: String::new(),
            icon: None,
            items: vec![],
            controls: vec![],
        };
        let mut picker = None;
        // One player leaves nothing to choose.
        if snapshot.players.len() > 1 || snapshot.pinned {
            self.requests.insert(
                ("player".into(), Some("auto".into())),
                Request::Select(None),
            );
            let mut options = vec![PanelControlOption {
                value: "auto".into(),
                label: fl!("shell-media-automatic"),
            }];
            let mut selected = "auto".to_string();
            for (index, player) in snapshot.players.iter().enumerate() {
                let value = index.to_string();
                self.requests.insert(
                    ("player".into(), Some(value.clone())),
                    Request::Select(Some(player.id.clone())),
                );
                if snapshot.pinned && snapshot.selected.as_ref() == Some(&player.id) {
                    selected = value.clone();
                }
                options.push(PanelControlOption {
                    value,
                    label: fl!(
                        "shell-media-player-option",
                        player = player.name.clone(),
                        status = status(&player.status)
                    ),
                });
            }
            picker = Some(PanelControl {
                symbol: None,
                key: "player".into(),
                label: fl!("shell-media-player"),
                value: selected,
                options,
            });
        }
        let item = if let Some(player) = snapshot.current() {
            let toggle = if player.status == "Playing" {
                (
                    "pause",
                    fl!("shell-media-pause"),
                    "media-playback-pause-symbolic",
                    Operation::Pause,
                )
            } else {
                (
                    "play",
                    fl!("shell-media-play"),
                    "media-playback-start-symbolic",
                    Operation::Play,
                )
            };
            let mut actions = vec![];
            for (key, label, symbol, operation) in [
                (
                    "previous",
                    fl!("shell-media-previous"),
                    "media-skip-backward-symbolic",
                    Operation::Previous,
                ),
                toggle,
                (
                    "next",
                    fl!("shell-media-next"),
                    "media-skip-forward-symbolic",
                    Operation::Next,
                ),
            ] {
                if player.allows(operation) {
                    actions.push(PanelAction {
                        symbol: Some(symbol.into()),
                        primary: matches!(operation, Operation::Play | Operation::Pause),
                        ..PanelAction::new(key, label)
                    });
                    self.requests.insert(
                        (key.into(), None),
                        Request::Control {
                            player: player.id.clone(),
                            track: player.track.clone(),
                            operation,
                        },
                    );
                }
            }
            let position = player.position.unwrap_or(Position {
                ms: 0,
                at_ms: 0,
                rate: 0,
            });
            PanelItem {
                id: "track".into(),
                title: player.heading().to_owned(),
                body: Some(player.byline().to_owned()).filter(|byline| !byline.is_empty()),
                actions,
                slider: media::progress(player),
                playback: Some(canopa_panel_protocol::PanelPlayback {
                    artwork: snapshot.artwork.clone(),
                    position_ms: position.ms,
                    at_ms: position.at_ms,
                    rate: position.rate,
                    length_ms: player.length_ms,
                }),
                ..Default::default()
            }
        } else {
            PanelItem {
                id: "track".into(),
                title: if snapshot.available {
                    fl!("shell-media-no-players")
                } else {
                    fl!("shell-media-unavailable")
                },
                ..Default::default()
            }
        };
        section.items.push(item);
        self.seek = snapshot
            .current()
            .filter(|player| media::progress(player).is_some())
            .map(|player| (player.id.clone(), player.track.clone()));
        content.sections.push(section);
        if let Some(control) = picker {
            content.sections.push(PanelSection {
                id: "players".into(),
                title: String::new(),
                icon: None,
                items: vec![],
                controls: vec![control],
            });
        }
        Ok(self
            .session
            .replace(Content::Rich(content), Update::Replace)?)
    }

    fn request(&self, message: &HostMessage) -> Option<Request> {
        if !self.session.accepts(message) {
            return None;
        }
        let HostMessage::Event {
            interaction:
                Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                    target,
                    action_key,
                    value,
                }),
            ..
        } = message
        else {
            return None;
        };
        let valid_target = if action_key == "player" {
            matches!(target, InteractionTarget::Section { id } if id == "players")
        } else {
            matches!(target, InteractionTarget::Item { id } if id == "track")
        };
        if valid_target && action_key == "seek" {
            // The session already checked the value against the slider.
            let (player, track) = self.seek.clone()?;
            let seconds: u64 = value.as_deref()?.parse().ok()?;
            return Some(Request::Seek {
                player,
                track,
                position_ms: seconds * 1000,
            });
        }
        valid_target
            .then(|| {
                self.requests
                    .get(&(action_key.clone(), value.clone()))
                    .cloned()
            })
            .flatten()
    }
}

struct Client {
    proxy: zbus::Proxy<'static>,
    changes: zbus::proxy::SignalStream<'static>,
    owners: zbus::MessageStream,
    dirty: bool,
}

impl Client {
    async fn connect() -> anyhow::Result<Self> {
        let conn = zbus::Connection::session().await?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(media::SERVICE)?
            .build();
        let owners = zbus::MessageStream::for_match_rule(rule, &conn, Some(8)).await?;
        let owner = zbus::fdo::DBusProxy::new(&conn)
            .await?
            .get_name_owner(media::SERVICE.try_into()?)
            .await?;
        let proxy = zbus::Proxy::new_owned(
            conn,
            owner.to_string(),
            media::PATH.to_string(),
            media::INTERFACE.to_string(),
        )
        .await?;
        let changes = proxy.receive_signal("Changed").await?;
        Ok(Self {
            proxy,
            changes,
            owners,
            dirty: false,
        })
    }
    async fn snapshot(&self) -> anyhow::Result<Snapshot> {
        let json: String =
            tokio::time::timeout(Duration::from_millis(800), self.proxy.call("Snapshot", &()))
                .await??;
        anyhow::ensure!(json.len() <= 1024 * 1024, "Media snapshot too large");
        Ok(serde_json::from_str(&json)?)
    }
    async fn next(&mut self) -> anyhow::Result<Snapshot> {
        if !self.dirty {
            tokio::select! {
                message = self.changes.next() => {
                    message.ok_or_else(|| anyhow::anyhow!("Media disconnected"))?;
                    // Consuming readiness and recording the required refresh
                    // have no cancellation point between them.
                    self.dirty = true;
                },
                _ = self.owners.next() => anyhow::bail!("Media connection changed"),
            }
        }
        // Host input may cancel this RPC after Changed was consumed. Keep the
        // refresh obligation on the client until a replacement is returned.
        let snapshot = self.snapshot().await?;
        self.dirty = false;
        Ok(snapshot)
    }
    async fn apply(&self, request: Request) -> anyhow::Result<()> {
        // The captured owner, so a click never reaches another source.
        self.proxy
            .call::<_, _, ()>("Apply", &(serde_json::to_string(&request)?,))
            .await?;
        Ok(())
    }
}

pub async fn run(
    input: impl AsyncBufRead + Unpin + Send + 'static,
    mut output: impl AsyncWrite + Unpin,
) -> anyhow::Result<()> {
    let mut input = crate::provider_io::Input::v5(input);
    let mut panel = MediaPanel::default();
    let mut snapshot = Snapshot::default();
    let mut client: Option<Client> = None;
    let mut retry = tokio::time::interval(Duration::from_secs(1));
    retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    write(&mut output, panel.publish(&snapshot, None)?).await?;
    loop {
        // Domain updates can race input without owning frame assembly.
        let message = loop {
            tokio::select! {
                message = input.next() => break message?,
                _ = retry.tick(), if client.is_none() => {
                    if let Ok(Ok((connected, state))) = tokio::time::timeout(Duration::from_millis(800), async {
                        let connected = Client::connect().await?;
                        let state = connected.snapshot().await?;
                        Ok::<_, anyhow::Error>((connected, state))
                    }).await {
                        client = Some(connected);
                        snapshot = state;
                        write(&mut output, panel.publish(&snapshot, None)?).await?;
                    }
                },
                update = async { match client.as_mut() { Some(client) => client.next().await, None => std::future::pending().await } } => {
                    match update {
                        Ok(state) => { if state == snapshot { continue; } snapshot = state; },
                        Err(_) => { client = None; snapshot = Snapshot::default(); }
                    }
                    write(&mut output, panel.publish(&snapshot, None)?).await?;
                }
            }
        };
        let Some(message) = message else {
            return Ok(());
        };
        if matches!(message, HostMessage::Close { .. }) {
            return Ok(());
        }
        if let Some(request) = panel.request(&message)
            && let Some(client) = &client
        {
            let error =
                match tokio::time::timeout(Duration::from_secs(2), client.apply(request)).await {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(_) => Some(fl!("shell-media-timed-out-retry")),
                };
            // Retire the interaction revision even if the player emits no update.
            write(&mut output, panel.publish(&snapshot, error)?).await?;
        }
    }
}

#[cfg(test)]
mod tests;
