//! What records right now, from the Shell that shows the indicators.
use super::*;
use crate::{
    privacy::{self, Kind, Target, Use},
    provider_io::Input,
};
use canopa_panel_protocol::{PanelAction, PanelAttribution, PanelIcon};
use futures_util::StreamExt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn content(uses: &[Use], now: u64, error: Option<&str>) -> PanelContent {
    let mut content = PanelContent::new(fl!("shell-privacy-title"));
    content.error = error.map(str::to_owned);
    let mut rows: Vec<_> = uses
        .iter()
        .enumerate()
        .map(|(index, usage)| {
            let mut row = item(index.to_string(), privacy::kind_name(usage.kind));
            row.attribution = Some(PanelAttribution {
                label: usage.application_name(),
                icon: usage
                    .icon
                    .as_deref()
                    .map(icon)
                    .filter(|icon| icon.validate().is_ok()),
            });
            let target = usage.target.as_ref().map(|target| match target {
                Target::Window => fl!("shell-privacy-window"),
                Target::Output(name) if is_built_in(name) => fl!("shell-power-built-in-display"),
                Target::Output(name) => name.clone(),
            });
            let elapsed = now.saturating_sub(usage.since);
            let started = if elapsed < 60 {
                fl!("shell-privacy-just-started")
            } else {
                canopa_i18n::format::duration(elapsed)
            };
            row.body = Some(
                target
                    .into_iter()
                    .chain([started])
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
            match usage {
                Use {
                    kind: Kind::Microphone,
                    ..
                } => row
                    .actions
                    .push(PanelAction::new("sound", fl!("shell-privacy-sound"))),
                Use {
                    cast: Some(session),
                    ..
                } => row.actions.push(PanelAction {
                    value: Some(session.to_string()),
                    ..PanelAction::new("stop", fl!("shell-privacy-stop")).destructive()
                }),
                _ => {}
            }
            row
        })
        .collect();
    if rows.is_empty() {
        rows.push(item("nothing", fl!("shell-privacy-nothing")));
    }
    content.sections.push(section("uses", "", rows));
    content
}

fn icon(icon: &str) -> PanelIcon {
    if icon.starts_with('/') {
        PanelIcon::LocalPath { path: icon.into() }
    } else {
        // The host falls back to the desktop's own icon theme.
        PanelIcon::Theme {
            names: vec![icon.into()],
            theme: "hicolor".into(),
            scale: 2,
        }
    }
}

/// Connectors of laptop panels.
fn is_built_in(output: &str) -> bool {
    ["eDP", "LVDS", "DSI"]
        .iter()
        .any(|prefix| output.starts_with(prefix))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) async fn run(
    mut input: Input<HostMessage>,
    output: &mut (impl AsyncWrite + Unpin),
) -> anyhow::Result<()> {
    let mut panel = Session::default();
    let connection = zbus::Connection::session().await?;
    let shell = zbus::Proxy::new(
        &connection,
        privacy::SERVICE,
        privacy::PATH,
        privacy::INTERFACE,
    )
    .await?;
    // The stream starts with the current value and follows a restarted Shell.
    let mut changes = shell.receive_property_changed::<String>("Uses").await;
    let mut uses: Vec<Use> = Vec::new();
    if let Ok(Ok(current)) =
        tokio::time::timeout(FIRST_READ, shell.get_property::<String>("Uses")).await
    {
        uses = serde_json::from_str(&current)?;
    }
    let mut error = None;
    let mut shown = content(&uses, now(), None);
    publish(&mut panel, output, shown.clone()).await?;
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            Some(change) = changes.next() => {
                if let Ok(value) = change.get().await {
                    uses = serde_json::from_str(&value)?;
                    error = None;
                }
            }
            message = input.next() => {
                let Some(message) = message? else { return Ok(()) };
                if matches!(message, HostMessage::Close { .. }) {
                    return Ok(());
                }
                let result = match action(&panel, &message) {
                    Some((_, "sound", None)) => {
                        let settings = ["canopa-settings", "--page", "sound"].map(String::from);
                        crate::app_launch::launch(&settings).await
                    }
                    Some((_, "stop", Some(session))) if let Ok(session_id) = session.parse() => {
                        crate::app_launch::run_niri_action(niri_ipc::Action::StopCast { session_id })
                            .await
                    }
                    _ => continue,
                };
                error = result.err().map(|_| fl!("shell-privacy-action-failed"));
            }
        }
        let next = content(&uses, now(), error.as_deref());
        if next != shown {
            shown = next;
            publish(&mut panel, output, shown.clone()).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_use_names_its_application_and_only_niris_recordings_can_be_stopped() {
        let screen = Use {
            kind: Kind::Screen,
            application: "OBS Studio".into(),
            icon: Some("com.obsproject.Studio".into()),
            target: Some(Target::Output("eDP-1".into())),
            since: 100,
            cast: Some(7),
        };
        let camera = Use {
            kind: Kind::Camera,
            application: String::new(),
            icon: None,
            target: None,
            since: 800,
            cast: None,
        };
        let shown = content(&[screen, camera], 820, None);
        shown.validate().unwrap();
        let [screen, camera] = shown.sections[0].items.as_slice() else {
            panic!("one row for each use");
        };
        assert_eq!(screen.title, "Screen");
        assert_eq!(screen.attribution.as_ref().unwrap().label, "OBS Studio");
        assert_eq!(screen.body.as_deref(), Some("Built-in display · 12 min"));
        assert_eq!(screen.actions[0].value.as_deref(), Some("7"));
        assert_eq!(
            camera.attribution.as_ref().unwrap().label,
            "Unknown application"
        );
        assert_eq!(camera.body.as_deref(), Some("Just started"));
        assert!(camera.actions.is_empty());
    }
}
