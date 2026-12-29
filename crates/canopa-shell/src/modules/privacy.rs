//! One icon for each kind of recording in progress: screen, camera and
//! microphone. The module takes no room while nothing records.
use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::render::ModuleRender;
use super::view::{IconLabel, IconLabelLayout};
use super::{Module, ModuleId, ModuleKind, ModuleState};
use crate::app::{Message, messages::ModuleRuntimeEvent};
use crate::config::Style;
use canopa_shell::privacy::{Kind, Use, kind_name};

pub(super) struct PrivacyModule {
    pub(super) id: ModuleId,
}

fn uses(state: &ModuleState) -> &[Use] {
    match state {
        ModuleState::Privacy(uses) => uses,
        _ => &[],
    }
}

/// The kinds in use, in their fixed order.
fn kinds(uses: &[Use]) -> Vec<Kind> {
    let mut kinds: Vec<_> = uses.iter().map(|usage| usage.kind).collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Screen => "canopa:screen",
        Kind::Camera => "canopa:camera",
        Kind::Microphone => "canopa:microphone",
    }
}

/// `Camera: Firefox`, one for each kind.
fn descriptions(uses: &[Use]) -> Vec<String> {
    kinds(uses)
        .into_iter()
        .map(|kind| {
            let mut applications: Vec<_> = uses
                .iter()
                .filter(|usage| usage.kind == kind)
                .map(Use::application_name)
                .collect();
            applications.dedup();
            fl!(
                "shell-privacy-used-by",
                kind = kind_name(kind),
                applications = applications.join(", ")
            )
        })
        .collect()
}

impl Module for PrivacyModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::Privacy
    }
    fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
    fn data_source(&self) -> Option<&dyn ModuleDataSourceMapper> {
        Some(self)
    }
}

impl ModuleDataSourceMapper for PrivacyModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::Privacy
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::Privacy(uses) if !uses.is_empty() => {
                ModuleInstanceOutcome::Visible(ModuleState::Privacy(uses.clone()))
            }
            _ => ModuleInstanceOutcome::Empty,
        }
    }
}

impl IconLabel for PrivacyModule {
    fn fallback_view(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> iced::Element<'_, Message> {
        let color = self.color(state);
        let icons = kinds(uses(state)).into_iter().map(|kind| {
            super::view::styled_segment_text(
                icon(kind).to_owned(),
                20,
                color,
                super::view::fallback_resolved_style(style),
            )
        });
        if layout == IconLabelLayout::Collapsed {
            iced::widget::container(iced::widget::column(icons).spacing(10))
                .center_x(iced::Length::Fill)
                .into()
        } else {
            iced::widget::container(iced::widget::row(icons).spacing(8))
                .center_y(iced::Length::Fill)
                .padding([0, 6])
                .into()
        }
    }
    fn icon(&self, state: &ModuleState) -> String {
        kinds(uses(state))
            .first()
            .map_or(String::new(), |kind| icon(*kind).into())
    }
    fn label(&self, state: &ModuleState) -> String {
        descriptions(uses(state)).join(" · ")
    }
    fn color(&self, _: &ModuleState) -> iced::Color {
        crate::theme::palette().warning
    }
}

impl ModuleRender for PrivacyModule {
    fn presentation(&self) -> Option<&dyn IconLabel> {
        Some(self)
    }
    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        vec![("icon", self.icon(state)), ("label", self.label(state))]
    }
}

/// One source shared by every privacy module, which also answers its panel.
pub(crate) fn subscription() -> iced::Subscription<Message> {
    iced::Subscription::run(|| {
        iced::stream::channel(
            1,
            |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                use iced::futures::SinkExt;
                let (sender, mut uses) = tokio::sync::watch::channel(Vec::new());
                let work = canopa_shell::privacy::run(sender);
                tokio::pin!(work);
                loop {
                    let current = uses.borrow_and_update().clone();
                    let event = ModuleRuntimeEvent::Privacy(current);
                    if output.send(Message::Modules(event)).await.is_err() {
                        return;
                    }
                    tokio::select! {
                        () = &mut work => return,
                        Ok(()) = uses.changed() => {}
                    }
                }
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_shows_once_and_names_its_applications() {
        let new = |kind, application: &str| Use {
            kind,
            application: application.into(),
            icon: None,
            target: None,
            since: 0,
            cast: None,
        };
        let module = PrivacyModule {
            id: ModuleId::new("privacy"),
        };
        let shown = |uses| module.map_data_source_state(&ModuleDataSourceState::Privacy(uses));
        assert_eq!(shown(Vec::new()), ModuleInstanceOutcome::Empty);
        let ModuleInstanceOutcome::Visible(state) = shown(vec![
            new(Kind::Microphone, "Firefox"),
            new(Kind::Microphone, "OBS Studio"),
            new(Kind::Camera, "Firefox"),
        ]) else {
            panic!("recordings are shown");
        };
        assert_eq!(kinds(uses(&state)), [Kind::Camera, Kind::Microphone]);
        assert_eq!(
            module.label(&state),
            "Camera: Firefox · Microphone: Firefox, OBS Studio"
        );
    }
}
