//! Version selection is explicit; the Wi-Fi operation loop remains transport-neutral.
use canopa_panel_protocol::{
    InteractionEvent, InteractionTarget, PanelInput, ProtocolError, v1, v5,
};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufRead, AsyncWrite};

#[derive(Clone, Default)]
pub enum Transport {
    #[default]
    V1,
    V5(Arc<Mutex<V5State>>),
}

#[derive(Default)]
pub struct V5State {
    session: v5::Session,
    revision: u64,
    /// The Wi-Fi panel shows at most one input at a time.
    input: Option<OpenInput>,
}

struct OpenInput {
    item: String,
    field: PanelInput,
    since: u64,
}

impl V5State {
    fn replace(
        &mut self,
        content: v5::Content,
        update: v5::Update,
    ) -> Result<v5::Response, ProtocolError> {
        let response = self.session.replace(content, update)?;
        self.revision = response.revision;
        let v5::Content::Rich(content) = &response.content else {
            self.input = None;
            return Ok(response);
        };
        self.input = content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .find_map(|item| {
                let field = item.input.as_ref()?;
                let since = self
                    .input
                    .as_ref()
                    .filter(|open| open.item == item.id && open.field.key == field.key)
                    .map_or(response.revision, |open| open.since);
                Some(OpenInput {
                    item: item.id.clone(),
                    field: field.clone(),
                    since,
                })
            });
        Ok(response)
    }

    fn accepts(&self, message: &v5::HostMessage) -> bool {
        if self.session.accepts(message) {
            return true;
        }
        // The host may write just before it reads the revision we published.
        // Only a submission to a continuously open field can cross that gap.
        let v5::HostMessage::Event {
            revision,
            interaction:
                v5::Interaction::Rich(InteractionEvent::Invoke {
                    target: InteractionTarget::Item { id },
                    action_key,
                    value: Some(value),
                }),
            activation_token: None,
            ..
        } = message
        else {
            return false;
        };
        self.input.as_ref().is_some_and(|open| {
            (open.since..self.revision).contains(revision)
                && open.item == *id
                && open.field.key == *action_key
                && open.field.accepts(value)
        })
    }
}
pub enum Input {
    V1(v1::HostMessage),
    V5(v5::HostMessage),
}
impl Input {
    pub(crate) fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::V1(
                v1::HostMessage::Handshake(_) | v1::HostMessage::Event(v1::ProviderEvent::Close)
            ) | Self::V5(v5::HostMessage::Close { .. })
        )
    }
}
pub enum Action {
    /// A form event (`niribar-v1`, or a form shown to a `canopa-v5` host).
    Event(v1::ProviderEvent),
    /// A rich panel action.
    Rich(canopa_panel_protocol::InteractionEvent),
    Close,
    Ignore,
}

impl Transport {
    pub fn v5() -> Self {
        Self::V5(Default::default())
    }

    pub async fn handshake(
        &self,
        reader: &mut (impl AsyncBufRead + Unpin),
    ) -> Result<(), ProtocolError> {
        if matches!(self, Self::V1) {
            let v1::HostMessage::Handshake(handshake) = v1::read_frame(reader).await? else {
                return Err(ProtocolError::UnexpectedMessage);
            };
            if handshake.protocol_version != v1::PROTOCOL_VERSION {
                return Err(ProtocolError::IncompatibleVersion(
                    handshake.protocol_version,
                ));
            }
        }
        Ok(())
    }

    pub async fn read(
        &self,
        reader: &mut (impl AsyncBufRead + Unpin),
    ) -> Result<Input, ProtocolError> {
        match self {
            Self::V1 => v1::read_frame(reader).await.map(Input::V1),
            Self::V5(_) => v5::HostMessage::read_async(reader)
                .await?
                .map(Input::V5)
                .ok_or(ProtocolError::FrameTooShort),
        }
    }

    /// Validate when dequeued, not when read: progress may retire a queued event.
    pub fn action(&self, input: Option<Input>) -> Action {
        match (self, input) {
            (_, None) | (Self::V1, Some(Input::V1(v1::HostMessage::Handshake(_)))) => Action::Close,
            (Self::V1, Some(Input::V1(v1::HostMessage::Event(v1::ProviderEvent::Close)))) => {
                Action::Close
            }
            (Self::V1, Some(Input::V1(v1::HostMessage::Event(event)))) => Action::Event(event),
            (Self::V5(state), Some(Input::V5(message)))
                if state.lock().unwrap().accepts(&message) =>
            {
                match message {
                    v5::HostMessage::Close { .. } => Action::Close,
                    v5::HostMessage::Event {
                        interaction: v5::Interaction::Form(event),
                        ..
                    } => Action::Event(event),
                    v5::HostMessage::Event {
                        interaction: v5::Interaction::Rich(event),
                        ..
                    } => Action::Rich(event),
                }
            }
            _ => Action::Ignore,
        }
    }

    /// Publish a view: a form on either version, a rich panel on `canopa-v5`.
    pub async fn write(
        &self,
        writer: &mut (impl AsyncWrite + Unpin),
        view: super::View,
        initial: bool,
        update: v5::Update,
    ) -> Result<(), ProtocolError> {
        let bytes = match (self, view) {
            (Self::V1, super::View::Form(content)) => v1::encode_frame(&if initial {
                v1::ProviderMessage::Handshake {
                    protocol_version: v1::PROTOCOL_VERSION,
                    content,
                }
            } else {
                v1::ProviderMessage::Content { content }
            })?,
            (Self::V1, super::View::Panel(_)) => return Err(ProtocolError::UnexpectedMessage),
            (Self::V5(state), view) => {
                let (content, update) = match view {
                    super::View::Panel(rich) => (v5::Content::Rich(rich), v5::Update::Replace),
                    super::View::Form(form) => (v5::Content::Form(form), update),
                };
                state.lock().unwrap().replace(content, update)?.encode()?
            }
        };
        crate::provider_io::write_frame(writer, &bytes).await
    }

    /// Whether this host draws the rich panel.
    pub fn rich(&self) -> bool {
        matches!(self, Self::V5(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_published_update_keeps_submissions_to_its_continuously_open_field() {
        use canopa_panel_protocol::{PanelContent, PanelItem, PanelSection};

        let mut content = PanelContent::new("Wi-Fi");
        content.sections.push(PanelSection {
            id: "networks".into(),
            title: String::new(),
            icon: None,
            controls: Vec::new(),
            items: vec![PanelItem {
                id: "home".into(),
                title: "Home".into(),
                input: Some(PanelInput {
                    key: "password".into(),
                    label: "Password".into(),
                    min_bytes: 8,
                    max_bytes: 64,
                    ..Default::default()
                }),
                ..Default::default()
            }],
        });
        let mut state = V5State::default();
        let initial = state
            .replace(v5::Content::Rich(content.clone()), v5::Update::Replace)
            .unwrap();
        let submission = |text: &str| {
            v5::HostMessage::event(
                initial.revision,
                v5::Interaction::Rich(InteractionEvent::Invoke {
                    target: InteractionTarget::Item { id: "home".into() },
                    action_key: "password".into(),
                    value: Some(text.into()),
                }),
            )
        };
        content.sections[0].items[0].input.as_mut().unwrap().error = Some("Out of range".into());
        let refreshed = v5::Content::Rich(content.clone());
        state
            .replace(refreshed.clone(), v5::Update::Replace)
            .unwrap();
        assert!(state.accepts(&submission("test-password")));
        assert!(!state.accepts(&submission("short")));

        content.sections[0].items[0].input = None;
        state
            .replace(v5::Content::Rich(content), v5::Update::Replace)
            .unwrap();
        assert!(!state.accepts(&submission("test-password")));
        state.replace(refreshed, v5::Update::Replace).unwrap();
        assert!(!state.accepts(&submission("test-password")));
    }

    #[tokio::test]
    async fn both_versions_bound_a_blocked_host_output() {
        for transport in [Transport::V1, Transport::v5()] {
            let (mut writer, _host_not_reading) = tokio::io::duplex(1);
            let result = tokio::time::timeout(
                std::time::Duration::from_millis(2300),
                transport.write(
                    &mut writer,
                    super::super::View::Form(super::super::no_control_document()),
                    true,
                    v5::Update::Replace,
                ),
            )
            .await;
            assert!(
                matches!(result, Ok(Err(ProtocolError::Io(_)))),
                "blocked host output did not terminate within its publication deadline"
            );
        }
    }
}
