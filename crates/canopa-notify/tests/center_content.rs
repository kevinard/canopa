//! What a stored notification looks like in the Center that a client receives.
use crate::support;

use canopa_notify::{Daemon, DaemonOptions};
use canopa_notify_client::CenterSession;
use canopa_panel_protocol::{RichBodyImageSource, RichBodySegment};
use support::notifications::notification_with_body;

#[tokio::test]
async fn the_center_shows_stored_notifications() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");

    let seed = Daemon::open(DaemonOptions::headless(database.clone()))
        .await
        .unwrap();
    let mut message = notification_with_body("Mail", "Inbox", "<b>One</b> unread message");
    message.app_icon = canopa_notify::NotificationVisualReference::icon_name("mail-unread");
    seed.receive_notification(message).await.unwrap();
    drop(seed);

    let mut daemon = support::spawn_canopa_notify([
        "daemon",
        "--headless",
        "--socket",
        support::path_arg(&socket),
        "--database",
        support::path_arg(&database),
    ]);

    support::wait_for_status_with_child(&socket, &mut daemon);

    let (_center, content) = CenterSession::connect(&socket).await.unwrap();

    assert_eq!(content.sections.len(), 1);
    assert_eq!(content.sections[0].id, "notifications");
    assert_eq!(content.sections[0].items[0].title, "Inbox");
    let source = content.sections[0].items[0].attribution.as_ref().unwrap();
    assert_eq!(source.label, "Mail");
    assert!(
        matches!(&source.icon, Some(canopa_panel_protocol::PanelIcon::Theme { names, theme, scale })
        if names == &["mail-unread"] && theme == "hicolor" && *scale == 1)
    );
    let metadata = &content.sections[0].items[0].metadata;
    assert_eq!(metadata.len(), 2);
    assert_eq!(metadata[0].label, "Unread");
    assert!(metadata[0].value.is_empty());
    assert_eq!(metadata[1].label, "Received");
    assert!(!metadata[1].value.is_empty());
    let body = content.sections[0].items[0].rich_body.as_ref().unwrap();
    assert!(
        matches!(&body.segments[0], RichBodySegment::Text { text, style } if text == "One" && style.bold)
    );
    assert_eq!(
        body.segments
            .iter()
            .filter_map(|segment| match segment {
                RichBodySegment::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "One unread message"
    );
    assert!(content.sections[0].controls.is_empty());
    assert!(
        content
            .actions
            .iter()
            .any(|action| action.label == "Settings")
    );

    daemon.kill().ok();
    daemon.wait().ok();
}

#[tokio::test]
async fn the_center_carries_rich_bodies() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let body_image_path = temp.path().join("chart.png");

    let seed = Daemon::open(DaemonOptions::headless(database.clone()))
        .await
        .unwrap();
    seed.receive_notification(notification_with_body(
        "Reports",
        "Daily report",
        format!(
            r#"<b>Open</b> <img src="{}" alt="chart"/> done <a href="https://example.org/private?token=secret">Read online</a>"#,
            support::path_arg(&body_image_path)
        ),
    ))
    .await
    .unwrap();
    drop(seed);

    let mut daemon = support::spawn_canopa_notify([
        "daemon",
        "--headless",
        "--socket",
        support::path_arg(&socket),
        "--database",
        support::path_arg(&database),
    ]);

    support::wait_for_status_with_child(&socket, &mut daemon);

    let (_center, content) = CenterSession::connect(&socket).await.unwrap();

    let item = &content.sections[0].items[0];
    let rich_body = item.rich_body.as_ref().expect("expected rich body");

    assert_eq!(
        rich_body
            .segments
            .iter()
            .filter_map(|segment| match segment {
                RichBodySegment::Text { text, .. } => Some(text.as_str()),
                RichBodySegment::Image { image } => image.alt.as_deref(),
                RichBodySegment::Link { action, .. } => Some(action.label.as_str()),
            })
            .collect::<String>(),
        "Open chart done Read online"
    );
    assert_eq!(rich_body.segments.len(), 5);
    let RichBodySegment::Link { action, uri, .. } = &rich_body.segments[4] else {
        panic!("expected link action")
    };
    assert_eq!(action.label, "Read online");
    assert_eq!(action.key, "canopa-notify:open-link");
    assert!(matches!(
        serde_json::from_str::<canopa_notify::ControlCommand>(action.value.as_deref().unwrap())
            .unwrap(),
        canopa_notify::ControlCommand::InteractWithNotificationCenter {
            activation_token: None,
            action: canopa_notify::NotificationCenterAction::OpenLink { segment_index: 4 },
            ..
        }
    ));
    assert_eq!(uri, "https://example.org/private?token=secret");
    assert!(
        !action.value.as_deref().unwrap().contains("https://"),
        "activation remains revision-scoped and opaque"
    );
    assert!(matches!(
        &rich_body.segments[0],
        RichBodySegment::Text { text, style } if text == "Open" && style.bold
    ));
    assert!(matches!(
        &rich_body.segments[2],
        RichBodySegment::Image { image }
            if image.alt.as_deref() == Some("chart")
                && matches!(
                    &image.source,
                    RichBodyImageSource::LocalPath { path } if path == support::path_arg(&body_image_path)
                )
    ));
    assert!(!serde_json::to_string(&content).unwrap().contains("<img"));

    daemon.kill().ok();
    daemon.wait().ok();
}
