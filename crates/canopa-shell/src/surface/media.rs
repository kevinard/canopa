//! The pieces of a media card, shared by Quick settings and the Media panel.
use canopa_services::mpris::Position;
use canopa_shell::media::Player;
use iced::widget::{button, container, image};
use iced::{Border, Element};

use super::slider::Playback;

pub const PREVIOUS: &[u8] = include_bytes!("../../assets/previous.svg");
pub const NEXT: &[u8] = include_bytes!("../../assets/next.svg");
pub const PLAY: &[u8] = include_bytes!("../../assets/play.svg");
pub const PAUSE: &[u8] = include_bytes!("../../assets/pause.svg");
/// The side of a play or pause button; its neighbours are icon buttons.
const MAIN_SIDE: f32 = 40.0;

/// The track's picture, square and rounded, or a note without one.
pub fn artwork<'a, Message: 'a>(
    picture: Option<&image::Handle>,
    side: f32,
) -> Element<'a, Message> {
    let radius = side / 8.0;
    match picture {
        Some(picture) => image(picture.clone())
            .width(side)
            .height(side)
            .content_fit(iced::ContentFit::Cover)
            .border_radius(radius)
            .into(),
        None => {
            let palette = crate::theme::palette();
            container(crate::theme::icon(
                include_bytes!("../../assets/music.svg"),
                side * 0.45,
                palette.muted,
            ))
            .center(side)
            .style(move |_| {
                container::Style::default()
                    .background(palette.text.scale_alpha(0.09))
                    .border(Border::default().rounded(radius))
            })
            .into()
        }
    }
}

/// Play or pause: larger than its neighbours and in the accent.
pub fn main_button<'a, Message: Clone + 'a>(
    glyph: &'static [u8],
    on_press: Option<Message>,
    focused: bool,
) -> Element<'a, Message> {
    let palette = crate::theme::palette();
    button(container(crate::theme::icon(glyph, 20.0, palette.on_accent)).center(MAIN_SIDE))
        .padding(0)
        .width(MAIN_SIDE)
        .height(MAIN_SIDE)
        .on_press_maybe(on_press)
        .style(move |_, status| button::Style {
            background: Some(
                match status {
                    button::Status::Active => palette.accent,
                    button::Status::Hovered => palette.accent.scale_alpha(0.88),
                    button::Status::Pressed => palette.accent.scale_alpha(0.76),
                    button::Status::Disabled => palette.accent.scale_alpha(0.4),
                }
                .into(),
            ),
            border: Border {
                color: palette.text,
                width: if focused { 2.0 } else { 0.0 },
                radius: (MAIN_SIDE / 2.0).into(),
            },
            ..Default::default()
        })
        .into()
}

/// Where `player`'s track is.
pub fn playback(player: &Player) -> Option<Playback> {
    player.position.map(|position| Playback {
        position,
        length_ms: player.length_ms,
    })
}

impl From<&canopa_panel_protocol::PanelPlayback> for Playback {
    fn from(playback: &canopa_panel_protocol::PanelPlayback) -> Self {
        Self {
            position: Position {
                ms: playback.position_ms,
                at_ms: playback.at_ms,
                rate: playback.rate,
            },
            length_ms: playback.length_ms,
        }
    }
}
