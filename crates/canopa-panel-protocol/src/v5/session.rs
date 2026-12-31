use super::*;

#[derive(Clone, Copy)]
pub enum Update {
    Replace,
    /// The provider guarantees that the form still addresses the same operation.
    /// Only input values/errors may differ; any other difference advances revision.
    PreserveFormEdits,
}

/// One bounded current interaction contract, shared by hosts and providers.
/// Domain revisions, execution, queues and process lifetimes remain caller-owned.
#[derive(Default)]
pub struct Session {
    current: Option<Response>,
}

impl Session {
    pub fn replace(&mut self, content: Content, update: Update) -> Result<Response, ProtocolError> {
        content.validate()?;
        let previous = self.current.as_ref();
        let revision = match previous {
            Some(old)
                if matches!(update, Update::PreserveFormEdits)
                    && compatible_form(&old.content, &content) =>
            {
                old.revision
            }
            _ => previous
                .map_or(0, |old| old.revision)
                .checked_add(1)
                .ok_or(ProtocolError::UnexpectedMessage)?,
        };
        let response = Response {
            protocol_version: PROTOCOL_VERSION,
            revision,
            content,
        };
        // Do not install content that cannot be sent within the wire limit.
        response.encode()?;
        self.current = Some(response.clone());
        Ok(response)
    }

    pub fn observe(&mut self, response: Response) -> Result<(), ProtocolError> {
        response.encode()?;
        self.follow(response)
    }

    /// [`observe`](Self::observe) a response that was decoded or observed
    /// before, and so is known to be valid.
    pub fn follow(&mut self, response: Response) -> Result<(), ProtocolError> {
        if let Some(old) = &self.current
            && (response.revision < old.revision
                || (response.revision == old.revision
                    && !compatible_form(&old.content, &response.content)))
        {
            return Err(ProtocolError::UnexpectedMessage);
        }
        self.current = Some(response);
        Ok(())
    }

    pub fn accepts(&self, message: &HostMessage) -> bool {
        if message.encode().is_err() {
            return false;
        }
        match message {
            HostMessage::Open { .. } | HostMessage::Close { .. } => true,
            HostMessage::Event {
                revision,
                interaction,
                activation_token,
                ..
            } => self.current.as_ref().is_some_and(|current| {
                current.revision == *revision
                    && allows(&current.content, interaction)
                    && (activation_token.is_none()
                        || activation_requested(&current.content, interaction))
            }),
        }
    }

    /// Whether the exact currently advertised action opts into native context.
    pub fn requests_activation(&self, message: &HostMessage) -> bool {
        if message.validate().is_err() {
            return false;
        }
        let HostMessage::Event {
            revision,
            interaction,
            ..
        } = message
        else {
            return false;
        };
        self.current.as_ref().is_some_and(|current| {
            current.revision == *revision
                && allows(&current.content, interaction)
                && activation_requested(&current.content, interaction)
        })
    }
}

fn activation_requested(content: &Content, interaction: &Interaction) -> bool {
    let (
        Content::Rich(content),
        Interaction::Rich(RichEvent::Invoke {
            target,
            action_key,
            value,
        }),
    ) = (content, interaction)
    else {
        return false;
    };
    let matches = |action: &crate::PanelAction| {
        action.request_activation_token && action.key == *action_key && action.value == *value
    };
    match target {
        crate::InteractionTarget::Content => content.actions.iter().any(matches),
        crate::InteractionTarget::Section { .. } => false,
        crate::InteractionTarget::Item { id } => content
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.id == *id)
            .any(|item| {
                item.actions.iter().any(matches)
                || item.rich_body.iter().flat_map(|body| &body.segments).any(|segment|
                    matches!(segment, crate::RichBodySegment::Link { action, .. } if matches(action)))
            }),
    }
}

fn compatible_form(old: &Content, new: &Content) -> bool {
    let (Content::Form(old), Content::Form(new)) = (old, new) else {
        return false;
    };
    old.elements.len() == new.elements.len()
        && old
            .elements
            .iter()
            .zip(&new.elements)
            .all(|(a, b)| match (a, b) {
                (
                    FormElement::TextInput {
                        id: a,
                        label: al,
                        secret: asec,
                        ..
                    },
                    FormElement::TextInput {
                        id: b,
                        label: bl,
                        secret: bsec,
                        ..
                    },
                ) => a == b && al == bl && asec == bsec,
                _ => a == b,
            })
}

fn allows(content: &Content, interaction: &Interaction) -> bool {
    match (content, interaction) {
        (Content::Form(form), Interaction::Form(event)) => {
            form.elements.iter().any(|element| match (element, event) {
                (FormElement::Button { id, .. }, FormEvent::ButtonActivated { element_id }) => {
                    id == element_id
                }
                (
                    FormElement::SelectableList { id, entries, .. },
                    FormEvent::SelectableListEntryActivated {
                        element_id,
                        entry_id,
                    },
                ) => {
                    id == element_id
                        && entries
                            .iter()
                            .any(|entry| entry.id == *entry_id && !entry.disabled)
                }
                (
                    FormElement::SelectableList {
                        id, allow_custom, ..
                    },
                    FormEvent::SelectableListCustomValueSubmitted { element_id, .. },
                ) => id == element_id && *allow_custom,
                (
                    FormElement::TextInput { id, .. },
                    FormEvent::TextInputChanged { element_id, .. }
                    | FormEvent::TextInputSubmitted { element_id, .. },
                ) => id == element_id,
                _ => false,
            })
        }
        (
            Content::Rich(content),
            Interaction::Rich(RichEvent::Invoke {
                target,
                action_key,
                value,
            }),
        ) => {
            let matches =
                |action: &crate::PanelAction| action.key == *action_key && action.value == *value;
            match target {
                crate::InteractionTarget::Content => content.actions.iter().any(matches),
                crate::InteractionTarget::Section { id } => content
                    .sections
                    .iter()
                    .filter(|section| section.id == *id)
                    .flat_map(|section| &section.controls)
                    .any(|control| {
                        control.key == *action_key
                            && control.options.iter().any(|option| {
                                Some(&option.value) == value.as_ref()
                            })
                    }),
                crate::InteractionTarget::Item { id } => content
                    .sections
                    .iter()
                    .flat_map(|section| &section.items)
                    .filter(|item| item.id == *id)
                    .any(|item| {
                        item.actions.iter().any(matches)
                            || item.input.as_ref().is_some_and(|input| {
                                input.key == *action_key
                                    && value.as_deref().is_some_and(|text| input.accepts(text))
                            })
                            || item.slider.as_ref().is_some_and(|slider| {
                                slider.key == *action_key && slider.parse_value(value.as_deref()).is_some()
                            })
                            || item.rich_body.iter().flat_map(|body| &body.segments).any(
                                |segment| matches!(segment, crate::RichBodySegment::Link { action, .. } if matches(action)),
                            )
                    }),
            }
        }
        _ => false,
    }
}
