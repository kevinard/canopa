//! Turn a panel's `canopa-v5` content into host-owned, revision-scoped controls.
use crate::surface::panel::ExternalPanelDocument;
use canopa_panel_protocol::{
    ProtocolError,
    v5::{self, FormElement, FormEvent, Line as _},
};
use canopa_shell::{external_panel::canopa::CanopaSession, panels::Frame};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct State {
    contract: v5::Session,
    revision: u64,
    /// The last frame shown; the panel may skip some.
    frame: u64,
    rich_generation: Option<u64>,
}

#[derive(Clone)]
pub(super) struct Session {
    id: String,
    state: Arc<Mutex<State>>,
    rich: CanopaSession,
}

impl Session {
    pub fn new(id: String) -> Self {
        Self {
            id,
            state: Default::default(),
            rich: Default::default(),
        }
    }

    /// The controls of a new frame, which replaces the previous one.
    pub fn show(&self, frame: &Frame) -> Result<ExternalPanelDocument, ProtocolError> {
        let response = frame.response.clone();
        let (document, generation) = match response.content.clone() {
            v5::Content::Form(mut form) => {
                for element in &mut form.elements {
                    let id = match element {
                        FormElement::Button { id, .. }
                        | FormElement::TextInput { id, .. }
                        | FormElement::SelectableList { id, .. } => id,
                        _ => continue,
                    };
                    *id = serde_json::to_string(&(&self.id, response.revision, &*id))
                        .expect("opaque ID");
                }
                (form.into(), None)
            }
            v5::Content::Rich(content) => {
                let mut snapshot = CanopaSession::snapshot(content, frame.assets.clone())?;
                let shown = self.state.lock().unwrap().frame;
                snapshot.reopened = frame
                    .inputs
                    .iter()
                    .filter(|(_, since)| **since > shown)
                    .map(|(input, _)| input.clone())
                    .collect();
                let generation = snapshot.generation();
                (
                    ExternalPanelDocument::Canopa(Box::new(snapshot)),
                    Some(generation),
                )
            }
        };
        let mut state = self.state.lock().unwrap();
        let revision = response.revision;
        // The link checked it, and its revision: the frames between are gone.
        state.contract = v5::Session::default();
        state.contract.follow(response)?;
        if let Some(snapshot) = document.canopa() {
            self.rich.observe(snapshot);
        }
        state.revision = revision;
        state.frame = frame.serial;
        state.rich_generation = generation;
        Ok(document)
    }

    fn candidate(&self, mut event: FormEvent) -> Option<v5::HostMessage> {
        let state = self.state.lock().unwrap();
        let interaction = if let Some(generation) = state.rich_generation {
            let FormEvent::ButtonActivated { element_id } = event else {
                return None;
            };
            let (captured, _): (u64, canopa_panel_protocol::InteractionEvent) =
                serde_json::from_str(&element_id).ok()?;
            if captured != generation {
                return None;
            }
            v5::Interaction::Rich(self.rich.interaction(&element_id)?)
        } else {
            let element_id = match &mut event {
                FormEvent::ButtonActivated { element_id }
                | FormEvent::SelectableListEntryActivated { element_id, .. }
                | FormEvent::SelectableListCustomValueSubmitted { element_id, .. }
                | FormEvent::TextInputChanged { element_id, .. }
                | FormEvent::TextInputSubmitted { element_id, .. } => element_id,
            };
            let (session, revision, original): (String, u64, String) =
                serde_json::from_str(element_id).ok()?;
            if session != self.id || revision != state.revision {
                return None;
            }
            *element_id = original;
            v5::Interaction::Form(event)
        };
        Some(v5::HostMessage::event(state.revision, interaction))
    }

    fn message(&self, event: FormEvent) -> Option<v5::HostMessage> {
        let message = self.candidate(event)?;
        self.state
            .lock()
            .unwrap()
            .contract
            .accepts(&message)
            .then_some(message)
    }

    pub(super) fn requests_activation(&self, event: &FormEvent) -> bool {
        let Some(message) = self.message(event.clone()) else {
            return false;
        };
        self.state
            .lock()
            .unwrap()
            .contract
            .requests_activation(&message)
    }

    pub(super) fn input_fits(&self, event: &FormEvent) -> bool {
        // Check the longer submit envelope before accepting a local edit.
        // The value is never truncated, especially for secret inputs.
        let event = match event {
            FormEvent::TextInputChanged { element_id, value } => FormEvent::TextInputSubmitted {
                element_id: element_id.clone(),
                value: value.clone(),
            },
            _ => event.clone(),
        };
        let Some(mut message) = self.candidate(event) else {
            return true;
        };
        if let v5::HostMessage::Event { revision, .. } = &mut message {
            *revision = u64::MAX;
        }
        message.encode().is_ok()
    }

    /// A submission was built from the displayed field by this session's
    /// host. It may cross a revision when that same input still accepts it;
    /// `None` tells the host to keep the draft and show feedback.
    pub(super) fn submission(&self, action_id: &str) -> Option<v5::HostMessage> {
        let state = self.state.lock().unwrap();
        state.rich_generation?;
        let interaction = self.rich.current_input_submission(action_id)?;
        let message = v5::HostMessage::event(state.revision, v5::Interaction::Rich(interaction));
        state.contract.accepts(&message).then_some(message)
    }

    /// The message for an event; `None` when the control it came from is gone.
    pub(super) fn event(
        &self,
        event: FormEvent,
        activation_token: Option<String>,
    ) -> Result<Option<v5::HostMessage>, ProtocolError> {
        if !self.input_fits(&event) {
            return Err(ProtocolError::FrameTooLarge);
        }
        Ok(self
            .message(event)
            .map(|message| message.with_activation_token(activation_token))
            .filter(|message| self.state.lock().unwrap().contract.accepts(message)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(host: &Session, response: &v5::Response) -> ExternalPanelDocument {
        host.show(&Frame {
            response: response.clone(),
            assets: Default::default(),
            serial: response.revision,
            inputs: Default::default(),
        })
        .unwrap()
    }

    fn form(value: &str) -> v5::Content {
        v5::Content::Form(v5::FormContent {
            elements: vec![
                FormElement::TextInput {
                    id: "password".into(),
                    label: "Password".into(),
                    value: value.into(),
                    secret: true,
                    error: None,
                },
                FormElement::Button {
                    id: "connect".into(),
                    label: "Connect".into(),
                },
            ],
        })
    }
    fn button(document: &ExternalPanelDocument) -> String {
        let FormElement::Button { id, .. } = &document.elements()[1] else {
            panic!("button")
        };
        id.clone()
    }
    #[test]
    fn form_ids_preserve_edits_and_reject_replacements_and_other_sessions() {
        let mut provider = v5::Session::default();
        let host = Session::new("first".into());
        let initial = provider.replace(form(""), v5::Update::Replace).unwrap();
        let document = show(&host, &initial);
        let old = button(&document);
        let message = host
            .message(FormEvent::ButtonActivated {
                element_id: old.clone(),
            })
            .unwrap();
        assert!(provider.accepts(&message));
        let echo = provider
            .replace(form("typed"), v5::Update::PreserveFormEdits)
            .unwrap();
        let document = show(&host, &echo);
        assert_eq!(button(&document), old);
        let second = Session::new("second".into());
        show(&second, &initial);
        assert!(
            second
                .message(FormEvent::ButtonActivated {
                    element_id: old.clone()
                })
                .is_none()
        );
        let replacement = provider.replace(form(""), v5::Update::Replace).unwrap();
        show(&host, &replacement);
        assert!(
            host.message(FormEvent::ButtonActivated { element_id: old })
                .is_none()
        );
    }
    #[test]
    fn rich_ids_keep_domain_values_and_reject_replaced_actions() {
        let host = Session::new("center".into());
        let mut provider = v5::Session::default();
        let mut content = v5::RichContent::new("Center");
        content.actions.push(canopa_panel_protocol::PanelAction {
            request_activation_token: false,
            destructive: false,
            pressed: None,
            secondary: false,
            primary: false,
            symbol: None,
            dismiss: false,
            detail: None,
            key: "opaque".into(),
            label: "Open".into(),
            value: Some("daemon/revision".into()),
        });
        let response = provider
            .replace(v5::Content::Rich(content.clone()), v5::Update::Replace)
            .unwrap();
        let document = show(&host, &response);
        let snapshot = document.canopa().unwrap();
        let id = snapshot.action_id(
            canopa_panel_protocol::InteractionTarget::Content,
            &content.actions[0],
        );
        let message = host
            .message(FormEvent::ButtonActivated {
                element_id: id.clone(),
            })
            .unwrap();
        assert!(provider.accepts(&message));
        let bytes = message.encode().unwrap();
        assert!(
            String::from_utf8(bytes)
                .unwrap()
                .contains("daemon/revision")
        );
        let replacement = provider
            .replace(v5::Content::Rich(content), v5::Update::Replace)
            .unwrap();
        show(&host, &replacement);
        assert!(
            host.message(FormEvent::ButtonActivated { element_id: id })
                .is_none()
        );
    }

    #[test]
    fn activation_context_keeps_opaque_values_and_drops_replaced_callbacks() {
        let host = Session::new("activation".into());
        let mut provider = v5::Session::default();
        let mut content = v5::RichContent::new("Actions");
        content.actions.push(canopa_panel_protocol::PanelAction {
            value: Some("domain/opaque-value".into()),
            ..canopa_panel_protocol::PanelAction::new("open", "Open").with_activation_token()
        });
        let response = provider
            .replace(v5::Content::Rich(content.clone()), v5::Update::Replace)
            .unwrap();
        let document = show(&host, &response);
        let id = document.canopa().unwrap().action_id(
            canopa_panel_protocol::InteractionTarget::Content,
            &content.actions[0],
        );
        let event = FormEvent::ButtonActivated { element_id: id };
        assert!(host.requests_activation(&event));
        let message = host
            .event(event.clone(), Some("fresh".into()))
            .unwrap()
            .unwrap();
        assert!(provider.accepts(&message));
        let v5::HostMessage::Event {
            activation_token,
            interaction:
                v5::Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke { value, .. }),
            ..
        } = message
        else {
            panic!("rich action");
        };
        assert_eq!(activation_token.as_deref(), Some("fresh"));
        assert_eq!(value.as_deref(), Some("domain/opaque-value"));
        let response = provider
            .replace(v5::Content::Rich(content), v5::Update::Replace)
            .unwrap();
        show(&host, &response);
        assert!(!host.requests_activation(&event));
        assert!(
            host.event(event, Some("late".into())).unwrap().is_none(),
            "a queued token cannot activate replacement content"
        );
    }
}
