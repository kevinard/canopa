//! Controls for the media selection the bar shows.
use super::{link::Event, *};
use crate::media::{self, Operation, PlayerId, Request, Snapshot};
use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelAction, PanelContent, PanelControl,
    PanelControlOption,
};
use canopa_services::mpris::Position;
use std::{collections::HashMap, time::Duration};

#[derive(Default)]
struct MediaPanel {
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
    fn content(&mut self, snapshot: &Snapshot, error: Option<String>) -> PanelContent {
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
        content
    }

    fn request(&self, event: &Event) -> Option<Request> {
        let Event::Rich {
            event:
                InteractionEvent::Invoke {
                    target,
                    action_key,
                    value,
                },
            ..
        } = event
        else {
            return None;
        };
        let valid_target = if action_key == "player" {
            matches!(target, InteractionTarget::Section { id } if id == "players")
        } else {
            matches!(target, InteractionTarget::Item { id } if id == "track")
        };
        if valid_target && action_key == "seek" {
            // The link already checked the value against the slider.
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

pub(super) async fn run(mut host: Host, mut snapshots: watch::Receiver<Option<Snapshot>>) {
    first(&mut snapshots).await;
    let mut panel = MediaPanel::default();
    let mut error = None;
    loop {
        let snapshot = snapshots.borrow_and_update().clone().unwrap_or_default();
        host.publish(panel.content(&snapshot, error.clone()));
        tokio::select! {
            Ok(()) = snapshots.changed() => error = None,
            event = host.next() => {
                let Some(event) = event else { return };
                if event == Event::Close {
                    error = None;
                } else if let Some(request) = panel.request(&event) {
                    error = apply(request).await.err();
                }
            }
        }
    }
}

/// Ask the shell's media source, as media keys do.
async fn apply(request: Request) -> Result<(), String> {
    let work = async {
        let session = canopa_services::bus::session().await?;
        media::request(&session, &request).await
    };
    match tokio::time::timeout(Duration::from_secs(2), work).await {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(_) => Err(fl!("shell-media-timed-out-retry")),
    }
}

#[cfg(test)]
mod tests;
