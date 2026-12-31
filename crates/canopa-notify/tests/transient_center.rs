use crate::support;

use canopa_notify_client::{CenterInteraction, CenterSession};
use canopa_panel_protocol::{InteractionEvent, InteractionTarget, PanelContent};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::path::Path;
use std::process::Child;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use zbus::zvariant::OwnedValue;

struct DaemonProcess(Child);

impl DaemonProcess {
    fn start(socket: &Path, database: &Path, bus_name: &str) -> Self {
        let mut process = Self(support::spawn_canopa_notify([
            "daemon",
            "--headless",
            "--socket",
            support::path_arg(socket),
            "--database",
            support::path_arg(database),
            "--dev-bus-name",
            bus_name,
        ]));
        support::wait_for_status_with_child(socket, &mut process.0);
        process
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// A view of the Center, as the Shell holds one.
struct Center {
    session: CenterSession,
    first: Option<PanelContent>,
}

impl Center {
    async fn open(socket: &Path) -> Self {
        let (session, first) = CenterSession::connect(socket).await.unwrap();
        Self {
            session,
            first: Some(first),
        }
    }

    async fn next(&mut self) -> PanelContent {
        let content = match self.first.take() {
            Some(first) => first,
            None => tokio::time::timeout(Duration::from_secs(5), self.session.next())
                .await
                .expect("Center update deadline")
                .unwrap(),
        };
        assert_eq!(content.error, None);
        content
    }

    async fn invoke(&mut self, id: &str, key: &str, value: Option<String>) {
        let interaction = InteractionEvent::Invoke {
            target: InteractionTarget::Item { id: id.to_owned() },
            action_key: key.to_owned(),
            value,
        };
        let interaction = CenterInteraction {
            interaction,
            activation_token: None,
        };
        self.session.send(&interaction).await.unwrap();
    }
}

async fn action_signal(signals: &mut zbus::proxy::SignalStream<'_>) -> (u32, String) {
    tokio::time::timeout(Duration::from_secs(3), signals.next())
        .await
        .expect("missing action signal")
        .unwrap()
        .body()
        .deserialize()
        .unwrap()
}

/// Open or dismiss, past the clock button of stored notifications.
fn lifecycle_action(
    item: &canopa_panel_protocol::PanelItem,
) -> &canopa_panel_protocol::PanelAction {
    item.actions
        .iter()
        .find(|action| action.key != "canopa-notify:snooze-menu")
        .unwrap()
}

/// Send an action's command by itself, as a view that missed later content
/// would, and whether Notify took it.
async fn accepts_captured_action(
    socket: &Path,
    action: &canopa_panel_protocol::PanelAction,
) -> bool {
    let mut connection = tokio::net::UnixStream::connect(socket).await.unwrap();
    let request = format!("control {}\n", action.value.as_deref().unwrap());
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(
        Duration::from_secs(3),
        BufReader::new(connection).read_line(&mut response),
    )
    .await
    .expect("command completion deadline")
    .unwrap();
    !response.starts_with("error ")
}

#[tokio::test]
async fn captured_center_action_cannot_invoke_a_reused_key_on_replacement_content() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let bus_name = format!("org.canopa.TransientCenter.Revision{}", std::process::id());
    let _daemon = DaemonProcess::start(&socket, &database, &bus_name);
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut signals = proxy.receive_signal("ActionInvoked").await.unwrap();
    let mut center = Center::open(&socket).await;
    // An empty Center shows only its empty-state placeholder.
    assert!(
        center
            .next()
            .await
            .sections
            .iter()
            .all(|section| section.id == "empty")
    );
    for transient in [false, true] {
        let mut wire_id = 0u32;
        let mut captured: Option<canopa_panel_protocol::PanelItem> = None;
        for summary in ["Original", "Replacement"] {
            wire_id = proxy
                .call(
                    "Notify",
                    &(
                        "Preview",
                        wire_id,
                        "",
                        summary,
                        "",
                        vec!["same", "Open"],
                        HashMap::from([
                            ("transient".to_string(), OwnedValue::from(transient)),
                            ("resident".to_string(), OwnedValue::from(true)),
                        ]),
                        0i32,
                    ),
                )
                .await
                .unwrap();
            let content = center.next().await;
            let item = content.sections[0]
                .items
                .iter()
                .find(|item| item.title == summary)
                .unwrap();
            if let Some(old) = captured.as_ref() {
                assert_eq!(item.id, old.id, "replacement must preserve item identity");
                assert!(!accepts_captured_action(&socket, &old.actions[0]).await);
                assert!(accepts_captured_action(&socket, &item.actions[0]).await);
                assert_eq!(action_signal(&mut signals).await, (wire_id, "same".into()));
                center.next().await;
            } else {
                captured = Some(item.clone());
            }
        }
        proxy
            .call::<_, _, ()>("CloseNotification", &(wire_id,))
            .await
            .unwrap();
        center.next().await;
    }
}

#[tokio::test]
async fn center_marks_transient_items_and_routes_every_action_to_the_live_sender() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let bus_name = format!("org.canopa.TransientCenter.Actions{}", std::process::id());
    let _daemon = DaemonProcess::start(&socket, &database, &bus_name);
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut signals = proxy.receive_signal("ActionInvoked").await.unwrap();
    let wire_id: u32 = proxy
        .call(
            "Notify",
            &(
                "Preview",
                0u32,
                "",
                "Runtime only",
                "<b>Preview</b> body",
                vec![
                    "default",
                    "",
                    "one",
                    "First",
                    "two",
                    "Second",
                    "three",
                    "Third",
                    "canopa-notify:clear-active",
                    "Fourth — opaque sender action",
                ],
                HashMap::from([
                    ("transient".to_string(), OwnedValue::from(true)),
                    ("resident".to_string(), OwnedValue::from(true)),
                ]),
                0i32,
            ),
        )
        .await
        .unwrap();
    let mut center = Center::open(&socket).await;
    let content = center.next().await;
    assert_eq!(content.sections.len(), 1);
    let item = &content.sections[0].items[0];
    assert_eq!(
        item.metadata.len(),
        1,
        "transient retention is not card content"
    );
    assert_eq!(item.metadata[0].key, "received");
    let body = item.rich_body.as_ref().unwrap();
    assert!(
        matches!(&body.segments[0], canopa_panel_protocol::RichBodySegment::Text { text, style } if text == "Preview" && style.bold)
    );
    assert_eq!(
        body.segments
            .iter()
            .filter_map(|segment| match segment {
                canopa_panel_protocol::RichBodySegment::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>(),
        "Preview body"
    );
    let activation = item
        .actions
        .iter()
        .find(|action| action.key == "canopa-notify:activate-item")
        .expect("the host needs an advertised item-activation control");
    assert_eq!(activation.label, "Open notification");
    let named_actions: Vec<_> = item
        .actions
        .iter()
        .filter(|action| action.key == "canopa-notify:notification-action")
        .collect();
    assert_eq!(
        named_actions
            .iter()
            .map(|action| action.label.as_str())
            .collect::<Vec<_>>(),
        ["First", "Second", "Third", "Fourth — opaque sender action"]
    );
    for (action, sender_key) in
        named_actions
            .into_iter()
            .zip(["one", "two", "three", "canopa-notify:clear-active"])
    {
        center
            .invoke(&item.id, &action.key, action.value.clone())
            .await;
        assert_eq!(
            action_signal(&mut signals).await,
            (wire_id, sender_key.to_owned())
        );
        let update = center.next().await;
        assert_eq!(
            update.sections[0].items[0].id, item.id,
            "resident action removed item"
        );
    }
    center
        .invoke(&item.id, &activation.key, activation.value.clone())
        .await;
    assert_eq!(
        action_signal(&mut signals).await,
        (wire_id, "default".to_string())
    );
    assert_eq!(center.next().await.sections[0].items[0].id, item.id);
    proxy
        .call::<_, _, ()>("CloseNotification", &(wire_id,))
        .await
        .unwrap();
    // An empty Center shows only its empty-state placeholder.
    assert!(
        center
            .next()
            .await
            .sections
            .iter()
            .all(|section| section.id == "empty")
    );
}

#[tokio::test]
async fn center_targets_from_a_previous_daemon_cannot_act_on_reused_transient_ids() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let bus_name = format!("org.canopa.TransientCenter.Restart{}", std::process::id());
    let mut captured: Option<canopa_panel_protocol::PanelItem> = None;
    for _ in 0..2 {
        let daemon = DaemonProcess::start(&socket, &database, &bus_name);
        let connection = zbus::Connection::session().await.unwrap();
        let proxy = zbus::Proxy::new(
            &connection,
            bus_name.as_str(),
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await
        .unwrap();
        let mut signals = proxy.receive_signal("ActionInvoked").await.unwrap();
        let wire_id: u32 = proxy
            .call(
                "Notify",
                &(
                    "Preview",
                    0u32,
                    "",
                    "Same content and revision",
                    "",
                    vec!["default", "", "same", "Named"],
                    HashMap::from([
                        ("transient".to_string(), OwnedValue::from(true)),
                        ("resident".to_string(), OwnedValue::from(true)),
                    ]),
                    0i32,
                ),
            )
            .await
            .unwrap();
        let mut center = Center::open(&socket).await;
        let content = center.next().await;
        let item = &content.sections[0].items[0];
        if let Some(old) = captured.as_ref() {
            assert_eq!(item.id, old.id, "fixture must reuse the transient ID");
            assert_ne!(
                item.actions, old.actions,
                "new lifetime must have fresh targets"
            );
            for action in &old.actions {
                assert!(!accepts_captured_action(&socket, action).await);
            }
            for (action, key) in item.actions.iter().zip(["same", "default"]) {
                center
                    .invoke(&item.id, &action.key, action.value.clone())
                    .await;
                assert_eq!(action_signal(&mut signals).await, (wire_id, key.into()));
                center.next().await;
            }
        } else {
            captured = Some(item.clone());
        }
        drop(center);
        drop(daemon);
    }
}

#[tokio::test]
async fn center_activation_controls_cannot_switch_meaning_after_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let bus_name = format!(
        "org.canopa.TransientCenter.Activation{}",
        std::process::id()
    );
    let _daemon = DaemonProcess::start(&socket, &database, &bus_name);
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut closures = proxy.receive_signal("NotificationClosed").await.unwrap();
    let mut signals = proxy.receive_signal("ActionInvoked").await.unwrap();
    let mut center = Center::open(&socket).await;
    // An empty Center shows only its empty-state placeholder.
    assert!(
        center
            .next()
            .await
            .sections
            .iter()
            .all(|section| section.id == "empty")
    );
    for transient in [false, true] {
        for had_default in [false, true] {
            let mut wire_id = 0u32;
            let mut captured: Option<canopa_panel_protocol::PanelItem> = None;
            for (summary, has_default) in [("Original", had_default), ("Replacement", !had_default)]
            {
                wire_id = proxy
                    .call(
                        "Notify",
                        &(
                            "Preview",
                            wire_id,
                            "",
                            summary,
                            "",
                            if has_default {
                                vec!["default", ""]
                            } else {
                                vec![]
                            },
                            HashMap::from([("transient".to_string(), OwnedValue::from(transient))]),
                            0i32,
                        ),
                    )
                    .await
                    .unwrap();
                let content = center.next().await;
                let item = content.sections[0]
                    .items
                    .iter()
                    .find(|item| item.title == summary && !item.actions.is_empty())
                    .unwrap();
                if let Some(old) = captured.as_ref() {
                    assert_eq!(item.id, old.id);
                    assert!(!accepts_captured_action(&socket, lifecycle_action(old)).await);
                    assert!(accepts_captured_action(&socket, lifecycle_action(item)).await);
                    let closure = tokio::time::timeout(Duration::from_secs(3), closures.next())
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        closure.body().deserialize::<(u32, u32)>().unwrap(),
                        (wire_id, 2)
                    );
                    if has_default {
                        assert_eq!(
                            action_signal(&mut signals).await,
                            (wire_id, "default".into())
                        );
                    }
                    let update = center.next().await;
                    assert!(
                        update
                            .sections
                            .iter()
                            .flat_map(|group| &group.items)
                            .filter(|candidate| candidate.id == item.id)
                            .all(|candidate| only_removal(&candidate.actions))
                    );
                    // The completed socket exchange is a barrier: duplicate terminal events
                    // must be rejected, not interpreted against history or another live item.
                    assert!(!accepts_captured_action(&socket, &item.actions[0]).await);
                } else {
                    captured = Some(item.clone());
                }
            }
        }
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(100), signals.next())
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), closures.next())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn center_advertises_dismissal_for_live_items_but_not_inactive_history() {
    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join("control.sock");
    let database = temp.path().join("history.db");
    let bus_name = format!("org.canopa.TransientCenter.Dismiss{}", std::process::id());
    let _daemon = DaemonProcess::start(&socket, &database, &bus_name);
    let connection = zbus::Connection::session().await.unwrap();
    let proxy = zbus::Proxy::new(
        &connection,
        bus_name.as_str(),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .unwrap();
    let mut closures = proxy.receive_signal("NotificationClosed").await.unwrap();
    let mut center = Center::open(&socket).await;
    // An empty Center shows only its empty-state placeholder.
    assert!(
        center
            .next()
            .await
            .sections
            .iter()
            .all(|section| section.id == "empty")
    );
    for transient in [true, false] {
        let wire_id: u32 = proxy
            .call(
                "Notify",
                &(
                    "Preview",
                    0u32,
                    "",
                    "Dismiss me",
                    "No default action",
                    Vec::<String>::new(),
                    HashMap::from([("transient".to_string(), OwnedValue::from(transient))]),
                    0i32,
                ),
            )
            .await
            .unwrap();
        let content = center.next().await;
        let item = &content.sections[0].items[0];
        // Only a stored notification can be snoozed.
        assert_eq!(item.actions.len(), 1 + usize::from(!transient));
        let dismissal = item.actions.last().unwrap();
        assert_eq!(dismissal.key, "canopa-notify:dismiss-item");
        assert_eq!(dismissal.label, "Dismiss");
        assert!(dismissal.destructive);
        assert!(!dismissal.request_activation_token);
        assert_eq!(item.metadata.len(), 1 + usize::from(!transient));
        assert_eq!(item.metadata.last().unwrap().key, "received");
        if !transient {
            assert_eq!(item.metadata[0].label, "Unread");
            assert!(
                item.metadata[0].value.is_empty(),
                "attention is an indicator, not a status line"
            );
        }
        center
            .invoke(&item.id, &dismissal.key, dismissal.value.clone())
            .await;
        let signal = tokio::time::timeout(Duration::from_secs(3), closures.next())
            .await
            .expect("missing dismissal signal")
            .unwrap();
        assert_eq!(
            signal.body().deserialize::<(u32, u32)>().unwrap(),
            (wire_id, 2)
        );
        let after = center.next().await;
        if transient {
            assert!(after.sections.iter().all(|section| section.id == "empty"));
        } else {
            let historical = &after.sections[0].items[0];
            assert_eq!(historical.id, item.id);
            // Finished history offers only its removal.
            assert!(only_removal(&historical.actions));
            assert!(
                historical
                    .metadata
                    .iter()
                    .all(|metadata| metadata.key == "received"),
                "acknowledged cards need no state label"
            );
            // Removing it deletes the card from the Center.
            let removal = historical.actions[0].clone();
            center
                .invoke(&historical.id, &removal.key, removal.value.clone())
                .await;
            let removed = center.next().await;
            assert!(
                removed
                    .sections
                    .iter()
                    .flat_map(|section| &section.items)
                    .all(|candidate| candidate.id != item.id),
                "a removed notification left the Center"
            );
        }
    }
}

/// A finished card's only action deletes it from history.
fn only_removal(actions: &[canopa_panel_protocol::PanelAction]) -> bool {
    matches!(actions, [action] if action.key == "canopa-notify:remove-item" && action.destructive)
}
