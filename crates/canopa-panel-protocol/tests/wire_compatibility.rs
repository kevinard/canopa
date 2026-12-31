//! Fixtures use the published bytes, independent of the type constructors.
use canopa_panel_protocol::{v5::*, *};

const RICH: &[u8] = b"{\"protocol_version\":5,\"revision\":1,\"content\":{\"kind\":\"rich\",\"body\":{\"title\":\"Ready\",\"sections\":[],\"actions\":[],\"error\":null}}}\n";
const MODULE: &[u8] =
    b"{\"protocol_version\":5,\"module\":{\"text\":\"Home\",\"icon\":\"V\",\"state\":\"up\"}}\n";

#[test]
fn a_process_mixes_module_states_and_panel_content_in_one_stream() {
    let stream = [MODULE, RICH, MODULE].concat();
    let mut reader = stream.as_slice();
    let module = ProviderMessage::module(ModuleState {
        text: "Home".into(),
        icon: Some("V".into()),
        state: Some("up".into()),
        ..Default::default()
    });
    assert_eq!(module.encode().unwrap(), MODULE);
    assert_eq!(
        ProviderMessage::read(&mut reader).unwrap(),
        Some(module.clone())
    );
    let Some(ProviderMessage::Panel(response)) = ProviderMessage::read(&mut reader).unwrap() else {
        panic!("expected panel content");
    };
    assert_eq!(response.content, Content::Rich(PanelContent::new("Ready")));
    assert_eq!(response.encode().unwrap(), RICH);
    assert_eq!(ProviderMessage::read(&mut reader).unwrap(), Some(module));
    assert!(ProviderMessage::read(&mut reader).unwrap().is_none());
}

#[test]
fn module_states_are_bounded_versioned_and_strict() {
    let decode = |line: &str| ProviderMessage::decode(format!("{line}\n").as_bytes());
    // A module with nothing to say is valid: it leaves the bar.
    assert!(decode(r#"{"protocol_version":5,"module":{}}"#).is_ok());
    assert_eq!(
        decode(r#"{"protocol_version":4,"module":{}}"#),
        Err(ProtocolError::IncompatibleVersion(4))
    );
    assert!(decode(r#"{"module":{"text":"no version"}}"#).is_err());
    assert!(decode(r#"{"protocol_version":5,"module":{"tex":"typo"}}"#).is_err());
    assert!(decode(r#"{"protocol_version":5,"module":{"state":""}}"#).is_err());
    let text = |bytes| {
        ProviderMessage::module(ModuleState {
            text: "x".repeat(bytes),
            ..Default::default()
        })
        .validate()
    };
    assert!(text(MAX_MODULE_TEXT_BYTES).is_ok());
    assert!(text(MAX_MODULE_TEXT_BYTES + 1).is_err());
}

#[test]
fn host_messages_keep_their_published_bytes() {
    for (message, bytes) in [
        (
            HostMessage::open(),
            &b"{\"type\":\"open\",\"protocol_version\":5}\n"[..],
        ),
        (
            HostMessage::close(),
            b"{\"type\":\"close\",\"protocol_version\":5}\n",
        ),
    ] {
        assert_eq!(message.encode().unwrap(), bytes);
        assert_eq!(HostMessage::decode(bytes).unwrap(), message);
    }
}

#[test]
fn form_content_contains_only_provider_fields() {
    let wire = br#"{"elements":[{"type":"selectable-list","id":"networks","entries":[{"id":"home","label":"Home","disabled":false,"active":false}],"allow_custom":true},{"type":"text-input","id":"credential","label":"Password","value":"","secret":true}]}"#;
    let content: FormContent = serde_json::from_slice(wire).unwrap();
    content.validate().unwrap();
    assert_eq!(serde_json::to_vec(&content).unwrap(), wire);
    assert!(
        serde_json::from_str::<FormContent>(r#"{"elements":[{"type":"canopa","snapshot":{}}]}"#)
            .is_err()
    );
}

#[test]
fn optional_section_icons_and_attributions_are_omitted_when_unset_and_validated() {
    let plain = serde_json::json!({"id":"mail", "title":"Mail", "items":[
        {"id":"message", "title":"Hello", "body":"Body", "styled_body":null,
         "rich_body":null, "metadata":[], "actions":[]}], "controls":[]});
    let section: PanelSection = serde_json::from_value(plain.clone()).unwrap();
    assert_eq!(serde_json::to_value(section).unwrap(), plain);
    let theme = |names: &[&str]| PanelIcon::Theme {
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        theme: "hicolor".into(),
        scale: 1,
    };
    let content = |icon: PanelIcon| {
        let mut section: PanelSection = serde_json::from_value(plain.clone()).unwrap();
        section.icon = Some(icon.clone());
        section.items[0].attribution = Some(PanelAttribution {
            label: "Mail".into(),
            icon: Some(icon),
        });
        PanelContent {
            title: "Messages".into(),
            sections: vec![section],
            ..Default::default()
        }
    };
    assert!(
        content(theme(&["org.example.Mail", "mail"]))
            .validate()
            .is_ok()
    );
    for icon in [
        PanelIcon::LocalPath {
            path: "https://example.org/icon.png".into(),
        },
        theme(&["../escape"]),
        theme(&["mail"; 3]),
    ] {
        assert!(content(icon).validate().is_err());
    }
}
