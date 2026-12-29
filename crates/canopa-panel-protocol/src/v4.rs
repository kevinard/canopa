//! The existing `canopa-v4` wire contract.

use serde::{Deserialize, Serialize};

mod frame;
pub use frame::Frame;

pub const PROTOCOL_VERSION: u16 = 4;
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const MAX_INTERACTIVE_ELEMENTS: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPanelContent;

impl std::fmt::Display for InvalidPanelContent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("invalid or excessive panel identifiers, actions, or controls")
    }
}

impl std::error::Error for InvalidPanelContent {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderHandshake {
    pub protocol_version: u16,
    pub provider: String,
}

impl ProviderHandshake {
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            provider: provider.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderResponse {
    ReplaceContent {
        protocol_version: u16,
        content: PanelContent,
    },
}

impl ProviderResponse {
    pub fn replace_content(content: PanelContent) -> Self {
        Self::ReplaceContent {
            protocol_version: PROTOCOL_VERSION,
            content,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelContent {
    pub title: String,
    pub sections: Vec<PanelSection>,
    pub actions: Vec<PanelAction>,
    pub error: Option<String>,
    /// The provider is refreshing in the background (a Wi-Fi scan): hosts may
    /// show quiet progress while the content stays usable. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub busy: bool,
}

impl PanelContent {
    /// Validate the same opaque interaction contract in providers and hosts.
    pub fn validate(&self) -> Result<(), InvalidPanelContent> {
        use std::collections::HashSet;
        let mut section_ids = HashSet::new();
        let mut item_ids = HashSet::new();
        let mut count = self.actions.len();
        validate_actions(self.actions.iter())?;
        for section in &self.sections {
            if section.id.is_empty() || !section_ids.insert(&section.id) {
                return Err(InvalidPanelContent);
            }
            if let Some(icon) = &section.icon {
                icon.validate()?;
            }
            let mut controls = HashSet::new();
            for control in &section.controls {
                if control.key.is_empty()
                    || control.label.is_empty()
                    || !control.symbol.as_deref().is_none_or(valid_symbol)
                    || !controls.insert(&control.key)
                {
                    return Err(InvalidPanelContent);
                }
                let mut values = HashSet::new();
                for option in &control.options {
                    if option.label.is_empty() || !values.insert(&option.value) {
                        return Err(InvalidPanelContent);
                    }
                }
                count = count.saturating_add(control.options.len());
            }
            for item in &section.items {
                if item.id.is_empty() || !item_ids.insert(&item.id) {
                    return Err(InvalidPanelContent);
                }
                if let Some(attribution) = &item.attribution {
                    if attribution.label.trim().is_empty() {
                        return Err(InvalidPanelContent);
                    }
                    if let Some(icon) = &attribution.icon {
                        icon.validate()?;
                    }
                }
                for segment in item.rich_body.iter().flat_map(|body| &body.segments) {
                    if let RichBodySegment::Link { uri, .. } = segment
                        && (uri.is_empty() || uri.len() > 2048 || uri.chars().any(char::is_control))
                    {
                        return Err(InvalidPanelContent);
                    }
                }
                let links = item
                    .rich_body
                    .iter()
                    .flat_map(|body| &body.segments)
                    .filter_map(|segment| match segment {
                        RichBodySegment::Link { action, .. } => Some(action),
                        _ => None,
                    });
                count = count
                    .saturating_add(item.actions.len())
                    .saturating_add(links.clone().count());
                let actions = item.actions.iter().chain(links);
                validate_actions(actions.clone())?;
                if let Some(slider) = &item.slider {
                    slider.validate()?;
                    if actions.clone().any(|action| action.key == slider.key) {
                        return Err(InvalidPanelContent);
                    }
                    count = count.saturating_add(1);
                }
                if !item.symbol.as_deref().is_none_or(valid_symbol)
                    || !item.badge.as_deref().is_none_or(valid_symbol)
                {
                    return Err(InvalidPanelContent);
                }
                if let Some(input) = &item.input {
                    input.validate()?;
                    // The field submits with its own key; a button with that key and
                    // no value submits it too. Escape invokes `cancel`, an item action.
                    let cancel_published = input.cancel.as_ref().is_none_or(|cancel| {
                        *cancel != input.key
                            && item
                                .actions
                                .iter()
                                .any(|action| action.key == *cancel && action.value.is_none())
                    });
                    if !cancel_published
                        || item
                            .slider
                            .as_ref()
                            .is_some_and(|slider| slider.key == input.key)
                        || item
                            .actions
                            .iter()
                            .any(|action| action.key == input.key && action.value.is_some())
                    {
                        return Err(InvalidPanelContent);
                    }
                    count = count.saturating_add(1);
                }
            }
        }
        if count > MAX_INTERACTIVE_ELEMENTS || item_ids.len() > 4096 || section_ids.len() > 1024 {
            return Err(InvalidPanelContent);
        }
        Ok(())
    }

    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            sections: Vec::new(),
            actions: Vec::new(),
            error: None,
            busy: false,
        }
    }

    pub fn error(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            sections: Vec::new(),
            actions: Vec::new(),
            error: Some(message.into()),
            busy: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelSection {
    pub id: String,
    pub title: String,
    /// Decorative icon beside the section title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<PanelIcon>,
    pub items: Vec<PanelItem>,
    pub controls: Vec<PanelControl>,
}

/// One card, or one list row when it has a [`symbol`](Self::symbol).
///
/// A list row is drawn compactly: the leading symbol (or progress while
/// [`busy`](Self::busy)), the title with the body as a second line, the
/// trailing [`badge`](Self::badge), then actions that name a `symbol` as icon
/// buttons. Activating the row invokes its `primary` action. Its other actions,
/// and an [`input`](Self::input), sit below it, so a provider expands a row
/// by publishing them. Older hosts ignore these fields and draw a card.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelItem {
    pub id: String,
    pub title: String,
    /// Optional source identity, separate from the message body and its images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<PanelAttribution>,
    pub body: Option<String>,
    pub styled_body: Option<StyledText>,
    pub rich_body: Option<RichBody>,
    pub metadata: Vec<PanelMetadata>,
    pub actions: Vec<PanelAction>,
    /// Optional bounded numeric control. Its values use the item's opaque action key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slider: Option<PanelSlider>,
    /// A symbolic icon name that leads the item and makes it a list row
    /// (`network-wireless-signal-good-symbolic`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// A symbolic icon name at the row's trailing edge, such as a lock for a
    /// secured network. The title and body stay its accessible description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// The item in use (the connected network): hosts may emphasize it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub current: bool,
    /// An operation on the item is in progress: hosts may show progress in
    /// place of the symbol.
    #[serde(default, skip_serializing_if = "is_false")]
    pub busy: bool,
    /// A text field under the item, such as a network's password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<PanelInput>,
    /// The track playing: hosts draw the item as a media card, with its
    /// artwork, its actions that name a symbol as round buttons, and `slider`
    /// as progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback: Option<PanelPlayback>,
}

/// Where a track was at one moment. Hosts move the progress themselves, so
/// providers publish only real changes. With it, the item's slider is the
/// track in whole seconds and sends the position to jump to.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelPlayback {
    /// The artwork, a local file. Hosts bound its decoding and show a
    /// placeholder without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<String>,
    pub position_ms: u64,
    /// When `position_ms` was true, in milliseconds of `CLOCK_MONOTONIC`.
    pub at_ms: u64,
    /// Thousandths of normal speed; 0 while paused.
    pub rate: i32,
    pub length_ms: u64,
}

/// The longest value a [`PanelInput`] may submit, in bytes.
pub const MAX_INPUT_BYTES: u16 = 1024;

/// A one-line text field inside an item. The host keeps what is typed and
/// sends it only on submission, as `Invoke { target: item, action_key: key,
/// value: text }`: Enter in the field, or an item action with the same `key`
/// and no `value`. Providers treat a `secret` value as a credential.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelInput {
    pub key: String,
    /// The placeholder and accessible name, such as "Password for Home".
    pub label: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub secret: bool,
    /// Why the last submission failed; hosts show it with the field and keep focus there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The longest accepted value in bytes, at most [`MAX_INPUT_BYTES`].
    pub max_bytes: u16,
    /// The shortest value worth submitting, in bytes: hosts disable the
    /// submission (Enter and the submit action) until the text is this long.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_bytes: u16,
    /// Why submission is disabled, shown with the field while its text is
    /// not empty and shorter than `min_bytes` ("Password too short").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub too_short: Option<String>,
    /// The key of an item action (without a value) that Escape in the field invokes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
}

impl PanelInput {
    pub fn validate(&self) -> Result<(), InvalidPanelContent> {
        if self.key.is_empty()
            || self.label.trim().is_empty()
            || !(1..=MAX_INPUT_BYTES).contains(&self.max_bytes)
            || self.min_bytes > self.max_bytes
            || self
                .too_short
                .as_ref()
                .is_some_and(|text| text.trim().is_empty())
        {
            return Err(InvalidPanelContent);
        }
        Ok(())
    }

    /// Whether `value` is a submission this field can send.
    pub fn accepts(&self, value: &str) -> bool {
        (usize::from(self.min_bytes)..=usize::from(self.max_bytes)).contains(&value.len())
            && !value.contains('\0')
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelSlider {
    pub key: String,
    pub label: String,
    pub min: u16,
    pub max: u16,
    pub step: u16,
    pub value: u16,
    pub unit: String,
}

impl PanelSlider {
    pub fn validate(&self) -> Result<(), InvalidPanelContent> {
        if self.key.is_empty()
            || self.label.trim().is_empty()
            || self.min >= self.max
            || self.step == 0
            || !(self.max - self.min).is_multiple_of(self.step)
            || !self.accepts(self.value)
        {
            return Err(InvalidPanelContent);
        }
        Ok(())
    }

    pub fn accepts(&self, value: u16) -> bool {
        self.step > 0
            && value >= self.min
            && value <= self.max
            && (value - self.min).is_multiple_of(self.step)
    }

    pub fn parse_value(&self, value: Option<&str>) -> Option<u16> {
        let text = value?;
        let value = text.parse::<u16>().ok()?;
        (self.accepts(value) && value.to_string() == text).then_some(value)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelAttribution {
    /// Also identifies the source when its icon cannot be loaded.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<PanelIcon>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PanelIcon {
    LocalPath {
        path: String,
    },
    Theme {
        names: Vec<String>,
        theme: String,
        scale: u16,
    },
}

impl PanelIcon {
    pub fn validate(&self) -> Result<(), InvalidPanelContent> {
        let valid_name = |value: &str| {
            !value.is_empty()
                && value.len() <= 255
                && !matches!(value, "." | "..")
                && !value
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        };
        let valid = match self {
            Self::LocalPath { path } => {
                path.starts_with('/') && path.len() <= 4096 && !path.contains('\0')
            }
            Self::Theme {
                names,
                theme,
                scale,
            } => {
                (1..=2).contains(&names.len())
                    && names.iter().all(|name| valid_name(name))
                    && valid_name(theme)
                    && theme.is_ascii()
                    && !theme.bytes().any(|c| c.is_ascii_whitespace() || c == b',')
                    && (1..=8).contains(scale)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(InvalidPanelContent)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RichBody {
    pub segments: Vec<RichBodySegment>,
}

impl RichBody {
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RichBodySegment {
    /// A labeled provider action. URI is assistive-technology metadata; activation stays opaque.
    Link {
        uri: String,
        action: PanelAction,
        style: StyledTextStyle,
    },
    Text {
        text: String,
        style: StyledTextStyle,
    },
    Image {
        image: RichBodyImage,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RichBodyImage {
    pub source: RichBodyImageSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RichBodyImageSource {
    LocalPath { path: String },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StyledText {
    pub runs: Vec<StyledTextRun>,
}

impl StyledText {
    pub fn plain(text: impl Into<String>) -> Self {
        let text = text.into();
        if text.is_empty() {
            Self::default()
        } else {
            Self {
                runs: vec![StyledTextRun::plain(text)],
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|run| run.text.is_empty())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StyledTextRun {
    pub text: String,
    pub style: StyledTextStyle,
}

impl StyledTextRun {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: StyledTextStyle::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StyledTextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelMetadata {
    pub key: String,
    pub label: String,
    /// Empty for a presence indicator: hosts may show a marker and expose `label`
    /// through a tooltip and accessibility. Nonempty values remain labeled text.
    pub value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelAction {
    pub key: String,
    pub label: String,
    pub value: Option<String>,
    /// Opt into a native activation token on a v5 host event. Older hosts may
    /// omit it; the opaque action value and frozen v4 invoke event are unchanged.
    #[serde(default, skip_serializing_if = "is_false")]
    pub request_activation_token: bool,
    /// The action removes or discards something; hosts may set it apart.
    /// Older hosts ignore it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub destructive: bool,
    /// For an action that switches a view or setting: whether it is on now.
    /// Hosts may draw it as a pressed toggle. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<bool>,
    /// A view or settings action rather than one on the content (grouping,
    /// settings): hosts may set it apart from the primary actions. Older
    /// hosts ignore it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub secondary: bool,
    /// The item's main action (a notification's first own action): hosts may
    /// fill it. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub primary: bool,
    /// A symbolic icon name (`preferences-system-symbolic`,
    /// `view-group-symbolic`) for a view or settings action: a host that draws
    /// that symbol may show the action as an icon button, with its label as the
    /// tooltip and accessible name. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// The action opens something outside the panel, such as a settings
    /// window: hosts close the panel once they have sent it, and the provider
    /// finishes handling it before it exits. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dismiss: bool,
    /// What choosing the action leads to, such as the time a snooze ends
    /// (`14:30`). Hosts may draw consecutive item actions that carry one as a
    /// menu, with the detail at the end of each row. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !value
}

fn is_zero(value: &u16) -> bool {
    *value == 0
}

impl PanelAction {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            value: None,
            request_activation_token: false,
            destructive: false,
            pressed: None,
            secondary: false,
            primary: false,
            symbol: None,
            dismiss: false,
            detail: None,
        }
    }

    pub fn secondary(mut self) -> Self {
        self.secondary = true;
        self
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub fn symbol(mut self, name: impl Into<String>) -> Self {
        self.symbol = Some(name.into());
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn pressed(mut self, on: bool) -> Self {
        self.pressed = Some(on);
        self
    }

    /// Show what the action leads to ([`Self::detail`]).
    pub fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }

    /// Close the panel once the host sends this action ([`Self::dismiss`]).
    pub fn dismisses(mut self) -> Self {
        self.dismiss = true;
        self
    }

    pub fn with_activation_token(mut self) -> Self {
        self.request_activation_token = true;
        self
    }
}

fn validate_actions<'a>(
    actions: impl IntoIterator<Item = &'a PanelAction>,
) -> Result<(), InvalidPanelContent> {
    let mut keys = std::collections::HashSet::new();
    for action in actions {
        if action.key.is_empty()
            || action.label.is_empty()
            || !action.symbol.as_deref().is_none_or(valid_symbol)
            || action
                .detail
                .as_ref()
                .is_some_and(|text| text.trim().is_empty())
            || !keys.insert((&action.key, &action.value))
        {
            return Err(InvalidPanelContent);
        }
    }
    Ok(())
}

/// A symbolic icon name: letters, digits, `-`, `_` and `.`, never a path.
fn valid_symbol(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// A section setting and its choices. With a single option there is nothing to
/// compare: hosts may draw the label and that option as one line with a button.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelControl {
    pub key: String,
    pub label: String,
    pub value: String,
    pub options: Vec<PanelControlOption>,
    /// A symbolic icon name that leads the label. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelControlOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InteractionEvent {
    Invoke {
        target: InteractionTarget,
        action_key: String,
        value: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum InteractionTarget {
    Content,
    Section { id: String },
    Item { id: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_body_links_carry_opaque_actions_and_share_item_validation() {
        let input = serde_json::json!({
            "title":"Links", "sections":[{"id":"s", "title":"Section", "controls":[], "items":[{
                "id":"i", "title":"Message", "body":null, "styled_body":null, "metadata":[], "actions":[],
                "rich_body":{"segments":[
                    {"kind":"text", "text":"Before ", "style":{"bold":false,"italic":false,"underline":false}},
                    {"kind":"link", "uri":"https://example.org/page", "action":{"key":"opaque", "label":"Read the page", "value":"revision-owned-target"}, "style":{"bold":true,"italic":false,"underline":false}},
                    {"kind":"text", "text":" after", "style":{"bold":false,"italic":false,"underline":false}}
                ]}
            }]}], "actions":[], "error":null
        });
        let mut content: PanelContent = serde_json::from_value(input.clone()).unwrap();
        content.validate().unwrap();
        assert_eq!(serde_json::to_value(&content).unwrap(), input);
        content.sections[0].items[0].actions.push(PanelAction {
            request_activation_token: false,
            key: "opaque".into(),
            label: "Duplicate".into(),
            value: Some("revision-owned-target".into()),
            destructive: false,
            pressed: None,
            secondary: false,
            primary: false,
            symbol: None,
            dismiss: false,
            detail: None,
        });
        assert!(
            content.validate().is_err(),
            "link and item controls must not collide"
        );
    }

    #[test]
    fn action_symbols_serialize_only_when_set_and_must_be_icon_names() {
        let plain = PanelAction::new("settings", "Settings");
        assert!(!serde_json::to_string(&plain).unwrap().contains("symbol"));
        let mut content = PanelContent::error("Panel", "unused");
        content.error = None;
        content
            .actions
            .push(plain.secondary().symbol("preferences-system-symbolic"));
        content.validate().unwrap();
        let encoded = serde_json::to_value(&content).unwrap();
        assert_eq!(
            encoded["actions"][0]["symbol"],
            "preferences-system-symbolic"
        );
        content.actions[0].symbol = Some("../icons/gear".into());
        assert!(
            content.validate().is_err(),
            "a symbol is a name, not a path"
        );
    }

    #[test]
    fn protocol_messages_carry_explicit_version() {
        let message = ProviderResponse::replace_content(PanelContent::error(
            "Example Panel",
            "provider unavailable",
        ));
        let encoded = serde_json::to_string(&message).unwrap();
        assert!(encoded.contains("\"protocol_version\":4"));
        assert!(encoded.contains("provider unavailable"));
    }

    #[test]
    fn panel_items_can_carry_generic_styled_text() {
        let item = PanelItem {
            slider: None,
            id: "1".to_string(),
            attribution: None,
            title: "Inbox".to_string(),
            body: Some("One unread".to_string()),
            styled_body: Some(StyledText {
                runs: vec![StyledTextRun {
                    text: "One".to_string(),
                    style: StyledTextStyle {
                        bold: true,
                        ..StyledTextStyle::default()
                    },
                }],
            }),
            rich_body: None,
            metadata: Vec::new(),
            actions: Vec::new(),
            ..Default::default()
        };

        let encoded = serde_json::to_string(&item).unwrap();
        assert!(encoded.contains("\"styled_body\""));
        assert!(encoded.contains("\"bold\":true"));
    }

    #[test]
    fn panel_items_can_carry_ordered_rich_body_content() {
        let item = PanelItem {
            slider: None,
            id: "1".to_string(),
            attribution: None,
            title: "Report".to_string(),
            body: Some("Open chart".to_string()),
            styled_body: None,
            rich_body: Some(RichBody {
                segments: vec![
                    RichBodySegment::Text {
                        text: "Open ".to_string(),
                        style: StyledTextStyle {
                            bold: true,
                            ..StyledTextStyle::default()
                        },
                    },
                    RichBodySegment::Image {
                        image: RichBodyImage {
                            source: RichBodyImageSource::LocalPath {
                                path: "/tmp/chart.png".to_string(),
                            },
                            alt: Some("chart".to_string()),
                        },
                    },
                ],
            }),
            metadata: Vec::new(),
            actions: Vec::new(),
            ..Default::default()
        };

        let encoded = serde_json::to_string(&item).unwrap();

        assert!(encoded.contains("\"rich_body\""));
        assert!(encoded.contains("\"kind\":\"text\""));
        assert!(encoded.contains("\"bold\":true"));
        assert!(encoded.contains("\"kind\":\"image\""));
        assert!(encoded.contains("\"path\":\"/tmp/chart.png\""));
        assert!(!encoded.contains("<img"));
    }

    #[test]
    fn details_and_control_symbols_are_sent_only_when_set() {
        let plain = serde_json::to_value(PanelAction::new("a", "A")).unwrap();
        assert!(plain.get("detail").is_none());
        let mut content = PanelContent::new("Panel");
        content
            .actions
            .push(PanelAction::new("a", "30 minutes").detail("14:30"));
        content.sections.push(PanelSection {
            id: "s".into(),
            title: String::new(),
            icon: None,
            items: Vec::new(),
            controls: vec![PanelControl {
                key: "fold".into(),
                label: "1 snoozed".into(),
                value: "hidden".into(),
                options: Vec::new(),
                symbol: Some("alarm-symbolic".into()),
            }],
        });
        content.validate().unwrap();
        let value = serde_json::to_value(&content).unwrap();
        assert_eq!(value["actions"][0]["detail"], "14:30");
        assert_eq!(
            serde_json::from_value::<PanelContent>(value).unwrap(),
            content
        );
        content.sections[0].controls[0].symbol = Some("../clock".into());
        assert!(content.validate().is_err(), "a symbol is a name");
        content.sections.clear();
        content.actions[0].detail = Some(" ".into());
        assert!(content.validate().is_err(), "a detail says something");
    }

    #[test]
    fn dismiss_is_sent_only_when_set() {
        let plain = serde_json::to_value(PanelAction::new("a", "A")).unwrap();
        assert!(plain.get("dismiss").is_none());
        let dismissing = PanelAction::new("a", "A").dismisses();
        let value = serde_json::to_value(&dismissing).unwrap();
        assert_eq!(value["dismiss"], true);
        assert_eq!(
            serde_json::from_value::<PanelAction>(value).unwrap(),
            dismissing
        );
    }
}
