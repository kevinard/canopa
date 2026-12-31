//! What an external module shows on the bar.
use super::*;

/// The longest text, tooltip or value of a module, in bytes.
pub const MAX_MODULE_TEXT_BYTES: usize = 4096;
/// The longest icon or state name, in bytes.
pub const MAX_MODULE_NAME_BYTES: usize = 64;

/// The bar module's contents. Each update replaces the previous one whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleState {
    /// The `{text}` of the module's format. A module without text, icon and
    /// value takes no room on the bar.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The `{icon}`: a glyph from an icon font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Replaces the configured tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Selects the segment styles configured under this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The `{value}`, for a format that sets it apart from the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl ModuleState {
    fn validate(&self) -> Result<(), ProtocolError> {
        let fits = |value: &Option<String>, limit| {
            value
                .as_ref()
                .is_none_or(|value| !value.is_empty() && value.len() <= limit)
        };
        if self.text.len() <= MAX_MODULE_TEXT_BYTES
            && fits(&self.tooltip, MAX_MODULE_TEXT_BYTES)
            && fits(&self.value, MAX_MODULE_TEXT_BYTES)
            && fits(&self.icon, MAX_MODULE_NAME_BYTES)
            && fits(&self.state, MAX_MODULE_NAME_BYTES)
        {
            Ok(())
        } else {
            Err(ProtocolError::InvalidContent("invalid module state".into()))
        }
    }
}

/// The wire envelope of a [`ModuleState`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleUpdate {
    pub protocol_version: u16,
    pub module: ModuleState,
}

/// One line from an external process: its bar module, or its panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProviderMessage {
    Module(ModuleUpdate),
    Panel(Response),
}

impl ProviderMessage {
    pub fn module(module: ModuleState) -> Self {
        Self::Module(ModuleUpdate {
            protocol_version: PROTOCOL_VERSION,
            module,
        })
    }
}

impl Line for ProviderMessage {
    const LIMIT: usize = MAX_FRAME_BYTES;
    fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Self::Module(update) => {
                version_check(update.protocol_version)?;
                update.module.validate()
            }
            Self::Panel(response) => response.validate(),
        }
    }
}
