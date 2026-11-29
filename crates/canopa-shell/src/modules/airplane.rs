//! Airplane mode: a Quick settings switch that soft-blocks every radio
//! through rfkill. It reads the network source, which carries the radios, and
//! hides on machines without any.
use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::interaction::ModuleInteractionHandler;
use super::render::ModuleRender;
use super::view::IconLabel;
use super::{InteractionEvent, Module, ModuleId, ModuleKind, ModuleState};
use crate::app::Message;
use crate::config::Style;
use canopa_ui::network_glyphs::Glyph;

/// The radios, and why the last switch was refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AirplaneState {
    pub airplane: canopa_services::rfkill::Airplane,
    pub refusal: Option<String>,
}

pub(super) struct AirplaneModule {
    pub(super) id: ModuleId,
}

fn airplane(state: &ModuleState) -> Option<&AirplaneState> {
    match state {
        ModuleState::Airplane(state) => Some(state),
        _ => None,
    }
}

impl Module for AirplaneModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::AirplaneMode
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

impl ModuleInteractionHandler for AirplaneModule {
    fn on_interaction(&self, event: InteractionEvent) -> Option<Message> {
        matches!(
            event,
            InteractionEvent::Clicked | InteractionEvent::Activated(_)
        )
        .then_some(Message::QuickToggles(
            crate::app::quick_toggles::Event::ToggleAirplane,
        ))
    }
}

impl ModuleDataSourceMapper for AirplaneModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::Network
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::Network(reading) if reading.airplane.radios => {
                ModuleInstanceOutcome::Visible(ModuleState::Airplane(AirplaneState {
                    airplane: reading.airplane,
                    refusal: reading.airplane_refusal.clone(),
                }))
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

impl IconLabel for AirplaneModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        crate::config::ContentRotation::None
    }
    fn icon(&self, _: &ModuleState) -> String {
        "canopa:network/airplane-mode-symbolic".into()
    }
    fn label(&self, state: &ModuleState) -> String {
        on_off(airplane(state).is_some_and(|state| state.airplane.enabled))
    }
}

fn on_off(on: bool) -> String {
    if on {
        fl!("shell-switch-on")
    } else {
        fl!("shell-switch-off")
    }
}

impl ModuleRender for AirplaneModule {
    fn bar_panel_activation(
        &self,
        state: &ModuleState,
        _: iced::window::Id,
    ) -> Option<InteractionEvent> {
        airplane(state).map(|_| InteractionEvent::Clicked)
    }

    fn render_bar_panel_with_style(
        &self,
        state: &ModuleState,
        _: &Style,
        context: super::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, Message>> {
        let state = airplane(state)?;
        let on = state.airplane.enabled;
        // The switch says on or off; a line appears only to say why it did
        // not switch.
        Some(super::view::panel_control(
            crate::theme::network_glyph_source(Glyph::Airplane),
            fl!("shell-network-airplane"),
            state.refusal.clone().unwrap_or_default(),
            super::view::PanelControlEnd::Switch(on),
            context,
        ))
    }

    fn presentation(&self) -> Option<&dyn IconLabel> {
        Some(self)
    }

    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        let on = airplane(state).is_some_and(|state| state.airplane.enabled);
        vec![
            ("icon", self.icon(state)),
            ("value", self.label(state)),
            ("label", fl!("shell-network-airplane")),
            ("state", if on { "on" } else { "off" }.into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::network::NetworkState;
    use canopa_services::rfkill::Airplane;

    fn outcome(airplane: Airplane) -> ModuleInstanceOutcome {
        AirplaneModule {
            id: ModuleId::new("airplane-mode"),
        }
        .map_data_source_state(&ModuleDataSourceState::Network(NetworkState {
            airplane,
            ..Default::default()
        }))
    }

    #[test]
    fn the_tile_hides_without_radios_and_follows_their_blocks() {
        assert_eq!(
            outcome(Airplane::default()),
            ModuleInstanceOutcome::Unavailable
        );
        let on = Airplane {
            enabled: true,
            radios: true,
            ..Default::default()
        };
        assert_eq!(
            outcome(on),
            ModuleInstanceOutcome::Visible(ModuleState::Airplane(AirplaneState {
                airplane: on,
                refusal: None,
            }))
        );
    }
}
