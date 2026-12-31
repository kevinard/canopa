//! Provider-first JSON lines. The provider decides what its module and panel
//! hold; how they look remains the host's.
pub use crate::{
    FormContent, FormElement, FormEvent, InteractionEvent as RichEvent, PanelContent as RichContent,
};
use crate::{MAX_INTERACTIVE_ELEMENTS, ProtocolError};
use serde::{Deserialize, Serialize};

mod interaction_limits;
mod module;
mod session;
pub use module::{
    MAX_MODULE_NAME_BYTES, MAX_MODULE_TEXT_BYTES, ModuleState, ModuleUpdate, ProviderMessage,
};
pub use session::{Session, Update};

pub const PROTOCOL_VERSION: u16 = 5;
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const MAX_EVENT_BYTES: usize = 64 * 1024;
pub const MAX_ACTIVATION_TOKEN_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "snake_case")]
pub enum Content {
    Form(FormContent),
    Rich(RichContent),
}

impl From<RichContent> for Content {
    fn from(content: RichContent) -> Self {
        Self::Rich(content)
    }
}

impl From<FormContent> for Content {
    fn from(content: FormContent) -> Self {
        Self::Form(content)
    }
}

impl Content {
    pub fn validate(&self) -> Result<(), ProtocolError> {
        let valid = match self {
            Self::Form(form) => {
                form.elements.len() <= 4096
                    && form.validate().is_ok()
                    && form
                        .elements
                        .iter()
                        .map(|element| match element {
                            FormElement::SelectableList { entries, .. } => {
                                entries.len().saturating_add(1)
                            }
                            _ => 1,
                        })
                        .try_fold(0_usize, |count, next| count.checked_add(next))
                        .is_some_and(|count| count <= MAX_INTERACTIVE_ELEMENTS)
            }
            Self::Rich(content) => content.validate().is_ok(),
        };
        if valid {
            interaction_limits::validate(self)
        } else {
            Err(ProtocolError::InvalidContent("invalid v5 content".into()))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "event", rename_all = "snake_case")]
pub enum Interaction {
    Form(FormEvent),
    Rich(RichEvent),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub protocol_version: u16,
    /// Interaction revision. Repeated only for compatible form input echoes.
    pub revision: u64,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostMessage {
    Event {
        protocol_version: u16,
        revision: u64,
        interaction: Interaction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activation_token: Option<String>,
    },
    /// The panel of a process that also has a bar module was opened. Sent only
    /// to such a process: another one is started when its panel opens.
    Open { protocol_version: u16 },
    /// The panel was closed. A process without a module on the bar exits.
    Close { protocol_version: u16 },
}

impl HostMessage {
    pub fn event(revision: u64, interaction: Interaction) -> Self {
        Self::Event {
            protocol_version: PROTOCOL_VERSION,
            revision,
            interaction,
            activation_token: None,
        }
    }
    pub fn with_activation_token(mut self, token: Option<String>) -> Self {
        if let Self::Event {
            activation_token, ..
        } = &mut self
        {
            *activation_token = token;
        }
        self
    }
    pub fn open() -> Self {
        Self::Open {
            protocol_version: PROTOCOL_VERSION,
        }
    }
    pub fn close() -> Self {
        Self::Close {
            protocol_version: PROTOCOL_VERSION,
        }
    }
}

/// One bounded, validated JSON line, in either direction.
pub trait Line: Serialize + serde::de::DeserializeOwned {
    /// The longest encoded line, with its newline.
    const LIMIT: usize;
    fn validate(&self) -> Result<(), ProtocolError>;

    fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        self.validate()?;
        crate::lines::encode(self, Self::LIMIT)
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > Self::LIMIT {
            return Err(ProtocolError::FrameTooLarge);
        }
        let Some((b'\n', line)) = bytes.split_last() else {
            return Err(ProtocolError::FrameTooShort);
        };
        let value: Self = (!line.contains(&b'\n'))
            .then(|| serde_json::from_slice(line).ok())
            .flatten()
            .ok_or_else(|| ProtocolError::Json("invalid v5 message".into()))?;
        value.validate()?;
        Ok(value)
    }

    /// The next line, or `None` at the end of the stream.
    fn read(reader: &mut impl std::io::BufRead) -> Result<Option<Self>, ProtocolError> {
        crate::lines::read(reader, Self::LIMIT)?
            .map(|bytes| Self::decode(&bytes))
            .transpose()
    }

    /// [`read`](Self::read). Cancelling it part way loses the start of a line.
    #[cfg(feature = "tokio")]
    fn read_async(
        reader: &mut (impl tokio::io::AsyncBufRead + Unpin + Send),
    ) -> impl Future<Output = Result<Option<Self>, ProtocolError>> + Send {
        async {
            crate::lines::read_async(reader, Self::LIMIT)
                .await?
                .map(|bytes| Self::decode(&bytes))
                .transpose()
        }
    }
}

impl Line for HostMessage {
    const LIMIT: usize = MAX_EVENT_BYTES;
    fn validate(&self) -> Result<(), ProtocolError> {
        let version = match self {
            Self::Event {
                protocol_version, ..
            }
            | Self::Open { protocol_version }
            | Self::Close { protocol_version } => *protocol_version,
        };
        version_check(version)?;
        if let Self::Event {
            activation_token: Some(token),
            ..
        } = self
            && (token.is_empty()
                || token.len() > MAX_ACTIVATION_TOKEN_BYTES
                || token.contains('\0'))
        {
            return Err(ProtocolError::UnexpectedMessage);
        }
        if matches!(self, Self::Event { revision: 0, .. }) {
            return Err(ProtocolError::UnexpectedMessage);
        }
        Ok(())
    }
}

impl Line for Response {
    const LIMIT: usize = MAX_FRAME_BYTES;
    fn validate(&self) -> Result<(), ProtocolError> {
        version_check(self.protocol_version)?;
        if self.revision == 0 {
            return Err(ProtocolError::UnexpectedMessage);
        }
        self.content.validate()
    }
}

fn version_check(version: u16) -> Result<(), ProtocolError> {
    if version == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProtocolError::IncompatibleVersion(version.into()))
    }
}
