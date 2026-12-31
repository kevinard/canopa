use super::{link::testing::Shell, *};
use canopa_services::testing::audio::AudioServer;
use std::time::Duration;

#[tokio::test]
async fn an_unreachable_server_is_said() {
    // The title is English while other tests select other languages.
    let _english = crate::i18n_testing::english();
    let (link, host) = link();
    let mut shell = Shell::new(link);
    let server = "unix:/nonexistent-canopa-audio-test";
    let panel = tokio::spawn(run(host, Some(server.into())));
    let (_, content) = shell.rich(|_| true).await;
    assert_eq!(content.title, "Sound");
    assert!(content.error.as_deref().unwrap().contains("unavailable"));
    drop(shell);
    panel.await.unwrap();
}

/// The panel over a private PipeWire Pulse server with synthetic sinks.
#[tokio::test]
async fn devices_are_controlled_and_old_revisions_ignored() {
    let _english = crate::i18n_testing::english();
    let server = AudioServer::new().await;
    server
        .pactl(&["load-module", "module-null-sink", "sink_name=speakers"])
        .await;
    server
        .pactl(&["set-sink-volume", "speakers", "100%", "50%"])
        .await;
    let (link, host) = link();
    let mut shell = Shell::new(link);
    let panel = tokio::spawn(run(host, Some(server.server.clone())));
    let shows = |muted: bool, volume: Option<u16>| {
        let toggle = if muted { "Unmute" } else { "Mute" };
        move |content: &PanelContent| {
            let mut items = content.sections.iter().flat_map(|section| &section.items);
            items.any(|item| {
                let level = item.slider.as_ref().map(|slider| slider.value);
                (volume.is_none() || level == volume)
                    && item
                        .actions
                        .iter()
                        .any(|action| action.key == "mute" && action.label == toggle)
                    && !item
                        .body
                        .as_deref()
                        .unwrap_or_default()
                        .contains("Applying")
            })
        }
    };
    let (initial, content) = shell.rich(shows(false, None)).await;
    let item = &content.sections[0].items[0];
    assert!(
        !item.actions.iter().any(|action| action.key == "louder"),
        "a capped channel must hide volume increase even when the average is lower"
    );
    assert_eq!(
        item.slider.as_ref().unwrap().value,
        100,
        "slider shows the loudest channel, not its average"
    );
    shell.item(initial, &item.id, "mute", None);
    let (updated, _) = shell.rich(shows(true, None)).await;
    assert!(updated > initial);
    assert!(
        server
            .pactl(&["get-sink-mute", "speakers"])
            .await
            .contains("yes")
    );
    // Return the hardware to unmuted externally, then submit an old "mute"
    // frame. Accepting it would wrongly mute the device again.
    server.pactl(&["set-sink-mute", "speakers", "0"]).await;
    let (current, _) = shell.rich(shows(false, None)).await;
    shell.item(initial, &item.id, "mute", None);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        server
            .pactl(&["get-sink-mute", "speakers"])
            .await
            .contains("no")
    );
    shell.item(current, &item.id, "volume", Some("64"));
    let (current, _) = shell.rich(shows(false, Some(64))).await;
    let channels = server.pactl(&["get-sink-volume", "speakers"]).await;
    assert!(
        channels.contains("64%") && channels.contains("32%"),
        "{channels}"
    );
    // Stall only this private Pulse server so multiple valid releases arrive
    // while the first command is still pending. Accepted edits must survive the
    // intermediate observer publication, and the following mute must also run.
    let pulse_pid = server.pulse_pid().to_string();
    server.run("kill", &["-STOP", &pulse_pid]).await;
    for (action_key, value) in [
        ("volume", Some("42")),
        ("volume", Some("57")),
        ("volume", Some("64")),
        ("mute", None),
    ] {
        shell.item(current, &item.id, action_key, value);
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    server.run("kill", &["-CONT", &pulse_pid]).await;
    shell.rich(shows(true, Some(64))).await;
    let channels = server.pactl(&["get-sink-volume", "speakers"]).await;
    assert!(
        channels.contains("64%") && channels.contains("32%"),
        "{channels}"
    );
    assert!(
        server
            .pactl(&["get-sink-mute", "speakers"])
            .await
            .contains("yes")
    );
    drop(shell);
    panel.await.unwrap();
}
