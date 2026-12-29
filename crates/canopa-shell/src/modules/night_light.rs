//! Night light: a Quick settings switch for `canopa-night-light`, which makes
//! the displays warmer. It hides while that service is missing or no display
//! can change its colors.
use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::interaction::ModuleInteractionHandler;
use super::render::ModuleRender;
use super::view::{IconLabel, PanelControlEnd};
use super::{InteractionEvent, Module, ModuleId, ModuleKind, ModuleState};
use crate::app::{Message, messages::ModuleRuntimeEvent, quick_toggles};
use crate::config::Style;
use canopa_services::{
    ServiceState,
    night_light::{self, NightLight},
};
use chrono::{Local, TimeZone};

pub(super) struct NightLightModule {
    pub(super) id: ModuleId,
}

fn reading(state: &ModuleState) -> Option<&NightLight> {
    match state {
        ModuleState::NightLight(state) => Some(state),
        _ => None,
    }
}

/// "Until 07:12", "On" or "Off".
fn status(state: &NightLight) -> String {
    if !state.active {
        return fl!("shell-switch-off");
    }
    match state
        .until
        .and_then(|until| Local.timestamp_opt(until, 0).single())
    {
        Some(until) => fl!(
            "shell-night-light-until",
            time = canopa_i18n::format::time(until.time())
        ),
        None => fl!("shell-switch-on"),
    }
}

impl Module for NightLightModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::NightLight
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

impl ModuleInteractionHandler for NightLightModule {
    fn on_interaction(&self, event: InteractionEvent) -> Option<Message> {
        matches!(
            event,
            InteractionEvent::Clicked | InteractionEvent::Activated(_)
        )
        .then_some(Message::QuickToggles(
            quick_toggles::Event::ToggleNightLight,
        ))
    }
}

impl ModuleDataSourceMapper for NightLightModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::NightLight
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::NightLight(state) if state.supported => {
                ModuleInstanceOutcome::Visible(ModuleState::NightLight(*state))
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

impl IconLabel for NightLightModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        crate::config::ContentRotation::None
    }
    fn icon(&self, _: &ModuleState) -> String {
        "canopa:night-light".into()
    }
    fn label(&self, state: &ModuleState) -> String {
        reading(state).map(status).unwrap_or_default()
    }
}

impl ModuleRender for NightLightModule {
    fn bar_panel_activation(
        &self,
        state: &ModuleState,
        _: iced::window::Id,
    ) -> Option<InteractionEvent> {
        reading(state).map(|_| InteractionEvent::Clicked)
    }

    fn render_bar_panel_with_style(
        &self,
        state: &ModuleState,
        _: &Style,
        context: super::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, Message>> {
        let state = reading(state)?;
        let timed = state.active && state.until.is_some();
        Some(super::view::panel_control(
            include_bytes!("../../assets/night-light.svg"),
            fl!("shell-night-light"),
            // The switch says on and off.
            if timed { status(state) } else { String::new() },
            if timed {
                PanelControlEnd::SwitchUntil
            } else {
                PanelControlEnd::Switch(state.active)
            },
            context,
        ))
    }

    fn presentation(&self) -> Option<&dyn IconLabel> {
        Some(self)
    }

    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        let on = reading(state).is_some_and(|state| state.active);
        vec![
            ("icon", self.icon(state)),
            ("value", self.label(state)),
            ("label", fl!("shell-night-light")),
            ("state", if on { "on" } else { "off" }.into()),
        ]
    }
}

struct Watch(zbus::Connection);

impl std::hash::Hash for Watch {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        "night-light".hash(h);
        self.0.unique_name().hash(h);
        self.0.server_guid().hash(h);
    }
}

pub fn subscription(session: zbus::Connection) -> iced::Subscription<Message> {
    use iced::futures::StreamExt;
    iced::Subscription::run_with(Watch(session), |watch| {
        night_light::watch(watch.0.clone()).map(|state| {
            Message::Modules(ModuleRuntimeEvent::NightLight(match state {
                ServiceState::Available(state) => Some(state),
                ServiceState::Unavailable => None,
            }))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tile_hides_without_support_and_says_when_it_ends() {
        let module = NightLightModule {
            id: ModuleId::new("night-light"),
        };
        let shown = |state| {
            module
                .map_data_source_state(&ModuleDataSourceState::NightLight(state))
                .into_module_state()
        };
        assert_eq!(shown(NightLight::default()), ModuleState::Unavailable);
        let mut state = NightLight {
            supported: true,
            ..Default::default()
        };
        assert_eq!(module.label(&shown(state)), "Off");
        state.active = true;
        assert_eq!(module.label(&shown(state)), "On");
        let morning = Local.with_ymd_and_hms(2026, 12, 30, 7, 12, 0).unwrap();
        state.until = Some(morning.timestamp());
        let label = module.label(&shown(state));
        assert!(
            label.starts_with("Until ") && label.contains("7:12"),
            "{label}"
        );
    }
}
