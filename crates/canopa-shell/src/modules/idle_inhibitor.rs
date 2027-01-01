//! Presentation and interaction for the shell's shared manual idle inhibitor.
use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::interaction::ModuleInteractionHandler;
use super::render::ModuleRender;
use super::view::{IconLabel, IconLabelLayout};
use super::{InteractionEvent, Module, ModuleId, ModuleKind, ModuleState};
use crate::app::{Message, messages::ModuleRuntimeEvent};
use crate::config::{IdleInhibitorConfig, Style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleInhibitorState {
    Inactive,
    Active,
    Pending,
    Unavailable,
}

impl IdleInhibitorState {
    fn name(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Pending => "pending",
            Self::Unavailable => "unavailable",
        }
    }
    fn value(self) -> String {
        match self {
            Self::Inactive => fl!("shell-switch-off"),
            Self::Active => fl!("shell-switch-on"),
            Self::Pending => "…".into(),
            Self::Unavailable => fl!("shell-status-unavailable"),
        }
    }
    fn help(self) -> String {
        match self {
            Self::Inactive => fl!("shell-idle-help-off"),
            Self::Active => fl!("shell-idle-help-on"),
            Self::Pending => fl!("shell-idle-help-pending"),
            Self::Unavailable => fl!("shell-idle-help-unavailable"),
        }
    }
}

fn status(state: &ModuleState) -> IdleInhibitorState {
    match state {
        ModuleState::IdleInhibitor(state) => *state,
        ModuleState::Unavailable => IdleInhibitorState::Unavailable,
        _ => IdleInhibitorState::Pending,
    }
}

pub(super) struct IdleInhibitorModule {
    pub(super) id: ModuleId,
    pub(super) config: IdleInhibitorConfig,
}

impl Module for IdleInhibitorModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::IdleInhibitor
    }
    fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
    fn data_source(&self) -> Option<&dyn ModuleDataSourceMapper> {
        Some(self)
    }
    fn interaction_handler(&self) -> Option<&dyn ModuleInteractionHandler> {
        Some(self)
    }
}

impl ModuleInteractionHandler for IdleInhibitorModule {
    fn on_interaction(&self, event: InteractionEvent) -> Option<Message> {
        matches!(
            event,
            InteractionEvent::Clicked | InteractionEvent::Activated(_)
        )
        .then_some(Message::Modules(ModuleRuntimeEvent::ToggleIdleInhibitor))
    }
}

impl ModuleDataSourceMapper for IdleInhibitorModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::IdleInhibitor
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::IdleInhibitor(state) => {
                ModuleInstanceOutcome::Visible(ModuleState::IdleInhibitor(*state))
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

impl IconLabel for IdleInhibitorModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        self.config.content_rotation
    }

    fn icon(&self, state: &ModuleState) -> String {
        let status = status(state);
        self.config
            .icons
            .icon_for_state(status.name())
            .unwrap_or(match status {
                IdleInhibitorState::Active => "󰅶",
                IdleInhibitorState::Inactive => "󰾪",
                IdleInhibitorState::Pending => "󰔟",
                IdleInhibitorState::Unavailable => "󰅸",
            })
            .to_owned()
    }
    fn label(&self, state: &ModuleState) -> String {
        status(state).value()
    }
    fn color(&self, state: &ModuleState) -> iced::Color {
        match status(state) {
            IdleInhibitorState::Active => crate::theme::palette().accent,
            IdleInhibitorState::Unavailable => crate::theme::palette().warning,
            _ => crate::theme::palette().text,
        }
    }
    fn styled_segments_for_layout(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        let values = self
            .tooltip_values(state)
            .into_iter()
            .map(|(key, value)| (key, std::borrow::Cow::Owned(value)))
            .collect::<Vec<_>>();
        super::view::render_format_segments(
            &self.config.format,
            layout.into(),
            &values,
            Some(status(state).name()),
            style,
        )
    }
}

impl ModuleRender for IdleInhibitorModule {
    fn bar_panel_activation(
        &self,
        state: &ModuleState,
        _: iced::window::Id,
    ) -> Option<InteractionEvent> {
        (status(state) != IdleInhibitorState::Pending).then_some(InteractionEvent::Clicked)
    }
    fn render_bar_panel_with_style(
        &self,
        state: &ModuleState,
        _: &Style,
        context: super::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, Message>> {
        let state = status(state);
        Some(super::view::panel_control(
            include_bytes!("../../assets/awake.svg"),
            fl!("shell-idle-keep-awake"),
            match state {
                IdleInhibitorState::Active => fl!("shell-idle-paused"),
                IdleInhibitorState::Inactive => fl!("shell-idle-automatic"),
                IdleInhibitorState::Pending => fl!("shell-idle-updating"),
                IdleInhibitorState::Unavailable => fl!("shell-idle-compositor-unavailable"),
            },
            match state {
                IdleInhibitorState::Active => super::view::PanelControlEnd::Toggle(true),
                IdleInhibitorState::Inactive => super::view::PanelControlEnd::Toggle(false),
                IdleInhibitorState::Pending => {
                    super::view::PanelControlEnd::Status(fl!("shell-idle-wait"))
                }
                IdleInhibitorState::Unavailable => {
                    super::view::PanelControlEnd::Status(fl!("shell-action-retry"))
                }
            },
            context,
        ))
    }

    fn presentation(&self) -> Option<&dyn crate::modules::view::IconLabel> {
        Some(self)
    }

    fn has_content(&self, _: &ModuleState, _: crate::config::FormatMode) -> bool {
        true
    }
    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        let status = status(state);
        vec![
            ("icon", self.icon(state)),
            ("value", self.label(state)),
            ("state", status.name().into()),
            ("label", status.help()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_and_keyboard_toggle_and_unavailable_stays_visible() {
        let module = IdleInhibitorModule {
            id: ModuleId::new("awake"),
            config: Default::default(),
        };
        for event in [
            InteractionEvent::Clicked,
            InteractionEvent::Activated(iced::window::Id::unique()),
        ] {
            assert!(matches!(
                module.on_interaction(event),
                Some(Message::Modules(ModuleRuntimeEvent::ToggleIdleInhibitor))
            ));
        }
        assert!(module.on_interaction(InteractionEvent::ScrollUp).is_none());
        assert!(
            module
                .on_interaction(InteractionEvent::RightClicked(iced::window::Id::unique()))
                .is_none()
        );
        assert!(module.has_content(
            &ModuleState::Unavailable,
            crate::config::FormatMode::Collapsed
        ));
        assert!(
            module
                .tooltip_values(&ModuleState::Unavailable)
                .contains(&("state", "unavailable".into()))
        );
        assert_ne!(
            module.icon(&ModuleState::IdleInhibitor(IdleInhibitorState::Active)),
            module.icon(&ModuleState::IdleInhibitor(IdleInhibitorState::Inactive))
        );
    }
}
