use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::render::ModuleRender;
use super::view::{IconLabel, IconLabelLayout};
use super::{Module, ModuleId, ModuleKind, ModuleState};
use crate::app::{Message, messages::ModuleRuntimeEvent};
use crate::config::{MediaConfig, Style};
use crate::surface::{media, slider};
use canopa_shell::media::{Operation, Player, Request, Snapshot};

/// The side of the picture on the Quick settings card.
const ARTWORK_SIDE: f32 = 56.0;

/// Quick settings controls of the player shown.
#[derive(Debug, Clone)]
pub enum Event {
    Request(Request),
    /// Move the track by this many seconds.
    Step(i32),
}

/// The player shown and its picture, once decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaState {
    pub player: Player,
    pub artwork: Option<iced::widget::image::Handle>,
}

impl MediaState {
    /// The request that moves the track shown to `seconds`.
    fn seek(&self, seconds: u16) -> Request {
        Request::Seek {
            player: self.player.id.clone(),
            track: self.player.track.clone(),
            position_ms: u64::from(seconds) * 1000,
        }
    }

    /// The request that moves the track by `seconds` from where it is now.
    pub(crate) fn step(&self, seconds: i32) -> Option<Request> {
        let spec = canopa_shell::media::progress(&self.player)?;
        let now = i32::from(media::playback(&self.player)?.seconds());
        let target = (now + seconds).clamp(0, i32::from(spec.max));
        Some(self.seek(target as u16))
    }
}

pub(super) struct MediaModule {
    pub(super) id: ModuleId,
    pub(super) config: MediaConfig,
}

fn player(state: &ModuleState) -> Option<&Player> {
    if let ModuleState::Media(media) = state {
        Some(&media.player)
    } else {
        None
    }
}

impl Module for MediaModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::Media
    }
    fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
    fn data_source(&self) -> Option<&dyn ModuleDataSourceMapper> {
        Some(self)
    }
}

impl ModuleDataSourceMapper for MediaModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::Media
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            ModuleDataSourceState::Media(snapshot, artwork) => {
                snapshot
                    .current()
                    .map_or(ModuleInstanceOutcome::Empty, |player| {
                        ModuleInstanceOutcome::Visible(ModuleState::Media(Box::new(MediaState {
                            player: player.clone(),
                            artwork: artwork.clone(),
                        })))
                    })
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

impl IconLabel for MediaModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        self.config.content_rotation
    }

    fn icon(&self, state: &ModuleState) -> String {
        if player(state).is_some_and(|p| p.status == "Playing") {
            "▶"
        } else {
            "Ⅱ"
        }
        .into()
    }
    fn label(&self, state: &ModuleState) -> String {
        let label = player(state).map(|p| p.label()).unwrap_or_default();
        if label.chars().count() > 48 {
            format!("{}…", label.chars().take(47).collect::<String>())
        } else {
            label
        }
    }
    fn color(&self, state: &ModuleState) -> iced::Color {
        if player(state).is_some_and(|p| p.status == "Playing") {
            crate::theme::palette().accent
        } else {
            crate::theme::palette().muted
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
        let status = player(state).map(|p| p.status.to_lowercase());
        super::view::render_format_segments(
            &self.config.format,
            layout.into(),
            &values,
            status.as_deref(),
            style,
        )
    }
}

impl ModuleRender for MediaModule {
    fn render_bar_panel_with_style(
        &self,
        state: &ModuleState,
        _: &Style,
        context: super::render::PanelModuleContext,
    ) -> Option<iced::Element<'_, Message>> {
        use canopa_ui::accessibility::{Node, Range, semantic};
        use iced::widget::column;
        let ModuleState::Media(current) = state else {
            return None;
        };
        let player = &current.player;
        let control = |glyph, name: String, operation, key: &str| {
            let press = player.allows(operation).then(|| {
                Message::Media(Event::Request(Request::Control {
                    player: player.id.clone(),
                    track: player.track.clone(),
                    operation,
                }))
            });
            let node = Node::button(name)
                .key(format!("{}/{key}", context.key))
                .disabled(press.is_none())
                .on_click(press.clone());
            let widget = if key == "play" {
                media::main_button(glyph, press, false)
            } else {
                crate::theme::icon_button(glyph, press, false).into()
            };
            semantic(node, widget)
        };
        let (glyph, name, operation) = if player.status == "Playing" {
            (media::PAUSE, fl!("shell-media-pause"), Operation::Pause)
        } else {
            (media::PLAY, fl!("shell-media-play"), Operation::Play)
        };
        // Transport controls keep their order in every language.
        let controls = iced::widget::row![
            control(
                media::PREVIOUS,
                fl!("shell-media-previous"),
                Operation::Previous,
                "previous"
            ),
            control(glyph, name, operation, "play"),
            control(
                media::NEXT,
                fl!("shell-media-next"),
                Operation::Next,
                "next"
            ),
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center);
        let (title, byline) = (player.heading().to_owned(), player.byline().to_owned());
        let names = iced::widget::container(iced::widget::responsive(move |space| {
            let line = |text: &str, size| crate::theme::ellipsize(text, space.width, size);
            let small = crate::theme::label_size() + 1.0;
            let body = crate::theme::body_size();
            iced::widget::container(
                column![crate::theme::strong_text(line(&title, body)).size(body)]
                    .push((!byline.is_empty()).then(|| {
                        crate::theme::text(line(&byline, small))
                            .size(small)
                            .style(canopa_ui::muted)
                    }))
                    .spacing(3)
                    .align_x(canopa_ui::direction::start()),
            )
            .width(iced::Length::Fill)
            .center_y(iced::Length::Fill)
            .align_x(canopa_ui::direction::start())
            .into()
        }))
        .width(iced::Length::Fill)
        .height(ARTWORK_SIDE);
        let heading = semantic(
            Node::button(fl!("shell-media-title"))
                .key(context.key.clone())
                .description(player.label())
                .disabled(context.primary.is_none())
                .focused(context.focused)
                .on_click(context.primary.clone()),
            crate::theme::action(
                canopa_ui::direction::row([
                    media::artwork(current.artwork.as_ref(), ARTWORK_SIDE),
                    names.into(),
                    // Between buttons, a press does not open the panel.
                    iced::widget::opaque(controls),
                    super::view::circled_chevron(),
                ])
                .spacing(10)
                .align_y(iced::Alignment::Center),
                context.primary,
                canopa_ui::Action::Quiet,
                false,
            )
            .padding([8, 6])
            .width(iced::Length::Fill),
        );
        let progress = canopa_shell::media::progress(player).map(|spec| {
            let playback = media::playback(player).expect("a seekable track has a position");
            let node = Node::slider(
                spec.label.clone(),
                Range {
                    value: spec.value.into(),
                    min: 0.0,
                    max: spec.max.into(),
                    step: Some(slider::SEEK_STEP.into()),
                },
            )
            .key(format!("{}/position", context.key))
            .value(canopa_i18n::format::playback_time(spec.value.into()))
            .on_increment(Some(Message::Media(Event::Step(slider::SEEK_STEP.into()))))
            .on_decrement(Some(Message::Media(Event::Step(-i32::from(
                slider::SEEK_STEP,
            )))));
            // A new reading of the track is a new slider: it starts from there.
            let identity = format!(
                "{}/{}/{}/{}",
                player.id.owner, player.track, playback.position.at_ms, playback.position.rate
            );
            let current = current.clone();
            let slider = slider::NumericSlider {
                spec,
                focused: false,
                commit: Box::new(move |seconds| {
                    Some(Message::Media(Event::Request(current.seek(seconds))))
                }),
                grabbed: None,
                playback: Some(playback),
            }
            .identified(identity);
            iced::widget::container(semantic(node, slider)).padding([0, 2])
        });
        Some(column![heading].push(progress).spacing(2).into())
    }

    fn presentation(&self) -> Option<&dyn crate::modules::view::IconLabel> {
        Some(self)
    }

    fn has_content(&self, state: &ModuleState, _: crate::config::FormatMode) -> bool {
        player(state).is_some()
    }
    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        let Some(p) = player(state) else {
            return vec![];
        };
        vec![
            ("icon", self.icon(state)),
            ("value", self.label(state)),
            ("label", p.label()),
            ("title", p.title.clone()),
            ("artist", p.artist.clone()),
            ("player", p.name.clone()),
            ("state", p.status.to_lowercase()),
        ]
    }
}

pub(crate) fn subscription() -> iced::Subscription<Message> {
    iced::Subscription::run(|| {
        iced::stream::channel(
            1,
            |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
                use iced::futures::SinkExt;
                let (tx, mut rx) = tokio::sync::watch::channel(Snapshot::default());
                let work = canopa_shell::media::run(tx);
                tokio::pin!(work);
                // The picture decoded, or being decoded, for this path.
                let mut path = None::<String>;
                let mut artwork = None;
                let mut decoding = None;
                loop {
                    let snapshot = rx.borrow_and_update().clone();
                    if snapshot.artwork != path {
                        path = snapshot.artwork.clone();
                        artwork = None;
                        decoding = path.clone().map(|path| {
                            Box::pin(canopa_shell::external_panel::canopa_images::picture(path))
                        });
                    }
                    let event = ModuleRuntimeEvent::Media(snapshot, artwork.clone());
                    if output.send(Message::Modules(event)).await.is_err() {
                        return;
                    }
                    let picture = async {
                        match &mut decoding {
                            Some(decoding) => decoding.await,
                            None => std::future::pending().await,
                        }
                    };
                    tokio::select! {
                        _ = &mut work => return,
                        change = rx.changed() => if change.is_err() { return; },
                        picture = picture => {
                            artwork = picture;
                            decoding = None;
                        }
                    }
                }
            },
        )
    })
}
