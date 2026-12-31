//! Sound devices: volume, mute and the default output and input.
use super::{link::Event, *};
use canopa_panel_protocol::{PanelAction, PanelContent};
use canopa_services::audio::{self, AudioDeviceId, AudioSnapshot, DeviceKind, DeviceOperation};
use std::collections::{HashMap, VecDeque};

type ActionMap = HashMap<(String, String), (AudioDeviceId, DeviceOperation)>;
type PendingOperation = BoxFuture<'static, Result<(), audio::AudioError>>;

#[derive(Default)]
struct AudioPanel {
    actions: ActionMap,
    volumes: HashMap<String, AudioDeviceId>,
}

impl AudioPanel {
    fn content(
        &mut self,
        snapshot: Option<&AudioSnapshot>,
        busy: bool,
        error: Option<&str>,
    ) -> PanelContent {
        self.actions.clear();
        self.volumes.clear();
        let mut content = PanelContent::new(fl!("shell-audio-title"));
        content.error = error.map(str::to_owned);
        let Some(snapshot) = snapshot else {
            content.error = Some(fl!("shell-audio-unavailable"));
            return content;
        };
        for (kind, title, empty) in [
            (
                DeviceKind::Output,
                fl!("shell-audio-outputs"),
                fl!("shell-audio-no-outputs"),
            ),
            (
                DeviceKind::Input,
                fl!("shell-audio-inputs"),
                fl!("shell-audio-no-inputs"),
            ),
        ] {
            let (volume_label, select_label, default_label) = match kind {
                DeviceKind::Output => (
                    fl!("shell-audio-output-volume"),
                    fl!("shell-audio-set-output"),
                    fl!("shell-audio-default-output"),
                ),
                DeviceKind::Input => (
                    fl!("shell-audio-input-level"),
                    fl!("shell-audio-set-input"),
                    fl!("shell-audio-default-input"),
                ),
            };
            let mut items = Vec::new();
            let devices = snapshot
                .devices
                .iter()
                .filter(|device| device.id.kind == kind);
            for device in devices
                .clone()
                .filter(|device| device.is_default)
                .chain(devices.filter(|device| !device.is_default))
            {
                let id = format!("{kind:?}-{}-{}", device.id.session, device.id.index);
                let mut actions = Vec::new();
                for (key, label, operation) in [
                    (
                        "mute",
                        if device.muted {
                            fl!("shell-audio-unmute")
                        } else {
                            fl!("shell-audio-mute")
                        },
                        DeviceOperation::SetMuted(!device.muted),
                    ),
                    ("default", select_label.clone(), DeviceOperation::SetDefault),
                ] {
                    if key == "default" && device.is_default {
                        continue;
                    }
                    self.actions
                        .insert((id.clone(), key.into()), (device.id.clone(), operation));
                    actions.push(PanelAction::new(key, label));
                }
                let status = match (device.muted, busy) {
                    (true, true) => Some(fl!("shell-audio-muted-applying")),
                    (true, false) => Some(fl!("shell-audio-muted")),
                    (false, true) => Some(fl!("shell-audio-applying")),
                    (false, false) => None,
                };
                self.volumes.insert(id.clone(), device.id.clone());
                items.push(PanelItem {
                    slider: Some(canopa_panel_protocol::PanelSlider {
                        key: "volume".into(),
                        label: volume_label.clone(),
                        min: 0,
                        max: 100,
                        step: 1,
                        value: device.max_volume_percent().round().clamp(0.0, 100.0) as u16,
                        unit: "%".into(),
                    }),
                    id,
                    title: device.description.clone(),
                    body: status,
                    metadata: device
                        .is_default
                        .then(|| canopa_panel_protocol::PanelMetadata {
                            key: "default".into(),
                            label: default_label.clone(),
                            value: String::new(),
                        })
                        .into_iter()
                        .collect(),
                    actions,
                    ..Default::default()
                });
            }
            if items.is_empty() {
                items.push(item(format!("empty-{kind:?}"), empty));
            }
            content
                .sections
                .push(section(&format!("{kind:?}"), &title, items));
        }
        content
    }

    fn action(&self, event: &Event) -> Option<(AudioDeviceId, DeviceOperation)> {
        let (id, key, value) = event.item()?;
        if key == "volume" {
            let percent = value?.parse().ok()?;
            return Some((
                self.volumes.get(id)?.clone(),
                DeviceOperation::SetVolume { percent },
            ));
        }
        self.actions.get(&(id.into(), key.into())).cloned()
    }
}

/// `server` is the Pulse server, or `None` for the session's own.
pub(super) async fn run(mut host: Host, server: Option<String>) {
    let (audio, mut state) = audio::monitor(server);
    first(&mut state).await;
    let mut panel = AudioPanel::default();
    let mut current = state.borrow_and_update().clone();
    let mut pending: Option<PendingOperation> = None;
    let mut pending_volume = false;
    let mut queued: VecDeque<(AudioDeviceId, DeviceOperation)> = VecDeque::new();
    let mut error: Option<String> = None;
    host.publish(panel.content(current.as_ref(), false, None));
    loop {
        if pending.is_none()
            && let Some((id, operation)) = queued.pop_front()
        {
            let had_error = error.take().is_some();
            pending_volume = matches!(operation, DeviceOperation::SetVolume { .. });
            // Keep the committed preview until the observer publishes the
            // actual volume; a progress echo would restore the old level.
            if !pending_volume || had_error {
                host.publish(panel.content(current.as_ref(), true, None));
            }
            let audio = audio.clone();
            pending = Some(async move { audio.apply(id, operation).await }.boxed());
        }
        let done = async {
            match pending.as_mut() {
                Some(operation) => operation.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            event = host.next() => {
                let Some(event) = event else { return };
                if event == Event::Close && error.take().is_some() {
                    host.publish(panel.content(current.as_ref(), pending.is_some(), None));
                }
                // The link checked the event on receipt. Accepted commands keep
                // their exact device identity, which the audio worker revalidates.
                let Some((id, operation)) = panel.action(&event) else {
                    continue;
                };
                // Coalesce only adjacent absolute volume edits: mute/default retain
                // their order relative to volume and to other devices.
                if matches!(operation, DeviceOperation::SetVolume { .. })
                    && let Some((last_id, last_operation)) = queued.back_mut()
                    && *last_id == id
                    && matches!(last_operation, DeviceOperation::SetVolume { .. })
                {
                    *last_operation = operation;
                } else if queued.len() < 8 {
                    queued.push_back((id, operation));
                } else {
                    error = Some(fl!("shell-audio-too-many-changes"));
                    host.publish(panel.content(
                        current.as_ref(),
                        !pending_volume,
                        error.as_deref(),
                    ));
                }
            }
            Ok(()) = state.changed() => {
                current = state.borrow_and_update().clone();
                let busy = pending.is_some() && !pending_volume;
                host.publish(panel.content(current.as_ref(), busy, error.as_deref()));
            }
            result = done => {
                pending = None;
                error = result.err().map(|error| error.to_string());
                // The observer supplies authoritative values; do not invent
                // a successful volume/default state from command completion.
                let latest = state.borrow_and_update().clone();
                let changed = latest != current;
                current = latest;
                if !pending_volume || error.is_some() || changed {
                    host.publish(panel.content(current.as_ref(), false, error.as_deref()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
