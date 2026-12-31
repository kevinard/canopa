use canopa_panel_protocol::{InteractionEvent, InteractionTarget, PanelContent};
use canopa_shell::external_panel::canopa::CanopaSession;

fn content(json: serde_json::Value) -> PanelContent {
    serde_json::from_value(json).unwrap()
}

#[tokio::test]
async fn live_controls_preserve_keyboard_target_without_accepting_stale_actions() {
    use canopa_panel_protocol::PanelAction;
    let session = CanopaSession::default();
    let mut content = PanelContent::new("Sound");
    content
        .actions
        .push(PanelAction::new("volume-up", "Increase volume"));
    let mut first = session.prepare(content.clone()).await.unwrap();
    first.move_focus(true);
    let old_action = first.focused_action_id().unwrap().to_owned();
    content.title = "Sound: 55%".into();
    let mut updated = session.prepare(content.clone()).await.unwrap();
    updated.preserve_focus_from(&first);
    assert_eq!(updated.focused_label(), Some("Increase volume"));
    assert_ne!(updated.focused_action_id(), Some(old_action.as_str()));
    assert!(session.interaction(&old_action).is_none());
    assert!(
        session
            .interaction(updated.focused_action_id().unwrap())
            .is_some()
    );
    content.actions.clear();
    let mut removed = session.prepare(content).await.unwrap();
    removed.preserve_focus_from(&updated);
    assert!(removed.focused_action_id().is_none());
}

#[tokio::test]
async fn keyboard_selection_names_action_before_context_and_preserves_wire_target() {
    let panel = content(serde_json::json!({
        "title": "Notifications", "actions": [], "error": null,
        "sections": [{"id": "mail", "title": "Mail", "controls": [{
            "key": "permission", "label": "App permission", "value": "allow",
            "options": [{"label": "Allow", "value": "allow"}, {"label": "Silence", "value": "silence"}]
        }], "items": [{"id": "message", "title": "An important message", "metadata": [],
            "actions": [{"key": "opaque/key", "label": "Reply", "value": "captured-revision"}]
        }]}]
    }));
    let session = CanopaSession::default();
    let mut snapshot = session.prepare(panel).await.unwrap();
    snapshot.move_focus(true);
    assert_eq!(
        snapshot.focused_label(),
        Some("App permission: Allow · Mail")
    );
    snapshot.move_focus(true);
    assert_eq!(
        snapshot.focused_label(),
        Some("App permission: Silence · Mail")
    );
    snapshot.move_focus(true);
    assert_eq!(
        snapshot.focused_label(),
        Some("Reply · Mail · An important message")
    );
    assert_eq!(
        session.interaction(snapshot.focused_action_id().unwrap()),
        Some(InteractionEvent::Invoke {
            target: InteractionTarget::Item {
                id: "message".into()
            },
            action_key: "opaque/key".into(),
            value: Some("captured-revision".into()),
        })
    );
}

#[tokio::test]
async fn a_panel_prepares_only_bounded_local_images() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("body.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(&path)
        .unwrap();
    let panel = content(
        serde_json::json!({"title":"Images","actions":[],"error":null,"sections":[{"id":"mail","title":"Mail","controls":[],"items":[{"id":"1","title":"Photo","body":"fallback","styled_body":null,"rich_body":{"segments":[{"kind":"image","image":{"source":{"kind":"local_path","path":path},"alt":"Red square"}}]},"metadata":[],"actions":[]}]}]}),
    );
    let snapshot = CanopaSession::default().prepare(panel).await.unwrap();
    assert!(
        matches!(
            snapshot.image(path.to_str().unwrap()),
            Some(iced::widget::image::Handle::Rgba {
                width: 2,
                height: 2,
                ..
            })
        ),
        "decoded image: {:?}",
        snapshot.image(path.to_str().unwrap())
    );
    assert!(
        snapshot
            .image("https://example.invalid/image.png")
            .is_none()
    );
}

#[tokio::test]
async fn canopa_image_policy_keeps_smaller_limits_thumbnailing_and_codec_support() {
    let temp = tempfile::tempdir().unwrap();
    let small = temp.path().join("small.gif");
    let large = temp.path().join("thumbnail.png");
    let wide = temp.path().join("wide.png");
    let oversized = temp.path().join("oversized.png");
    image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 0, 0, 255]))
        .save(&small)
        .unwrap();
    image::RgbaImage::from_pixel(1024, 512, image::Rgba([255, 0, 0, 255]))
        .save(&large)
        .unwrap();
    image::RgbaImage::from_pixel(2049, 1, image::Rgba([255, 0, 0, 255]))
        .save(&wide)
        .unwrap();
    std::fs::File::create(&oversized)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let paths = [&small, &large, &wide, &oversized];
    let segments: Vec<_> = paths.iter().map(|path| serde_json::json!({
        "kind": "image", "image": {"source": {"kind": "local_path", "path": path}, "alt": "Unavailable"}
    })).collect();
    let panel = content(serde_json::json!({
        "title": "Images", "actions": [], "error": null, "sections": [{
            "id": "images", "title": "Images", "controls": [], "items": [{
                "id": "images", "title": "Images", "rich_body": {"segments": segments},
                "metadata": [], "actions": []
            }]
        }]
    }));
    let snapshot = CanopaSession::default().prepare(panel).await.unwrap();
    assert!(matches!(
        snapshot.image(small.to_str().unwrap()),
        Some(iced::widget::image::Handle::Rgba {
            width: 4,
            height: 2,
            ..
        })
    ));
    assert!(matches!(
        snapshot.image(large.to_str().unwrap()),
        Some(iced::widget::image::Handle::Rgba {
            width: 512,
            height: 256,
            ..
        })
    ));
    assert!(snapshot.image(wide.to_str().unwrap()).is_none());
    assert!(snapshot.image(oversized.to_str().unwrap()).is_none());
}

#[tokio::test]
async fn a_panel_rejects_ambiguous_item_ids() {
    let item = serde_json::json!({"id": "1", "title": "Message", "metadata": [], "actions": []});
    let panel = content(serde_json::json!({
        "title": "Notifications", "actions": [], "error": null,
        "sections": [{"id": "mail", "title": "Mail", "controls": [], "items": [item, item]}]
    }));
    assert!(CanopaSession::default().prepare(panel).await.is_err());
}

#[tokio::test]
async fn keyboard_focus_visits_each_action_and_resets_on_replacement() {
    use canopa_panel_protocol::PanelAction;
    let mut panel = PanelContent::new("Notifications");
    panel.actions = vec![
        PanelAction::new("clear", "Clear"),
        PanelAction::new("delete", "Delete history"),
    ];
    let session = CanopaSession::default();
    let mut snapshot = session.prepare(panel.clone()).await.unwrap();
    assert!(snapshot.focused_action_id().is_none());
    for action in &panel.actions {
        snapshot.move_focus(true);
        assert_eq!(
            snapshot.focused_action_id(),
            Some(
                snapshot
                    .action_id(InteractionTarget::Content, action)
                    .as_str()
            )
        );
    }
    let next = session.prepare(panel).await.unwrap();
    assert!(next.focused_action_id().is_none());
}

#[tokio::test]
async fn numeric_controls_keep_opaque_focus_but_only_accept_advertised_current_values() {
    use canopa_shell::external_panel::canopa::slider_value_action;
    let content: PanelContent = serde_json::from_value(serde_json::json!({
        "title":"Level", "error":null, "actions":[], "sections":[{
            "id":"s", "title":"Levels", "controls":[], "items":[{
                "id":"i", "title":"Device", "body":null, "styled_body":null, "rich_body":null,
                "metadata":[], "actions":[], "slider":{"key":"level","label":"Level",
                "min":0,"max":100,"step":1,"value":40,"unit":"%"}
            }]
        }]
    }))
    .unwrap();
    let session = CanopaSession::default();
    let mut initial = session.prepare(content.clone()).await.unwrap();
    initial.move_focus(true);
    let id = initial.focused_action_id().unwrap().to_owned();
    assert!(initial.slider(&id).is_some());
    assert!(
        session.interaction(&id).is_none(),
        "focusing or pressing Enter must not change a level"
    );
    let selected = slider_value_action(&id, 63).unwrap();
    assert!(session.interaction(&selected).is_some());
    assert!(
        session
            .interaction(&slider_value_action(&id, 101).unwrap())
            .is_none()
    );
    let mut next = session.prepare(content).await.unwrap();
    next.preserve_focus_from(&initial);
    assert_eq!(next.focused_label(), initial.focused_label());
    assert_ne!(next.focused_action_id(), Some(id.as_str()));
    assert!(session.interaction(&selected).is_none());
}
