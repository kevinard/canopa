//! Shell presentation of Notify's bounded summary. Notify owns all policy and counts.
use super::render::ModuleRender;
use super::view::{IconLabel, IconLabelLayout};
use crate::app::{Message, messages::ModuleRuntimeEvent};
use crate::config::{NotificationsConfig, Style};
use crate::file_events::FileEvents;
use crate::modules::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use crate::modules::{Module, ModuleId, ModuleKind, ModuleState};
use canopa_notify_client::{DoNotDisturbReason, Summary, SummarySubscription, Suppression};
use std::time::Duration;

/// "Until 08:00", "Scheduled until 07:00" or "Until turned off", in local time.
fn dnd_detail(summary: &Summary) -> Option<String> {
    dnd_detail_in(summary, false)
}

/// The DND detail, as a sentence (`Until 08:00`) or inside one
/// (`DND on (until 08:00)`, `inline`).
fn dnd_detail_in(summary: &Summary, inline: bool) -> Option<String> {
    if !summary.do_not_disturb {
        return None;
    }
    let until = summary
        .do_not_disturb_until
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|until| {
            let until = until.with_timezone(&chrono::Local);
            let time = canopa_i18n::format::time(until.time());
            if until.date_naive() == chrono::Local::now().date_naive() {
                time
            } else {
                use chrono::Datelike;
                fl!(
                    "shell-dnd-weekday-time",
                    weekday = canopa_i18n::format::weekday(
                        until.weekday(),
                        canopa_i18n::format::Length::Medium
                    ),
                    time = time
                )
            }
        });
    Some(match (summary.do_not_disturb_reason, until, inline) {
        (Some(DoNotDisturbReason::Schedule), Some(until), false) => {
            fl!("shell-dnd-scheduled-until", time = until)
        }
        (Some(DoNotDisturbReason::Schedule), Some(until), true) => {
            fl!("shell-dnd-scheduled-until-inline", time = until)
        }
        (_, Some(until), false) => fl!("shell-dnd-until", time = until),
        (_, Some(until), true) => fl!("shell-dnd-until-inline", time = until),
        (_, None, false) => fl!("shell-dnd-until-turned-off"),
        (_, None, true) => fl!("shell-dnd-until-turned-off-inline"),
    })
}

fn suppression_detail(summary: &Summary) -> Option<String> {
    match summary.suppression? {
        Suppression::Fullscreen => Some(fl!("shell-notifications-fullscreen")),
        Suppression::ScreenSharing => Some(fl!("shell-notifications-screen-sharing")),
    }
}

pub(super) struct NotificationsModule {
    pub(super) id: ModuleId,
    pub(super) config: NotificationsConfig,
}

impl Module for NotificationsModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::Notifications
    }
    fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
    fn data_source(&self) -> Option<&dyn ModuleDataSourceMapper> {
        Some(self)
    }
}

impl ModuleDataSourceMapper for NotificationsModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::Notifications
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::Notifications(summary) => {
                ModuleInstanceOutcome::Visible(ModuleState::Notifications(*summary))
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

fn summary(state: &ModuleState) -> Option<Summary> {
    if let ModuleState::Notifications(summary) = state {
        Some(*summary)
    } else {
        None
    }
}

struct Presentation {
    icon: &'static str,
    count: String,
    status: &'static str,
    dnd: bool,
    help: String,
}

impl Presentation {
    fn for_state(state: &ModuleState) -> Self {
        match summary(state) {
            Some(summary) => Self {
                icon: if summary.do_not_disturb {
                    "canopa:bell-off"
                } else {
                    "canopa:bell"
                },
                count: canopa_i18n::format::integer(summary.requires_attention as i64),
                status: if summary.do_not_disturb {
                    "dnd"
                } else {
                    "available"
                },
                dnd: summary.do_not_disturb,
                help: {
                    let mut parts = vec![
                        fl!(
                            "shell-notifications-attention",
                            count = summary.requires_attention
                        ),
                        match dnd_detail_in(&summary, true) {
                            Some(detail) => {
                                fl!("shell-notifications-dnd-on-detail", detail = detail)
                            }
                            None => fl!("shell-notifications-dnd-off"),
                        },
                    ];
                    parts.extend(suppression_detail(&summary));
                    parts.push(fl!("shell-notifications-click-help"));
                    parts.join(" · ")
                },
            },
            None => Self {
                icon: "canopa:bell-off",
                count: "?".into(),
                status: "unavailable",
                dnd: false,
                help: fl!("shell-notifications-unavailable-reconnecting"),
            },
        }
    }

    fn values(self) -> Vec<(&'static str, String)> {
        vec![
            ("icon", self.icon.into()),
            ("value", self.count),
            ("state", self.status.into()),
            ("label", self.help),
        ]
    }

    fn label(self) -> String {
        if self.dnd {
            fl!("shell-notifications-count-dnd", count = self.count)
        } else {
            self.count
        }
    }
}

/// The bell with its unread count as a small badge over the trailing corner.
fn badged_icon<'a>(
    icon: String,
    count: Option<String>,
    color: iced::Color,
    style: &Style,
) -> iced::Element<'a, Message> {
    use iced::widget::{container, stack};
    let bell = container(super::view::styled_segment_text(
        icon,
        22,
        color,
        super::view::fallback_resolved_style(style),
    ))
    .center_x(iced::Length::Fill)
    .padding([2, 0]);
    let Some(count) = count else {
        return bell.into();
    };
    let palette = crate::theme::palette();
    let badge = container(
        crate::theme::strong_text(count)
            .size(10)
            .line_height(1.0)
            .color(palette.on_accent),
    )
    .padding([2, 5])
    .style(move |_| {
        container::Style::default()
            .background(palette.accent)
            .border(iced::Border::default().rounded(8))
    });
    stack![
        bell,
        container(badge)
            .width(iced::Length::Fill)
            .padding(iced::Padding {
                left: 26.0,
                ..Default::default()
            })
            .align_x(iced::alignment::Horizontal::Center),
    ]
    .into()
}

impl IconLabel for NotificationsModule {
    fn fallback_view(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> iced::Element<'_, Message> {
        if layout == IconLabelLayout::Collapsed {
            badged_icon(
                self.icon(state),
                summary(state)
                    .filter(|summary| summary.requires_attention > 0)
                    .map(|_| Presentation::for_state(state).count),
                self.color(state),
                style,
            )
        } else {
            super::view::default_icon_label_view(self, state, layout, style)
        }
    }

    fn icon(&self, state: &ModuleState) -> String {
        Presentation::for_state(state).icon.into()
    }
    fn label(&self, state: &ModuleState) -> String {
        Presentation::for_state(state).label()
    }

    fn styled_segments_for_layout(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        let values = Presentation::for_state(state)
            .values()
            .into_iter()
            .map(|(key, value)| (key, std::borrow::Cow::Owned(value)))
            .collect::<Vec<_>>();
        super::view::render_format_segments(
            &self.config.format,
            layout.into(),
            &values,
            None,
            style,
        )
    }
    fn color(&self, state: &ModuleState) -> iced::Color {
        match summary(state) {
            None => crate::theme::palette().warning,
            Some(s) if s.do_not_disturb => crate::theme::palette().muted,
            // The badge carries the count; the bell matches the other marks.
            _ => crate::theme::palette().text,
        }
    }
}

impl ModuleRender for NotificationsModule {
    fn bar_panel_activation(
        &self,
        state: &ModuleState,
        window: iced::window::Id,
    ) -> Option<super::InteractionEvent> {
        summary(state).map(|_| super::InteractionEvent::RightClicked(window))
    }
    fn render_bar_panel_with_style(
        &self,
        state: &ModuleState,
        _: &Style,
        context: super::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, Message>> {
        let summary = summary(state);
        let description = summary.map_or_else(
            || fl!("shell-notifications-unavailable"),
            |s| match (dnd_detail(&s), suppression_detail(&s)) {
                (Some(detail), _) => fl!("shell-notifications-banners-paused", detail = detail),
                (None, Some(suppression)) => suppression,
                (None, None) => fl!("shell-notifications-banners-allowed"),
            },
        );
        Some(super::view::panel_control(
            include_bytes!("../../assets/moon.svg"),
            fl!("shell-notifications-do-not-disturb"),
            description,
            summary.map_or(
                super::view::PanelControlEnd::Status(fl!("shell-status-unavailable")),
                |s| super::view::PanelControlEnd::Toggle(s.do_not_disturb),
            ),
            super::render::PanelModuleContext {
                primary: summary.and(context.primary),
                ..context
            },
        ))
    }

    fn presentation(&self) -> Option<&dyn crate::modules::view::IconLabel> {
        Some(self)
    }

    fn has_content(&self, _state: &ModuleState, _mode: crate::config::FormatMode) -> bool {
        true
    }
    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        Presentation::for_state(state).values()
    }
}

/// One source shared by every notifications module. No detached tasks or event
/// backlog: dropping the Iced subscription closes its socket and its watch.
pub(crate) fn subscription() -> iced::Subscription<Message> {
    iced::Subscription::run(|| {
        iced::futures::stream::unfold(Source::Closed, |source| async move {
            let (source, snapshot) = source.next().await;
            Some((
                Message::Modules(ModuleRuntimeEvent::Notifications(snapshot)),
                source,
            ))
        })
    })
}

enum Source {
    Closed,
    /// Notify is unreachable, which the bar already shows.
    Absent,
    Open(SummarySubscription),
}

impl Source {
    /// The next summary, or `None` once when Notify becomes unreachable.
    async fn next(self) -> (Self, Option<Summary>) {
        let connected = match self {
            Self::Open(mut connection) => match connection.next().await {
                Ok(Some(snapshot)) => return (Self::Open(connection), Some(snapshot)),
                _ => None,
            },
            Self::Closed => connect().await,
            Self::Absent => Some(wait_for_notify().await),
        };
        match connected {
            Some((connection, snapshot)) => (Self::Open(connection), Some(snapshot)),
            None => (Self::Absent, None),
        }
    }
}

async fn connect() -> Option<(SummarySubscription, Summary)> {
    let socket = canopa_notify_client::default_socket().ok()?;
    SummarySubscription::connect(&socket).await.ok()
}

/// Notify creates its socket when it starts. The timer covers a socket that
/// exists before Notify accepts on it, and backs off while nothing changes.
async fn wait_for_notify() -> (SummarySubscription, Summary) {
    const FIRST_RETRY: Duration = Duration::from_secs(1);
    const LAST_RETRY: Duration = Duration::from_secs(60);
    let mut socket = FileEvents::new(canopa_notify_client::default_socket().ok());
    let mut retry = FIRST_RETRY;
    loop {
        retry = match tokio::time::timeout(retry, socket.changed()).await {
            Ok(()) => FIRST_RETRY,
            Err(_) => (retry * 2).min(LAST_RETRY),
        };
        if let Some(connected) = connect().await {
            return connected;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_pending_and_dnd_remain_visible_and_distinguishable() {
        let module = NotificationsModule {
            id: ModuleId::new("notifications"),
            config: NotificationsConfig::default(),
        };
        for state in [ModuleState::Empty, ModuleState::Unavailable] {
            assert!(module.has_content(&state, crate::config::FormatMode::Collapsed));
            assert_eq!(Presentation::for_state(&state).status, "unavailable");
            assert_eq!(module.label(&state), "?");
        }
        let state = ModuleState::Notifications(Summary {
            instance: [1; 16],
            requires_attention: 12,
            do_not_disturb: true,
            ..Default::default()
        });
        assert_eq!(module.label(&state), "12 · DND");
        assert!(
            Presentation::for_state(&state)
                .help
                .contains("12 require attention · DND on (until turned off)")
        );
    }

    #[test]
    fn timer_schedule_and_suppression_details_are_described() {
        let until = chrono::Local::now() + chrono::Duration::minutes(5);
        let timer = Summary {
            do_not_disturb: true,
            do_not_disturb_reason: Some(DoNotDisturbReason::Timer),
            do_not_disturb_until: Some(until.timestamp_millis()),
            ..Default::default()
        };
        let clock = canopa_i18n::format::time(until.time());
        let expected = if until.date_naive() == chrono::Local::now().date_naive() {
            format!("Until {clock}")
        } else {
            use chrono::Datelike;
            format!(
                "Until {} {clock}",
                canopa_i18n::format::weekday(until.weekday(), canopa_i18n::format::Length::Medium)
            )
        };
        assert_eq!(dnd_detail(&timer).unwrap(), expected);
        let schedule = Summary {
            do_not_disturb_reason: Some(DoNotDisturbReason::Schedule),
            ..timer
        };
        assert!(
            dnd_detail(&schedule)
                .unwrap()
                .starts_with("Scheduled until ")
        );
        let sharing = Summary {
            suppression: Some(Suppression::ScreenSharing),
            ..Default::default()
        };
        assert_eq!(dnd_detail(&sharing), None);
        assert!(
            Presentation::for_state(&ModuleState::Notifications(sharing))
                .help
                .contains("Screen sharing: banners are hidden")
        );
    }
}
