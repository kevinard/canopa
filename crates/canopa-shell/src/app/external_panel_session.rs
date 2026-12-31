use canopa_panel_protocol::v5::FormEvent;

use crate::surface::panel::{ExternalPanelContent, ExternalPanelDocument};

#[derive(Debug, Default)]
pub(super) struct ExternalPanelSessionRuntime {
    pending: Option<PendingExternalPanelSession>,
    active: Option<ActiveExternalPanelSession>,
}

/// A panel waiting for its first content.
#[derive(Debug)]
struct PendingExternalPanelSession {
    session_id: String,
    panel: ExternalPanelPanelIdentity,
    handle: Option<OpenPanel>,
}

/// An open panel, whose owner is told that it closed when this is dropped.
#[derive(Debug)]
struct OpenPanel(crate::external_panel::ExternalPanelSessionHandle);

impl Drop for OpenPanel {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExternalPanelPanelIdentity {
    pub(super) origin_window: iced::window::Id,
    pub(super) origin: crate::surface::panel::PanelOrigin,
    pub(super) provider_name: String,
}

#[derive(Debug, Clone)]
pub(super) enum ExternalPanelSessionEffect {
    OpenPanel {
        origin_window: iced::window::Id,
        origin: crate::surface::panel::PanelOrigin,
        content: crate::surface::panel::ExternalPanelContent,
        anchor: Option<iced::Rectangle>,
    },
    UpdatePanelContent {
        identity: ExternalPanelPanelIdentity,
        content: crate::surface::panel::ExternalPanelContent,
    },
    WatchProviderContent {
        session_id: String,
        provider_name: String,
        handle: crate::external_panel::ExternalPanelSessionHandle,
    },
    SendProviderEvent {
        session_id: String,
        provider_name: String,
        handle: crate::external_panel::ExternalPanelSessionHandle,
        event: Outgoing,
        /// Close the panel once the event is written: the action dismisses it.
        then_close: bool,
    },
    /// Give keyboard focus to a widget, such as an input that just opened.
    FocusWidget(iced::widget::Id),
}

/// A provider event on its way out. Its `Debug` names the event and nothing
/// it carries, such as a typed password.
#[derive(Clone)]
pub(super) struct Outgoing(pub(super) FormEvent);

impl std::fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            FormEvent::ButtonActivated { .. } => "Outgoing(ButtonActivated)",
            FormEvent::SelectableListEntryActivated { .. } => {
                "Outgoing(SelectableListEntryActivated)"
            }
            FormEvent::SelectableListCustomValueSubmitted { .. } => {
                "Outgoing(SelectableListCustomValueSubmitted)"
            }
            FormEvent::TextInputChanged { .. } => "Outgoing(TextInputChanged)",
            FormEvent::TextInputSubmitted { .. } => "Outgoing(TextInputSubmitted)",
        })
    }
}

#[derive(Debug)]
struct ActiveExternalPanelSession {
    session_id: String,
    provider_name: String,
    origin_window: iced::window::Id,
    origin: crate::surface::panel::PanelOrigin,
    anchor: Option<iced::Rectangle>,
    content: crate::surface::panel::ExternalPanelContent,
    handle: Option<OpenPanel>,
    content_after_dismissal: Option<ExternalPanelContent>,
}

impl ActiveExternalPanelSession {
    fn accepts_input(&mut self, id: &str, event: &FormEvent) -> bool {
        let fits = self
            .handle
            .as_ref()
            .is_none_or(|panel| panel.0.input_fits(event));
        self.content.set_input_error(
            id,
            (!fits)
                .then(|| fl!("shell-provider-value-too-long"))
                .as_deref(),
        );
        fits
    }

    fn panel_identity(&self) -> ExternalPanelPanelIdentity {
        ExternalPanelPanelIdentity {
            origin_window: self.origin_window,
            origin: self.origin.clone(),
            provider_name: self.provider_name.clone(),
        }
    }

    fn matches_panel(&self, active_panel: Option<&ExternalPanelPanelIdentity>) -> bool {
        active_panel.is_some_and(|panel| panel == &self.panel_identity())
    }

    fn matches_session(
        &self,
        session_id: &str,
        provider_name: &str,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> bool {
        self.session_id == session_id
            && self.provider_name == provider_name
            && self.matches_panel(active_panel)
    }

    fn open_content_effect(&self) -> ExternalPanelSessionEffect {
        ExternalPanelSessionEffect::OpenPanel {
            origin_window: self.origin_window,
            origin: self.origin.clone(),
            content: self.content.clone(),
            anchor: self.anchor,
        }
    }

    fn watch_effect(&self) -> Option<ExternalPanelSessionEffect> {
        Some(ExternalPanelSessionEffect::WatchProviderContent {
            session_id: self.session_id.clone(),
            provider_name: self.provider_name.clone(),
            handle: self.handle.as_ref()?.0.clone(),
        })
    }

    fn update_content_effect(&self) -> ExternalPanelSessionEffect {
        ExternalPanelSessionEffect::UpdatePanelContent {
            identity: self.panel_identity(),
            content: self.content.clone(),
        }
    }

    /// Show new provider content, keeping keyboard focus and typed text, and
    /// focusing an input that just opened or whose error changed.
    fn replace_content(
        &mut self,
        mut content: ExternalPanelContent,
    ) -> Vec<ExternalPanelSessionEffect> {
        let mut focus = None;
        let previous = self.content.document.canopa();
        self.content_after_dismissal = None;
        if let Some(previous) = previous
            && let Some((item, key)) = previous.rejected_input()
            // Once held, it stays apart from any field until it is dismissed.
            && (previous.input_unavailable(item, key)
                || content
                    .document
                    .canopa()
                    .is_none_or(|next| !next.continues_input(item, key)))
        {
            let mut visible = content.clone();
            if visible.document.canopa().is_none() {
                visible.document = ExternalPanelDocument::Canopa(Box::new(
                    canopa_shell::external_panel::canopa::CanopaSnapshot::local(
                        canopa_panel_protocol::PanelContent::new(previous.content.title.clone()),
                    ),
                ));
            }
            let next = visible.document.canopa_mut().expect("rich content");
            next.retain_unavailable_input(previous, item, key, fl!("shell-wifi-cancel"));
            next.set_submission_error(item, key, fl!("shell-provider-input-unavailable"), true);
            // The held content accounts for these.
            if let Some(next) = content.document.canopa_mut() {
                next.reopened.clear();
            }
            self.content_after_dismissal = Some(content);
            content = visible;
        }
        if let Some(next) = content.document.canopa_mut() {
            if let Some(previous) = previous {
                next.preserve_focus_from(previous);
                next.preserve_drafts_from(previous);
            }
            if let Some((item, key)) = next.input_to_focus(previous) {
                next.focus_input(&item, &key);
                focus = Some(super::canopa_panel::input_widget_id(
                    &self.provider_name,
                    &item,
                    &key,
                ));
            }
        }
        self.content = content;
        let mut effects = vec![self.update_content_effect()];
        effects.extend(focus.map(ExternalPanelSessionEffect::FocusWidget));
        effects
    }
}

impl ExternalPanelSessionRuntime {
    pub(super) fn canopa_focus_action(
        &mut self,
        provider: &str,
        id: &str,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        if let Some(snapshot) = active.content.document.canopa_mut()
            && snapshot.focus_action(id)
        {
            let field = snapshot.focused_input().map(|(item, key)| {
                super::canopa_panel::input_widget_id(&active.provider_name, &item, &key)
            });
            let mut effects = vec![active.update_content_effect()];
            effects.extend(field.map(ExternalPanelSessionEffect::FocusWidget));
            return effects;
        }
        Vec::new()
    }

    pub(super) fn canopa_focus_move(
        &mut self,
        forward: bool,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Option<Vec<ExternalPanelSessionEffect>> {
        let active = self.active.as_mut()?;
        if !active.matches_panel(active_panel) {
            return None;
        }
        let snapshot = active.content.document.canopa_mut()?;
        let was_input = snapshot.focused_input().is_some();
        snapshot.move_focus(forward);
        // The text field takes keyboard focus with its turn in the order,
        // and gives it back when the order moves on.
        let field = match snapshot.focused_input() {
            Some((item, key)) => Some(super::canopa_panel::input_widget_id(
                &active.provider_name,
                &item,
                &key,
            )),
            None => was_input.then(|| iced::widget::Id::new("canopa-no-input")),
        };
        let mut effects = vec![active.update_content_effect()];
        effects.extend(field.map(ExternalPanelSessionEffect::FocusWidget));
        Some(effects)
    }

    pub(super) fn canopa_keyboard_activate(
        &mut self,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Option<Vec<ExternalPanelSessionEffect>> {
        let active = self.active.as_ref()?;
        if !active.matches_panel(active_panel) {
            return None;
        }
        let snapshot = active.content.document.canopa()?;
        // The reveal button is the host's own: it never reaches the provider.
        if let Some(input) = snapshot
            .focused_action_id()
            .and_then(|id| snapshot.reveal_input(id))
        {
            let provider = active.provider_name.clone();
            return Some(self.rich_input_reveal(&provider, &input, active_panel));
        }
        let Some(id) = snapshot.focused_action_id().map(str::to_owned) else {
            return Some(Vec::new());
        };
        let provider = active.provider_name.clone();
        Some(self.button_activated(provider, id, active_panel))
    }

    pub(super) fn begin_open_provider(
        &mut self,
        session_id: String,
        identity: ExternalPanelPanelIdentity,
    ) {
        self.close();
        self.pending = Some(PendingExternalPanelSession {
            session_id,
            panel: identity,
            handle: None,
        });
    }

    /// Hold the panel that [`begin_open_provider`](Self::begin_open_provider)
    /// announced, until its first content comes or it closes.
    pub(super) fn opened(&mut self, handle: crate::external_panel::ExternalPanelSessionHandle) {
        if let Some(pending) = &mut self.pending {
            pending.handle = Some(OpenPanel(handle));
        }
    }

    pub(super) fn pending_matches_panel(&self, identity: &ExternalPanelPanelIdentity) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.panel == *identity)
    }

    /// The provider whose panel is open or opening.
    pub(super) fn provider(&self) -> Option<&str> {
        self.pending_provider()
            .or_else(|| Some(self.active.as_ref()?.provider_name.as_str()))
    }

    /// The provider whose panel is waiting for its first content.
    pub(super) fn pending_provider(&self) -> Option<&str> {
        self.pending
            .as_ref()
            .map(|pending| pending.panel.provider_name.as_str())
    }

    pub(super) fn handshake_completed(
        &mut self,
        session_id: String,
        origin_window: iced::window::Id,
        origin: crate::surface::panel::PanelOrigin,
        provider_name: String,
        anchor: Option<iced::Rectangle>,
        content: crate::surface::panel::ExternalPanelDocument,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(pending) = self.take_pending(&session_id) else {
            return Vec::new();
        };
        let content = crate::surface::panel::ExternalPanelContent::from_provider_document(
            provider_name.clone(),
            content,
        );
        let active = ActiveExternalPanelSession {
            session_id,
            provider_name,
            origin_window,
            origin,
            anchor,
            content,
            handle: pending.handle,
            content_after_dismissal: None,
        };
        let mut effects = vec![active.open_content_effect()];
        effects.extend(active.watch_effect());
        self.active = Some(active);
        effects
    }

    pub(super) fn provider_failed(
        &mut self,
        session_id: String,
        origin_window: iced::window::Id,
        origin: crate::surface::panel::PanelOrigin,
        provider_name: String,
        anchor: Option<iced::Rectangle>,
        message: String,
    ) -> Vec<ExternalPanelSessionEffect> {
        if self.take_pending(&session_id).is_none() {
            return Vec::new();
        }
        self.active = None;
        vec![ExternalPanelSessionEffect::OpenPanel {
            origin_window,
            origin,
            content: crate::surface::panel::ExternalPanelContent::failure(provider_name, message),
            anchor,
        }]
    }

    pub(super) fn provider_content_received(
        &mut self,
        session_id: String,
        provider_name: String,
        content: crate::surface::panel::ExternalPanelDocument,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if !active.matches_session(&session_id, &provider_name, active_panel) {
            return Vec::new();
        }
        let content = crate::surface::panel::ExternalPanelContent::from_provider_document(
            provider_name,
            content,
        );
        let mut effects = active.replace_content(content);
        effects.extend(active.watch_effect());
        effects
    }

    pub(super) fn provider_session_failed(
        &mut self,
        session_id: String,
        provider_name: String,
        message: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let should_replace = self.active.as_ref().is_some_and(|active| {
            active.matches_session(&session_id, &provider_name, active_panel)
        });
        if !should_replace {
            return Vec::new();
        }
        let Some(mut active) = self.active.take() else {
            return Vec::new();
        };
        active.replace_content(crate::surface::panel::ExternalPanelContent::failure(
            provider_name,
            message,
        ))
    }

    #[cfg(test)]
    pub(super) fn replace_content_from_provider_response(
        &mut self,
        provider_name: String,
        content: crate::surface::panel::ExternalPanelDocument,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let content = crate::surface::panel::ExternalPanelContent::from_provider_document(
            provider_name,
            content,
        );
        active.replace_content(content)
    }

    /// Keep what is typed into a rich panel input; nothing reaches the
    /// provider until it is submitted.
    pub(super) fn rich_input_changed(
        &mut self,
        provider_name: &str,
        element_id: &str,
        value: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let kept = active
            .content
            .document
            .canopa_mut()
            .is_some_and(|snapshot| snapshot.set_draft(element_id, value));
        if kept {
            vec![active.update_content_effect()]
        } else {
            Vec::new()
        }
    }

    /// Show or hide the text of a secret input; nothing reaches the provider.
    pub(super) fn rich_input_reveal(
        &mut self,
        provider_name: &str,
        element_id: &str,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let toggled = active
            .content
            .document
            .canopa_mut()
            .is_some_and(|snapshot| snapshot.toggle_reveal(element_id));
        if toggled {
            vec![active.update_content_effect()]
        } else {
            Vec::new()
        }
    }

    /// Escape in a rich panel with an open input invokes its cancel action.
    pub(super) fn canopa_cancel_input(
        &mut self,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Option<Vec<ExternalPanelSessionEffect>> {
        let active = self.active.as_ref()?;
        if !active.matches_panel(active_panel) {
            return None;
        }
        let snapshot = active.content.document.canopa()?;
        // While a field's submission is tried, Escape neither cancels it
        // nor closes the panel under it.
        if snapshot.input_busy() {
            return Some(Vec::new());
        }
        let cancel = snapshot
            .unavailable_input_cancel_id()
            .or_else(|| snapshot.cancel_action_id())?;
        Some(self.button_activated(active.provider_name.clone(), cancel, active_panel))
    }

    pub(super) fn button_activated(
        &mut self,
        provider_name: String,
        element_id: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut().filter(|active| {
            active.provider_name == provider_name && active.matches_panel(active_panel)
        }) else {
            return Vec::new();
        };
        let event_id = element_id;
        if let Some(snapshot) = active.content.document.canopa() {
            if snapshot.unavailable_input_cancel_id().as_deref() == Some(event_id.as_str())
                && let Some(content) = active.content_after_dismissal.take()
            {
                if let Some(snapshot) = active.content.document.canopa_mut() {
                    snapshot.dismiss_unavailable_input();
                }
                return active.replace_content(content);
            }
            // The eye is the host's; an inert Join (text too short, or the
            // row busy trying it) sends nothing, from Enter either.
            if snapshot.reveal_input(&event_id).is_some() || snapshot.action_inert(&event_id) {
                return Vec::new();
            }
            if let Some((item, key)) = snapshot.input_identity(&event_id) {
                let Some(submission) = snapshot.submission(&event_id) else {
                    return Vec::new();
                };
                let sent = match &active.handle {
                    Some(panel) => panel.0.submit_rich_input(&submission),
                    None => return Vec::new(),
                };
                return match sent {
                    Ok(true) => Vec::new(),
                    // The field is gone or takes other text now: keep what
                    // was typed and say so.
                    Ok(false) => {
                        if let Some(snapshot) = active.content.document.canopa_mut() {
                            snapshot.set_submission_error(
                                &item,
                                &key,
                                fl!("shell-provider-input-changed"),
                                false,
                            );
                        }
                        vec![active.update_content_effect()]
                    }
                    Err(error) => {
                        let session_id = active.session_id.clone();
                        self.provider_session_failed(
                            session_id,
                            provider_name,
                            error.to_string(),
                            active_panel,
                        )
                    }
                };
            }
        }
        let dismisses = active
            .content
            .document
            .canopa()
            .is_some_and(|snapshot| snapshot.dismisses(&event_id));
        let mut effects = self.send_provider_event(
            provider_name,
            FormEvent::ButtonActivated {
                element_id: event_id,
            },
            active_panel,
        );
        for effect in &mut effects {
            if let ExternalPanelSessionEffect::SendProviderEvent { then_close, .. } = effect {
                *then_close = dismisses;
            }
        }
        effects
    }

    pub(super) fn list_search_changed(
        &mut self,
        provider_name: String,
        list_id: String,
        query: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        if !active.accepts_input(
            &list_id,
            &FormEvent::SelectableListCustomValueSubmitted {
                element_id: list_id.clone(),
                value: query.clone(),
            },
        ) {
            return vec![active.update_content_effect()];
        }
        active.content = active.content.with_list_search(&list_id, query);
        vec![active.update_content_effect()]
    }

    pub(super) fn list_entry_activated(
        &self,
        provider_name: String,
        list_id: String,
        entry_id: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        self.send_provider_event(
            provider_name,
            FormEvent::SelectableListEntryActivated {
                element_id: list_id,
                entry_id,
            },
            active_panel,
        )
    }

    pub(super) fn list_custom_value_submitted(
        &mut self,
        provider_name: String,
        list_id: String,
        value: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        self.send_input(
            provider_name,
            list_id.clone(),
            FormEvent::SelectableListCustomValueSubmitted {
                element_id: list_id,
                value,
            },
            active_panel,
        )
    }

    pub(super) fn text_input_changed(
        &mut self,
        provider_name: String,
        element_id: String,
        value: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let event = FormEvent::TextInputChanged {
            element_id: element_id.clone(),
            value: value.clone(),
        };
        if !active.accepts_input(&element_id, &event) {
            return vec![active.update_content_effect()];
        }
        active.content = active
            .content
            .with_text_input_value(&element_id, value.clone());
        let mut effects = vec![active.update_content_effect()];
        if let Some(OpenPanel(handle)) = &active.handle {
            effects.push(ExternalPanelSessionEffect::SendProviderEvent {
                session_id: active.session_id.clone(),
                provider_name,
                handle: handle.clone(),
                event: Outgoing(event),
                then_close: false,
            });
        }
        effects
    }

    pub(super) fn text_input_submitted(
        &mut self,
        provider_name: String,
        element_id: String,
        value: String,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        self.send_input(
            provider_name,
            element_id.clone(),
            FormEvent::TextInputSubmitted { element_id, value },
            active_panel,
        )
    }

    fn send_input(
        &mut self,
        provider_name: String,
        element_id: String,
        event: FormEvent,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let accepted = active.accepts_input(&element_id, &event);
        let mut effects = vec![active.update_content_effect()];
        if accepted {
            effects.extend(self.send_provider_event(provider_name, event, active_panel));
        }
        effects
    }

    pub(super) fn close(&mut self) -> bool {
        let had_pending = self.pending.take().is_some();
        let had_active = self.active.take().is_some();
        had_pending || had_active
    }

    #[cfg(test)]
    pub(super) fn active_session_id(&self) -> Option<&str> {
        self.active
            .as_ref()
            .map(|session| session.session_id.as_str())
    }

    #[cfg(test)]
    pub(super) fn pending_session_id_for_test(&self) -> Option<&str> {
        self.pending
            .as_ref()
            .map(|pending| pending.session_id.as_str())
    }

    #[cfg(test)]
    pub(super) fn set_pending_for_test(&mut self, session_id: &str) {
        self.pending = Some(PendingExternalPanelSession {
            session_id: session_id.to_string(),
            panel: ExternalPanelPanelIdentity {
                origin_window: iced::window::Id::unique(),
                origin: crate::surface::panel::PanelOrigin::Bar,
                provider_name: "test".into(),
            },
            handle: None,
        });
    }

    fn take_pending(&mut self, session_id: &str) -> Option<PendingExternalPanelSession> {
        self.pending
            .take_if(|pending| pending.session_id == session_id)
    }

    fn send_provider_event(
        &self,
        provider_name: String,
        event: FormEvent,
        active_panel: Option<&ExternalPanelPanelIdentity>,
    ) -> Vec<ExternalPanelSessionEffect> {
        let Some(active) = self.active.as_ref() else {
            return Vec::new();
        };
        if active.provider_name != provider_name || !active.matches_panel(active_panel) {
            return Vec::new();
        }
        let Some(OpenPanel(handle)) = &active.handle else {
            return Vec::new();
        };
        vec![ExternalPanelSessionEffect::SendProviderEvent {
            session_id: active.session_id.clone(),
            provider_name,
            handle: handle.clone(),
            event: Outgoing(event),
            then_close: false,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external_panel::ExternalPanelSessionHandle;
    use canopa_panel_protocol::v5::{Content, FormContent, HostMessage, Interaction};
    use canopa_shell::panels::{Host, link};

    /// Open the panel that shows `content`; the host is its owner's end.
    fn open_session(
        content: impl Into<Content>,
    ) -> (
        ExternalPanelSessionRuntime,
        ExternalPanelPanelIdentity,
        Host,
    ) {
        let (link, mut host) = link();
        host.publish(content);
        let handle = ExternalPanelSessionHandle::open("session-1".into(), link);
        let document = handle.take_content().unwrap().unwrap();
        let panel = active_panel(iced::window::Id::unique());
        let mut runtime = ExternalPanelSessionRuntime::default();
        runtime.begin_open_provider("session-1".into(), panel.clone());
        runtime.opened(handle);
        runtime.handshake_completed(
            "session-1".into(),
            panel.origin_window,
            panel.origin.clone(),
            "wifi".into(),
            None,
            document,
        );
        (runtime, panel, host)
    }

    fn snapshot(
        runtime: &ExternalPanelSessionRuntime,
    ) -> &canopa_shell::external_panel::canopa::CanopaSnapshot {
        let active = runtime.active.as_ref().unwrap();
        active.content.document.canopa().unwrap()
    }

    fn text_document(text: &str) -> crate::surface::panel::ExternalPanelDocument {
        crate::surface::panel::ExternalPanelDocument::Elements {
            elements: vec![crate::surface::panel::FormElement::Text { text: text.into() }],
        }
    }

    fn selectable_document() -> crate::surface::panel::ExternalPanelDocument {
        crate::surface::panel::ExternalPanelDocument::Elements {
            elements: vec![crate::surface::panel::FormElement::SelectableList {
                id: "networks".into(),
                entries: Vec::new(),
                allow_custom: true,
            }],
        }
    }

    fn text_input_document() -> crate::surface::panel::ExternalPanelDocument {
        crate::surface::panel::ExternalPanelDocument::Elements {
            elements: vec![crate::surface::panel::FormElement::TextInput {
                id: "credential".into(),
                label: "Password".into(),
                value: String::new(),
                secret: true,
                error: None,
            }],
        }
    }

    fn active_panel(origin_window: iced::window::Id) -> ExternalPanelPanelIdentity {
        ExternalPanelPanelIdentity {
            origin_window,
            origin: crate::surface::panel::PanelOrigin::Bar,
            provider_name: "wifi".into(),
        }
    }

    fn complete_handshake(
        runtime: &mut ExternalPanelSessionRuntime,
        origin_window: iced::window::Id,
        document: crate::surface::panel::ExternalPanelDocument,
    ) -> Vec<ExternalPanelSessionEffect> {
        runtime.begin_open_provider("session-1".into(), active_panel(origin_window));
        runtime.handshake_completed(
            "session-1".into(),
            origin_window,
            crate::surface::panel::PanelOrigin::Bar,
            "wifi".into(),
            None,
            document,
        )
    }

    /// A Wi-Fi row with an open password field.
    fn password_content() -> canopa_panel_protocol::PanelContent {
        use canopa_panel_protocol::{
            PanelAction, PanelContent, PanelInput, PanelItem, PanelSection,
        };
        let mut content = PanelContent::new("Wi-Fi");
        content.sections.push(PanelSection {
            id: "nearby".into(),
            title: String::new(),
            icon: None,
            items: vec![PanelItem {
                id: "home".into(),
                title: "Home".into(),
                symbol: Some("network-wireless-signal-good-symbolic".into()),
                input: Some(PanelInput {
                    key: "password".into(),
                    label: "Password for Home".into(),
                    secret: true,
                    max_bytes: 64,
                    cancel: Some("cancel".into()),
                    ..Default::default()
                }),
                actions: vec![
                    PanelAction::new("connect", "Connect").primary(),
                    PanelAction::new("password", "Join"),
                    PanelAction::new("cancel", "Cancel"),
                ],
                ..Default::default()
            }],
            controls: Vec::new(),
        });
        content
    }

    async fn password_row() -> canopa_shell::external_panel::canopa::CanopaSnapshot {
        canopa_shell::external_panel::canopa::CanopaSession::default()
            .prepare(password_content())
            .await
            .unwrap()
    }

    #[test]
    fn an_action_that_dismisses_closes_the_panel_once_sent() {
        use canopa_panel_protocol::{InteractionTarget, PanelAction, PanelContent};
        let mut content = PanelContent::new("Wi-Fi");
        content.actions = vec![
            PanelAction::new("settings", "Network settings").dismisses(),
            PanelAction::new("refresh", "Refresh"),
        ];
        let (mut runtime, panel, _host) = open_session(content.clone());
        for (action, closes) in content.actions.iter().zip([true, false]) {
            let id = snapshot(&runtime).action_id(InteractionTarget::Content, action);
            let effects = runtime.button_activated("wifi".into(), id, Some(&panel));
            let [ExternalPanelSessionEffect::SendProviderEvent { then_close, .. }] =
                effects.as_slice()
            else {
                panic!("the action is sent")
            };
            assert_eq!(*then_close, closes);
        }
    }

    #[tokio::test]
    async fn a_submission_follows_its_field_or_keeps_the_draft_with_feedback() {
        const PASSWORD: &str = "hunter22";
        for gone in [false, true] {
            let mut content = password_content();
            let (mut runtime, panel, mut host) = open_session(content.clone());
            let field = content.sections[0].items[0].input.clone().unwrap();
            let input = snapshot(&runtime).input_id("home", &field);
            runtime.rich_input_changed("wifi", &input, PASSWORD.into(), Some(&panel));

            // The panel changes while the older field is still on screen.
            if gone {
                content.sections[0].items.clear();
            } else {
                content.error = Some("Out of range".into());
            }
            host.publish(content);
            let active = runtime.active.as_ref().unwrap();
            let handle = active.handle.as_ref().unwrap().0.clone();
            let replacement = handle.take_content().unwrap().unwrap();
            let mut effects = runtime.button_activated("wifi".into(), input, Some(&panel));
            effects.extend(runtime.provider_content_received(
                "session-1".into(),
                "wifi".into(),
                replacement,
                Some(&panel),
            ));
            assert!(!format!("{effects:?}{runtime:?}").contains(PASSWORD));
            assert_eq!(host.message().await, Some(HostMessage::open()));
            if !gone {
                let Some(HostMessage::Event {
                    interaction:
                        Interaction::Rich(canopa_panel_protocol::InteractionEvent::Invoke {
                            value: Some(value),
                            ..
                        }),
                    ..
                }) = host.message().await
                else {
                    panic!("the submission is sent")
                };
                assert_eq!(value, PASSWORD);
                continue;
            }
            let shown = snapshot(&runtime);
            assert_eq!(shown.draft("home", "password"), PASSWORD);
            assert!(!shown.can_submit("home", "password"));
            let expected = fl!("shell-provider-input-unavailable");
            assert_eq!(
                shown.input_feedback("home", &field),
                Some((expected.as_str(), true))
            );
            assert!(runtime.canopa_cancel_input(Some(&panel)).is_some());
            assert!(!snapshot(&runtime).contains_input("home", "password"));
            assert!(snapshot(&runtime).draft("home", "password").is_empty());
        }
    }

    #[tokio::test]
    async fn escape_cancels_the_field_and_focus_returns_to_its_row() {
        let mut snapshot = password_row().await;
        snapshot.move_focus(true);
        snapshot.move_focus(true);
        assert_eq!(
            snapshot.focused_input(),
            Some(("home".into(), "password".into())),
            "the field follows its row's main action"
        );
        let origin = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        complete_handshake(
            &mut runtime,
            origin,
            crate::surface::panel::ExternalPanelDocument::Canopa(Box::new(snapshot)),
        );
        let panel = active_panel(origin);
        assert!(runtime.canopa_cancel_input(Some(&panel)).is_some());

        // The provider collapses the row; focus lands on the row itself.
        let mut collapsed = password_row().await;
        collapsed.content.sections[0].items[0].input = None;
        collapsed.content.sections[0].items[0].actions.truncate(1);
        let collapsed = canopa_shell::external_panel::canopa::CanopaSession::default()
            .prepare(collapsed.content)
            .await
            .unwrap();
        let row = collapsed.action_id(
            canopa_panel_protocol::InteractionTarget::Item { id: "home".into() },
            &collapsed.content.sections[0].items[0].actions[0],
        );
        let active = runtime.active.as_mut().unwrap();
        active.replace_content(
            crate::surface::panel::ExternalPanelContent::from_provider_document(
                "wifi",
                crate::surface::panel::ExternalPanelDocument::Canopa(Box::new(collapsed)),
            ),
        );
        let snapshot = runtime
            .active
            .as_ref()
            .unwrap()
            .content
            .document
            .canopa()
            .unwrap();
        assert_eq!(snapshot.focused_action_id(), Some(row.as_str()));
    }

    #[tokio::test]
    async fn a_panel_that_never_showed_content_still_tells_its_owner_it_closed() {
        type End = fn(&mut ExternalPanelSessionRuntime);
        let ends: [End; 2] = [
            |runtime| assert!(runtime.close()),
            |runtime| {
                runtime.provider_failed(
                    "session-1".into(),
                    iced::window::Id::unique(),
                    crate::surface::panel::PanelOrigin::Bar,
                    "wifi".into(),
                    None,
                    "timed out".into(),
                );
            },
        ];
        for end in ends {
            let (link, mut host) = link();
            let mut runtime = ExternalPanelSessionRuntime::default();
            let panel = active_panel(iced::window::Id::unique());
            runtime.begin_open_provider("session-1".into(), panel);
            // The link stays: a module's process goes on without its panel.
            let handle = ExternalPanelSessionHandle::open("session-1".into(), link.clone());
            runtime.opened(handle);
            end(&mut runtime);
            assert_eq!(host.message().await, Some(HostMessage::open()));
            assert_eq!(host.message().await, Some(HostMessage::close()));
        }
    }

    #[tokio::test]
    async fn typed_text_does_not_reach_a_field_opened_since_even_when_frames_are_skipped() {
        let (mut runtime, panel, mut host) = open_session(password_content());
        let handle = runtime.active.as_ref().unwrap().handle.as_ref().unwrap();
        let handle = handle.0.clone();
        let input = |runtime: &ExternalPanelSessionRuntime| {
            let snapshot = snapshot(runtime);
            let item = &snapshot.content.sections[0].items[0];
            let input = item.input.as_ref().unwrap();
            snapshot.input_id(&item.id, input)
        };
        let next = |runtime: &mut ExternalPanelSessionRuntime| {
            let content = handle.take_content().unwrap().unwrap();
            runtime.provider_content_received(
                "session-1".into(),
                "wifi".into(),
                content,
                Some(&panel),
            );
        };
        let id = input(&runtime);
        runtime.rich_input_changed("wifi", &id, "hunter2".into(), Some(&panel));
        // The field stays open: so does the text, whatever was skipped.
        let mut busier = password_content();
        busier.title = "Wi-Fi…".into();
        host.publish(busier);
        host.publish(password_content());
        next(&mut runtime);
        assert_eq!(snapshot(&runtime).draft("home", "password"), "hunter2");
        // It closes and another opens before the shell reads either.
        let earlier = snapshot(&runtime).submission(&input(&runtime)).unwrap();
        host.publish(canopa_panel_protocol::PanelContent::new("Wi-Fi"));
        host.publish(password_content());
        next(&mut runtime);
        assert_eq!(snapshot(&runtime).draft("home", "password"), "");
        assert!(!handle.submit_rich_input(&earlier).unwrap());
    }

    #[tokio::test]
    async fn text_rejected_by_a_closed_field_never_reaches_the_next_one() {
        let (mut runtime, panel, mut host) = open_session(password_content());
        let active = runtime.active.as_ref().unwrap();
        let handle = active.handle.as_ref().unwrap().0.clone();
        let snap = snapshot(&runtime);
        let item = &snap.content.sections[0].items[0];
        let id = snap.input_id(&item.id, item.input.as_ref().unwrap());
        runtime.rich_input_changed("wifi", &id, "hunter2".into(), Some(&panel));
        // Enter crosses a field that closed and opened again.
        host.publish(canopa_panel_protocol::PanelContent::new("Wi-Fi"));
        host.publish(password_content());
        let reopened = handle.take_content().unwrap().unwrap();
        runtime.button_activated("wifi".into(), id, Some(&panel));
        let receive = |runtime: &mut ExternalPanelSessionRuntime, content| {
            runtime.provider_content_received(
                "session-1".into(),
                "wifi".into(),
                content,
                Some(&panel),
            );
        };
        receive(&mut runtime, reopened);
        let held = |runtime: &ExternalPanelSessionRuntime| {
            let shown = snapshot(runtime);
            assert_eq!(shown.draft("home", "password"), "hunter2");
            assert!(shown.input_unavailable("home", "password"));
            assert!(!shown.can_submit("home", "password"));
        };
        held(&runtime);
        let mut refused = password_content();
        refused.sections[0].items[0].input.as_mut().unwrap().error = Some("Try again".into());
        host.publish(refused);
        let update = handle.take_content().unwrap().unwrap();
        receive(&mut runtime, update);
        held(&runtime);
        // Dismissed: the open field shows, without the rejected text.
        assert!(runtime.canopa_cancel_input(Some(&panel)).is_some());
        let shown = snapshot(&runtime);
        assert!(shown.contains_input("home", "password"));
        assert!(!shown.input_unavailable("home", "password"));
        assert_eq!(shown.draft("home", "password"), "");
    }

    #[test]
    fn stale_handshake_is_ignored_without_pending_session() {
        let mut runtime = ExternalPanelSessionRuntime::default();

        let effects = runtime.handshake_completed(
            "session-1".into(),
            iced::window::Id::unique(),
            crate::surface::panel::PanelOrigin::Bar,
            "wifi".into(),
            None,
            text_document("stale"),
        );

        assert!(effects.is_empty());
        assert_eq!(runtime.active_session_id(), None);
    }

    #[test]
    fn handshake_opens_content_and_stores_active_session() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();

        let effects = complete_handshake(&mut runtime, origin_window, text_document("ready"));

        assert_eq!(runtime.active_session_id(), Some("session-1"));
        assert_eq!(effects.len(), 1);
        match &effects[0] {
            ExternalPanelSessionEffect::OpenPanel {
                origin_window: effect_window,
                content,
                ..
            } => {
                assert_eq!(*effect_window, origin_window);
                assert_eq!(content.provider_name, "wifi");
                assert_eq!(
                    content.elements(),
                    vec![crate::surface::panel::FormElement::Text {
                        text: "ready".into(),
                    }]
                );
            }
            other => panic!("expected open panel effect, got {other:?}"),
        }
    }

    #[test]
    fn content_update_requires_session_provider_and_active_panel_identity() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        let _ = complete_handshake(&mut runtime, origin_window, text_document("initial"));
        let current_panel = active_panel(origin_window);

        let stale_session_effects = runtime.provider_content_received(
            "stale-session".into(),
            "wifi".into(),
            text_document("stale"),
            Some(&current_panel),
        );
        let stale_panel_effects = runtime.provider_content_received(
            "session-1".into(),
            "wifi".into(),
            text_document("stale"),
            Some(&active_panel(iced::window::Id::unique())),
        );
        let current_effects = runtime.provider_content_received(
            "session-1".into(),
            "wifi".into(),
            text_document("updated"),
            Some(&current_panel),
        );

        assert!(stale_session_effects.is_empty());
        assert!(stale_panel_effects.is_empty());
        assert_eq!(current_effects.len(), 1);
        match &current_effects[0] {
            ExternalPanelSessionEffect::UpdatePanelContent { content, .. } => {
                assert_eq!(
                    content.elements(),
                    vec![crate::surface::panel::FormElement::Text {
                        text: "updated".into(),
                    }]
                );
            }
            other => panic!("expected content update effect, got {other:?}"),
        }
    }

    #[test]
    fn provider_session_failure_replaces_active_content_with_failure() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        let _ = complete_handshake(&mut runtime, origin_window, text_document("initial"));
        let active_panel = active_panel(origin_window);

        let effects = runtime.provider_session_failed(
            "session-1".into(),
            "wifi".into(),
            "boom".into(),
            Some(&active_panel),
        );

        assert_eq!(runtime.active_session_id(), None);
        assert_eq!(effects.len(), 1);
        match &effects[0] {
            ExternalPanelSessionEffect::UpdatePanelContent { content, .. } => {
                assert!(content.failure_text().contains("boom"));
            }
            other => panic!("expected content update effect, got {other:?}"),
        }
    }

    #[test]
    fn list_search_changed_updates_local_echo() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        let _ = complete_handshake(&mut runtime, origin_window, selectable_document());
        let active_panel = active_panel(origin_window);

        let effects = runtime.list_search_changed(
            "wifi".into(),
            "networks".into(),
            "home".into(),
            Some(&active_panel),
        );

        match &effects[0] {
            ExternalPanelSessionEffect::UpdatePanelContent { content, .. } => {
                assert_eq!(content.list_search("networks"), "home");
                assert_eq!(
                    content.elements(),
                    vec![crate::surface::panel::FormElement::SelectableList {
                        id: "networks".into(),
                        entries: Vec::new(),
                        allow_custom: true,
                    }]
                );
            }
            other => panic!("expected content update effect, got {other:?}"),
        }
    }

    #[test]
    fn text_input_changed_updates_local_echo_before_provider_response() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        let _ = complete_handshake(&mut runtime, origin_window, text_input_document());
        let active_panel = active_panel(origin_window);

        let effects = runtime.text_input_changed(
            "wifi".into(),
            "credential".into(),
            "secret".into(),
            Some(&active_panel),
        );

        assert_eq!(effects.len(), 1);
        match &effects[0] {
            ExternalPanelSessionEffect::UpdatePanelContent { content, .. } => {
                assert_eq!(
                    content.elements(),
                    vec![crate::surface::panel::FormElement::TextInput {
                        id: "credential".into(),
                        label: "Password".into(),
                        value: "secret".into(),
                        secret: true,
                        error: None,
                    }]
                );
            }
            other => panic!("expected content update effect, got {other:?}"),
        }
    }

    #[test]
    fn close_is_idempotent() {
        let origin_window = iced::window::Id::unique();
        let mut runtime = ExternalPanelSessionRuntime::default();
        let _ = complete_handshake(&mut runtime, origin_window, text_document("initial"));

        assert!(runtime.close());
        assert!(!runtime.close());
        assert_eq!(runtime.active_session_id(), None);
    }

    #[test]
    fn oversized_edits_keep_the_last_sendable_value_and_do_not_dispatch() {
        use canopa_panel_protocol::v5;
        let mut elements = text_input_document().elements().to_vec();
        elements.extend_from_slice(selectable_document().elements());
        let (mut runtime, panel, _host) = open_session(FormContent { elements });
        let ids: Vec<_> = runtime
            .active
            .as_ref()
            .unwrap()
            .content
            .elements()
            .iter()
            .filter_map(|element| match element {
                crate::surface::panel::FormElement::TextInput { id, .. }
                | crate::surface::panel::FormElement::SelectableList { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        runtime.text_input_changed(
            "wifi".into(),
            ids[0].clone(),
            "accepted".into(),
            Some(&panel),
        );
        runtime.list_search_changed(
            "wifi".into(),
            ids[1].clone(),
            "accepted".into(),
            Some(&panel),
        );
        let oversized = "\u{1}".repeat(v5::MAX_EVENT_BYTES / 6);
        let mut effects = runtime.text_input_changed(
            "wifi".into(),
            ids[0].clone(),
            oversized.clone(),
            Some(&panel),
        );
        effects.extend(runtime.text_input_submitted(
            "wifi".into(),
            ids[0].clone(),
            oversized.clone(),
            Some(&panel),
        ));
        effects.extend(runtime.list_search_changed(
            "wifi".into(),
            ids[1].clone(),
            oversized.clone(),
            Some(&panel),
        ));
        effects.extend(runtime.list_custom_value_submitted(
            "wifi".into(),
            ids[1].clone(),
            oversized,
            Some(&panel),
        ));
        assert!(
            !effects.iter().any(|effect| matches!(
                effect,
                ExternalPanelSessionEffect::SendProviderEvent { .. }
            )),
            "oversized input must not be dispatched"
        );
        let content = effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                ExternalPanelSessionEffect::UpdatePanelContent { content, .. } => Some(content),
                _ => None,
            })
            .unwrap();
        assert!(
            matches!(&content.elements()[0], crate::surface::panel::FormElement::TextInput { value, .. } if value == "accepted")
        );
        assert_eq!(content.list_search(&ids[1]), "accepted");
        let expected_error = fl!("shell-provider-value-too-long");
        for id in &ids {
            assert_eq!(content.input_error(id), Some(expected_error.as_str()));
        }
        let recovered = runtime.text_input_changed(
            "wifi".into(),
            ids[0].clone(),
            "shorter".into(),
            Some(&panel),
        );
        assert!(
            recovered.iter().any(|effect| matches!(
                effect,
                ExternalPanelSessionEffect::SendProviderEvent { .. }
            ))
        );
        assert!(recovered.iter().any(|effect| matches!(effect, ExternalPanelSessionEffect::UpdatePanelContent { content, .. } if content.input_error(&ids[0]).is_none())));
    }
}
