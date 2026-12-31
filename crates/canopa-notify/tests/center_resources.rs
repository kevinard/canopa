use crate::support;

use canopa_notify::{Daemon, DaemonOptions};
use canopa_notify_client::{CENTER_REQUEST, CenterInteraction, CenterSession, MAX_CENTER_BYTES};
use canopa_panel_protocol::PanelContent;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::Child;
use std::time::Duration;
use support::notifications::notification_with_body;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn start_daemon(socket: &std::path::Path, database: &std::path::Path) -> Process {
    let mut child = Process(support::spawn_canopa_notify([
        "daemon",
        "--headless",
        "--socket",
        support::path_arg(socket),
        "--database",
        support::path_arg(database),
    ]));
    support::wait_for_status_with_child(socket, &mut child.0);
    child
}

fn connect(socket: &std::path::Path, request: &[u8]) -> BufReader<UnixStream> {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request).unwrap();
    BufReader::new(stream)
}

fn frame(reader: &mut impl BufRead) -> String {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.ends_with('\n'), "expected a complete frame");
    line
}

fn center(socket: &std::path::Path) -> BufReader<UnixStream> {
    connect(socket, CENTER_REQUEST.as_bytes())
}

fn content(reader: &mut impl BufRead) -> PanelContent {
    serde_json::from_str(&frame(reader)).unwrap()
}

fn invoke(content: &PanelContent, label: &str) -> CenterInteraction {
    let action = content
        .actions
        .iter()
        .find(|action| action.label == label)
        .unwrap();
    CenterInteraction {
        interaction: canopa_panel_protocol::InteractionEvent::Invoke {
            target: canopa_panel_protocol::InteractionTarget::Content,
            action_key: action.key.clone(),
            value: action.value.clone(),
        },
        activation_token: None,
    }
}

#[test]
fn center_session_limit_reserves_ordinary_control_capacity() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let _daemon = start_daemon(&socket, &temp.path().join("history.db"));
    let mut panels = Vec::new();
    for _ in 0..8 {
        let mut panel = center(&socket);
        assert_eq!(content(&mut panel).error, None);
        panels.push(panel);
    }
    assert_eq!(
        content(&mut center(&socket)).error.as_deref(),
        Some("Too many Notification Center subscriptions; close a panel and retry.")
    );
    assert!(frame(&mut connect(&socket, b"status\n")).contains("available"));
}

#[tokio::test]
async fn a_large_history_is_paged_without_losing_content() {
    fn app(index: usize) -> &'static str {
        if index == 23 || index == 7 {
            ""
        } else if index.is_multiple_of(3) {
            "Chat"
        } else {
            "Mail"
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("history.db");
    let socket = temp.path().join("control.sock");
    let seed = Daemon::open(DaemonOptions::headless(database.clone()))
        .await
        .unwrap();
    // Pages end well between two items: about 17.5 fit in a frame.
    const BODY: usize = 58_000;
    for index in 0..24 {
        let mut input =
            notification_with_body(app(index), format!("Message {index}"), "x".repeat(BODY));
        input.category = Some(
            if index % 2 == 0 {
                "email.arrived"
            } else {
                "email.error"
            }
            .into(),
        );
        input.app_icon =
            canopa_notify::NotificationVisualReference::icon_name(format!("{}-icon", app(index)));
        let receipt = seed.receive_notification(input).await.unwrap();
        if index % 4 == 1 {
            seed.dismiss_notification(receipt.notification_id)
                .await
                .unwrap();
        }
    }
    drop(seed);
    let _daemon = start_daemon(&socket, &database);
    let (mut session, mut content) = CenterSession::connect(&socket).await.unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..24 {
        assert_eq!(content.error, None);
        content.validate().unwrap();
        assert_eq!(content.title, "Notifications");
        assert!(
            content
                .sections
                .iter()
                .all(|section| section.controls.is_empty())
        );
        assert!(
            !content
                .actions
                .iter()
                .any(|action| action.key == "canopa-notify:delete-history")
        );
        session.send(&invoke(&content, "Settings")).await.unwrap();
        let settings = session.next().await.unwrap();
        assert_eq!(settings.title, "Notification settings");
        assert!(
            settings
                .sections
                .iter()
                .all(|section| section.items.is_empty())
        );
        assert!(
            settings
                .actions
                .iter()
                .any(|action| action.key == "canopa-notify:delete-history")
        );
        assert_eq!(
            content.sections.len(),
            1,
            "reading order must not be split by app"
        );
        assert!(
            !settings.sections.iter().any(|section| section.id == "app/"),
            "an absent app identity cannot own a persistent rule"
        );
        let mut categories_by_app =
            std::collections::BTreeMap::<_, std::collections::BTreeSet<_>>::new();
        for item in &content.sections[0].items {
            let index: usize = item
                .title
                .strip_prefix("Message ")
                .unwrap()
                .parse()
                .unwrap();
            if !app(index).is_empty() {
                categories_by_app.entry(app(index)).or_default().insert(
                    if index.is_multiple_of(2) {
                        "email.arrived"
                    } else {
                        "email.error"
                    },
                );
            }
        }
        // Settings starts with the Do Not Disturb header (ADR 0055), then one section per app.
        assert_eq!(settings.sections[0].id, "do-not-disturb");
        assert_eq!(settings.sections.len(), categories_by_app.len() + 1);
        for (app, categories) in categories_by_app {
            let section = settings
                .sections
                .iter()
                .find(|section| section.id == format!("app/{app}"))
                .unwrap();
            assert_eq!(section.title, app);
            assert!(
                matches!(&section.icon, Some(canopa_panel_protocol::PanelIcon::Theme { names, .. }) if names == &[format!("{app}-icon")])
            );
            assert_eq!(
                section.controls.len(),
                categories.len() + 1,
                "category controls must be deduplicated and page-local"
            );
            for category in categories {
                assert!(
                    section
                        .controls
                        .iter()
                        .any(|control| control.key.ends_with(category)),
                    "missing category permission for {category}"
                );
            }
        }
        let back = invoke(&settings, "Back to notifications");
        session.send(&back).await.unwrap();
        let returned = session.next().await.unwrap();
        assert_eq!(
            returned.sections, content.sections,
            "settings must preserve the reading position"
        );
        content = returned;
        for item in content.sections.iter().flat_map(|section| &section.items) {
            assert_eq!(
                item.title,
                format!("Message {}", 23 - seen.len()),
                "newest-first order must survive interleaved apps, attention states and page boundaries"
            );
            assert!(
                seen.insert(item.title.clone()),
                "a stable notification appeared on two pages"
            );
            let body = item.rich_body.as_ref().unwrap();
            assert_eq!(
                body.segments
                    .iter()
                    .filter_map(|segment| match segment {
                        canopa_panel_protocol::RichBodySegment::Text { text, .. } =>
                            Some(text.len()),
                        _ => None,
                    })
                    .sum::<usize>(),
                BODY
            );
        }
        if !content
            .actions
            .iter()
            .any(|action| action.label == "Next page")
        {
            break;
        }
        session.send(&invoke(&content, "Next page")).await.unwrap();
        content = session.next().await.unwrap();
    }
    assert_eq!(
        seen.len(),
        24,
        "every retained notification must be reachable"
    );
}

#[tokio::test]
async fn paginated_views_navigate_independently_and_reject_stale_navigation() {
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("history.db");
    let socket = temp.path().join("control.sock");
    let seed = Daemon::open(DaemonOptions::headless(database.clone()))
        .await
        .unwrap();
    for index in 0..36 {
        seed.receive_notification(notification_with_body(
            "Mail",
            format!("Message {index}"),
            "x".repeat(60_000),
        ))
        .await
        .unwrap();
    }
    drop(seed);
    let _daemon = start_daemon(&socket, &database);
    let mut a = center(&socket);
    let mut b = center(&socket);
    let read = |reader: &mut BufReader<UnixStream>| {
        let line = frame(reader);
        assert!(line.len() <= MAX_CENTER_BYTES);
        let content: PanelContent = serde_json::from_str(&line).unwrap();
        assert!(content.error.is_none());
        content
    };
    let send = |reader: &mut BufReader<UnixStream>, content: &PanelContent, label: &str| {
        let interaction = serde_json::to_string(&invoke(content, label)).unwrap();
        writeln!(reader.get_mut(), "{interaction}").unwrap();
    };
    let titles = |content: &PanelContent| {
        content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .map(|item| item.title.clone())
            .collect::<Vec<_>>()
    };
    let first = read(&mut a);
    let independent_first = read(&mut b);
    assert_eq!(titles(&first), titles(&independent_first));
    send(&mut a, &first, "Settings");
    let settings = read(&mut a);
    assert_eq!(settings.title, "Notification settings");
    assert!(titles(&settings).is_empty());
    // An obsolete view change cannot consume the current Back event.
    send(&mut a, &first, "Settings");
    send(&mut a, &settings, "Back to notifications");
    let first = read(&mut a);
    assert_eq!(titles(&first), titles(&independent_first));
    send(&mut a, &first, "Next page");
    let second = read(&mut a);
    assert_ne!(titles(&first), titles(&second));
    assert!(
        second
            .actions
            .iter()
            .any(|action| action.label == "Next page")
    );
    // Queue an obsolete Next and then a current Previous as a processing barrier.
    // The obsolete action must not advance the generation or consume the new one.
    send(&mut a, &first, "Next page");
    send(&mut a, &second, "Previous page");
    let returned = read(&mut a);
    assert_eq!(titles(&returned), titles(&first));
    send(&mut b, &independent_first, "Next page");
    assert_eq!(titles(&read(&mut b)), titles(&second));
    send(&mut a, &returned, "Next page");
    let second = read(&mut a);
    send(&mut a, &second, "First page");
    assert_eq!(titles(&read(&mut a)), titles(&first));
}

#[test]
fn closed_or_misused_idle_subscriptions_release_slots_without_state_changes() {
    use std::io::Read;
    use std::net::Shutdown;
    use std::time::Instant;
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let _daemon = start_daemon(&socket, &temp.path().join("history.db"));
    for round in 0..80 {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut panel = loop {
            let mut panel = center(&socket);
            if content(&mut panel).error.is_none() {
                break panel;
            }
            assert!(
                Instant::now() < deadline,
                "closed subscriptions retained all slots after {round} openings"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        match round % 3 {
            0 => drop(panel),
            1 => {
                panel.get_mut().shutdown(Shutdown::Write).unwrap();
                let mut byte = [0];
                assert_eq!(panel.read(&mut byte).unwrap(), 0);
            }
            _ => {
                // No interaction is this long. Notify may stop reading early.
                let _ = panel.get_mut().write_all(&[b'x'; 65 * 1024]);
                assert!(!matches!(panel.read(&mut [0]), Ok(1..)));
            }
        }
    }
    // A line that is not an interaction is ignored.
    let mut panel = center(&socket);
    content(&mut panel);
    panel.get_mut().write_all(b"status\n").unwrap();
    let quiet = CenterInteraction {
        interaction: canopa_panel_protocol::InteractionEvent::Invoke {
            target: canopa_panel_protocol::InteractionTarget::Section {
                id: "do-not-disturb".into(),
            },
            action_key: "canopa-notify:do-not-disturb".into(),
            value: Some("on".into()),
        },
        activation_token: None,
    };
    writeln!(
        panel.get_mut(),
        "{}",
        serde_json::to_string(&quiet).unwrap()
    )
    .unwrap();
    assert_eq!(
        content(&mut panel).title,
        "Notifications · Do Not Disturb On"
    );
    assert!(frame(&mut connect(&socket, b"status\n")).contains("available"));
}

#[tokio::test]
async fn stalled_socket_writes_expire_but_healthy_idle_panels_keep_receiving_updates() {
    use std::io::Read;
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let seed = Daemon::open(DaemonOptions::headless(database.clone()))
        .await
        .unwrap();
    for _ in 0..14 {
        seed.receive_notification(notification_with_body("Mail", "Inbox", "x".repeat(60_000)))
            .await
            .unwrap();
    }
    drop(seed);
    let _daemon = start_daemon(&socket, &database);
    let mut stalled = center(&socket);
    let mut healthy = center(&socket);
    let initial = frame(&mut healthy);
    assert!(initial.len() > 700_000 && initial.len() < 1_048_576);
    // Keep every subscription slot occupied until the stalled write deadline.
    let mut other_panels = Vec::new();
    for _ in 0..6 {
        let mut panel = center(&socket);
        let _ = frame(&mut panel);
        other_panels.push(panel);
    }
    std::thread::sleep(Duration::from_secs(6));
    let mut reopened = center(&socket);
    assert_eq!(
        content(&mut reopened).error,
        None,
        "a stalled write retained subscription admission"
    );
    let mut partial = Vec::new();
    stalled.read_to_end(&mut partial).unwrap();
    assert!(
        partial.len() < initial.len(),
        "fixture must exceed the unread socket capacity"
    );
    assert!(
        !partial.ends_with(b"\n"),
        "timed-out partial frames must not be repaired or reused"
    );

    let mut clear = connect(
        &socket,
        b"control {\"command\":\"delete-notification-history\"}\n",
    );
    let _ = frame(&mut clear);
    let content = content(&mut healthy);
    assert_eq!(content.error, None);
    assert!(
        content.sections.iter().all(|section| section.id == "empty"),
        "healthy idle panel lost its subscription"
    );
}
