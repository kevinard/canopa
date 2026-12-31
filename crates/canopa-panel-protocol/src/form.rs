//! Form panel content: a flat list of native controls, for simple providers.

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FormEvent {
    ButtonActivated {
        element_id: String,
    },
    SelectableListEntryActivated {
        element_id: String,
        entry_id: String,
    },
    SelectableListCustomValueSubmitted {
        element_id: String,
        value: String,
    },
    TextInputChanged {
        element_id: String,
        value: String,
    },
    TextInputSubmitted {
        element_id: String,
        value: String,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FormContent {
    pub elements: Vec<FormElement>,
}

impl FormContent {
    pub fn validate(&self) -> Result<(), InvalidFormContent> {
        let mut ids = std::collections::HashSet::new();
        for element in &self.elements {
            if let Some(id) = element.interactive_id() {
                if id.is_empty() {
                    return Err(InvalidFormContent(
                        "interactive element id must not be empty".into(),
                    ));
                }
                if !ids.insert(id) {
                    return Err(InvalidFormContent(format!(
                        "duplicate form element id {id:?}"
                    )));
                }
            }
            if let FormElement::SelectableList { entries, .. } = element {
                validate_selectable_entries(entries)?;
            }
            validate_element_definition(element)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidFormContent(String);

impl std::fmt::Display for InvalidFormContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidFormContent {}

fn validate_selectable_entries(entries: &[FormEntry]) -> Result<(), InvalidFormContent> {
    let mut ids = std::collections::HashSet::new();
    for entry in entries {
        if entry.id.is_empty() {
            return Err(InvalidFormContent("form entry id must not be empty".into()));
        }
        if entry.label.is_empty() {
            return Err(InvalidFormContent(
                "form entry label must not be empty".into(),
            ));
        }
        if !ids.insert(entry.id.as_str()) {
            return Err(InvalidFormContent(format!(
                "duplicate form entry id {:?}",
                entry.id
            )));
        }
    }
    Ok(())
}

fn validate_element_definition(element: &FormElement) -> Result<(), InvalidFormContent> {
    match element {
        FormElement::Text { .. } | FormElement::SelectableList { .. } => Ok(()),
        FormElement::Button { label, .. } if label.is_empty() => Err(InvalidFormContent(
            "form button label must not be empty".into(),
        )),
        FormElement::TextInput { label, .. } if label.is_empty() => Err(InvalidFormContent(
            "form text input label must not be empty".into(),
        )),
        FormElement::Status { title, message, .. } if title.is_empty() || message.is_empty() => {
            Err(InvalidFormContent(
                "form status title and message must not be empty".into(),
            ))
        }
        FormElement::Button { .. } | FormElement::TextInput { .. } | FormElement::Status { .. } => {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum FormElement {
    Text {
        text: String,
    },
    Button {
        id: String,
        label: String,
    },
    SelectableList {
        id: String,
        entries: Vec<FormEntry>,
        #[serde(default)]
        allow_custom: bool,
    },
    TextInput {
        id: String,
        label: String,
        value: String,
        #[serde(default)]
        secret: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Status {
        title: String,
        message: String,
        severity: FormSeverity,
    },
}

impl FormElement {
    fn interactive_id(&self) -> Option<&str> {
        match self {
            FormElement::Button { id, .. }
            | FormElement::SelectableList { id, .. }
            | FormElement::TextInput { id, .. } => Some(id.as_str()),
            FormElement::Text { .. } | FormElement::Status { .. } => None,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FormEntry {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FormSeverity {
    Info,
    Error,
}
