//! What records right now, from the source of the bar's indicators.
use super::{link::Event, *};
use crate::privacy::{self, Kind, Target, Use};
use canopa_panel_protocol::{PanelAction, PanelAttribution, PanelContent, PanelIcon};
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

pub(super) async fn run(mut host: Host, mut uses: watch::Receiver<Option<Vec<Use>>>) {
    first(&mut uses).await;
    let mut current = uses.borrow_and_update().clone().unwrap_or_default();
    let mut error = None;
    let mut open = false;
    loop {
        host.publish(content(&current, now(), error.as_deref()));
        tokio::select! {
            // How long each recording has lasted moves on while it is read.
            () = tokio::time::sleep(Duration::from_secs(60)), if open => {}
            Ok(()) = uses.changed() => {
                current = uses.borrow_and_update().clone().unwrap_or_default();
                error = None;
            }
            event = host.next() => {
                let Some(event) = event else { return };
                match event {
                    Event::Open => open = true,
                    Event::Close => {
                        open = false;
                        error = None;
                    }
                    _ => {
                        if let Some(result) = apply(event.item()).await {
                            error = result.err().map(|_| fl!("shell-privacy-action-failed"));
                        }
                    }
                }
            }
        }
    }
}

async fn apply(action: Option<(&str, &str, Option<&str>)>) -> Option<std::io::Result<()>> {
    match action? {
        (_, "sound", None) => {
            let settings = ["canopa-settings", "--page", "sound"].map(String::from);
            Some(crate::app_launch::launch(&settings).await)
        }
        (_, "stop", Some(session)) => {
            let session_id = session.parse().ok()?;
            let stop = niri_ipc::Action::StopCast { session_id };
            Some(crate::app_launch::run_niri_action(stop).await)
        }
        _ => None,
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
