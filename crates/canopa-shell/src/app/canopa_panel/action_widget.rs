//! Action widgets whose scroll and press state belong to an opaque interaction ID.
use super::*;

pub(super) fn render<'a>(
    id: String,
    label: &str,
    provider: &str,
    focused: bool,
    treatment: canopa_ui::Action,
) -> Element<'a, Message> {
    let label = if matches!(treatment, canopa_ui::Action::Quiet) {
        // A card's secondary action stays in the background until wanted.
        crate::theme::text(label.to_owned())
            .size(crate::theme::label_size())
            .style(canopa_ui::muted)
    } else {
        crate::theme::text(label.to_owned())
    };
    action(id, provider, label.into(), false, focused, treatment)
}

/// A button sharing its row equally with the card's other actions, like the
/// buttons of a notification banner.
pub(super) fn wide<'a>(
    id: String,
    label: &str,
    provider: &str,
    focused: bool,
    treatment: canopa_ui::Action,
) -> Element<'a, Message> {
    use iced::widget::button;
    let primary = matches!(treatment, canopa_ui::Action::Primary);
    let content = button(
        iced::widget::container(
            crate::theme::strong_text(label.to_owned())
                .size(crate::theme::label_size() + 1.0)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_x(Length::Fill),
    )
    .on_press(Message::ExternalPanel(
        ExternalPanelEvent::ButtonActivated {
            provider_name: provider.to_owned(),
            element_id: id.clone(),
        },
    ))
    .padding([8, 10])
    .width(Length::Fill)
    .style(move |theme, status| {
        // The same buttons as on the banner: the main action filled, the
        // others tonal with a hairline edge.
        let colors = canopa_ui::colors(theme);
        let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let mut style = if primary {
            canopa_ui::action_style(theme, status, canopa_ui::Action::Primary, false)
        } else {
            button::Style {
                background: Some(
                    colors
                        .text
                        .scale_alpha(if engaged { 0.20 } else { 0.13 })
                        .into(),
                ),
                text_color: colors.text,
                ..Default::default()
            }
        };
        style.border = if focused {
            iced::Border {
                color: colors.focus,
                width: 2.0,
                radius: 12.0.into(),
            }
        } else {
            iced::Border {
                color: colors.text.scale_alpha(if primary { 0.0 } else { 0.18 }),
                width: if primary { 0.0 } else { 1.0 },
                radius: 12.0.into(),
            }
        };
        style
    });
    crate::surface::identity::identify(id, content)
}

/// A pill-shaped toolbar action: label-sized text on a soft wash.
pub(super) fn chip<'a>(
    id: String,
    label: &str,
    provider: &str,
    focused: bool,
    destructive: bool,
    toggle: Option<bool>,
    primary: bool,
) -> Element<'a, Message> {
    use iced::widget::button;
    let pressed = toggle == Some(true);
    let label = crate::theme::strong_text(label.to_owned())
        .size(crate::theme::label_size())
        .wrapping(iced::widget::text::Wrapping::Word);
    // A view or setting switch shows its state with a small switch.
    let content: Element<'a, Message> = match toggle {
        Some(on) => iced::widget::row![mini_switch(on), label]
            .spacing(6)
            .align_y(iced::Alignment::Center)
            .into(),
        None => label.into(),
    };
    // The main action is the easiest target on its card.
    let content = button(content)
        .padding(if primary { [8, 16] } else { [7, 12] })
        .on_press(Message::ExternalPanel(
            ExternalPanelEvent::ButtonActivated {
                provider_name: provider.to_owned(),
                element_id: id.clone(),
            },
        ))
        .style(move |theme, status| {
            let colors = canopa_ui::colors(theme);
            let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
            // A destructive chip names its consequence in the danger tone at
            // rest, on the same neutral wash as the others, and takes a danger
            // wash under the pointer.
            let (wash, text) = match (destructive, engaged) {
                (true, true) => (colors.danger, colors.danger),
                (true, false) => (colors.text, colors.danger),
                _ => (colors.text, colors.text),
            };
            // The item's main action is filled with the accent.
            if primary && !destructive {
                let fill = colors.accent;
                return button::Style {
                    background: Some(
                        if engaged {
                            fill.scale_alpha(0.86)
                        } else {
                            fill
                        }
                        .into(),
                    ),
                    text_color: colors.on_accent,
                    border: iced::Border {
                        color: colors.focus,
                        width: if focused { 2.0 } else { 0.0 },
                        radius: 14.0.into(),
                    },
                    ..Default::default()
                };
            }
            button::Style {
                background: Some(
                    if pressed && !engaged {
                        crate::theme::accent_surface()
                    } else {
                        wash.scale_alpha(if engaged { 0.18 } else { 0.11 })
                    }
                    .into(),
                ),
                text_color: text,
                border: iced::Border {
                    color: colors.focus,
                    width: if focused { 2.0 } else { 0.0 },
                    radius: 14.0.into(),
                },
                ..Default::default()
            }
        });
    crate::surface::identity::identify(id, content)
}

pub(super) fn mini_switch<'a>(on: bool) -> Element<'a, Message> {
    let knob = container(iced::widget::Space::new().width(8).height(8)).style(move |theme| {
        let colors = canopa_ui::colors(theme);
        container::Style::default()
            .background(if on { colors.on_accent } else { colors.text })
            .border(iced::Border::default().rounded(4))
    });
    container(knob)
        .width(22)
        .height(12)
        .padding(2)
        .align_x(if on {
            canopa_ui::direction::end()
        } else {
            canopa_ui::direction::start()
        })
        .align_y(iced::Alignment::Center)
        .style(move |theme| {
            let colors = canopa_ui::colors(theme);
            container::Style::default()
                .background(if on {
                    colors.accent
                } else {
                    colors.muted.scale_alpha(0.45)
                })
                .border(iced::Border::default().rounded(6))
        })
        .into()
}

/// A message card's round close control, the same one the banners use.
pub(super) fn dismiss<'a>(id: String, provider: &str, focused: bool) -> Element<'a, Message> {
    round(id, crate::theme::CLOSE_ICON, 14.0, provider, focused, false)
}

/// An icon button beside a message card's close control, its label the
/// tooltip. `open` marks the one whose menu shows.
pub(super) fn card_icon<'a>(
    id: String,
    glyph: &'static [u8],
    label: &str,
    provider: &str,
    focused: bool,
    open: bool,
) -> Element<'a, Message> {
    let button = round(id, glyph, 16.0, provider, focused, open);
    if open {
        return button;
    }
    iced::widget::tooltip(
        button,
        crate::theme::text(label.to_owned()).size(crate::theme::label_size()),
        iced::widget::tooltip::Position::Bottom,
    )
    .style(crate::theme::card)
    .padding(6)
    .gap(4)
    .into()
}

const MENU_WIDTH: f32 = 210.0;
const MENU_PADDING: f32 = 6.0;
const MENU_ROW_PADDING: [f32; 2] = [7.0, 10.0];

/// `card` with a menu hanging from its header's icon buttons. The menu covers
/// the card's text and may reach below it: the panel keeps that room, so
/// scrolling never cuts the menu off.
pub(super) fn card_menu<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    item: &canopa_panel_protocol::PanelItem,
    actions: &[&PanelAction],
    card: Element<'a, Message>,
) -> Element<'a, Message> {
    let size = crate::theme::body_size();
    let row_height = (size * 1.3).ceil() + 2.0 * MENU_ROW_PADDING[0];
    // Below the 28 px buttons, which sit inside the card's 12 px padding.
    let top = 12.0 + 28.0 + 6.0;
    let height = top + actions.len() as f32 * row_height + 2.0 * MENU_PADDING;
    let rows = actions.iter().map(|action| {
        let id = snapshot.action_id(
            InteractionTarget::Item {
                id: item.id.clone(),
            },
            action,
        );
        let focused = snapshot.focused_action_id() == Some(id.as_str());
        container(menu_row(id.clone(), action, provider, focused, row_height))
            .id(super::super::canopa_accessibility_bounds::widget_id(
                &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
            ))
            .into()
    });
    let menu = container(iced::widget::column(rows))
        .width(MENU_WIDTH)
        .padding(MENU_PADDING)
        .style(|theme| {
            let colors = canopa_ui::colors(theme);
            container::Style::default()
                .background(colors.surface)
                .border(iced::Border {
                    color: colors.text.scale_alpha(0.24),
                    width: 1.0,
                    radius: 14.0.into(),
                })
                .shadow(iced::Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                    offset: iced::Vector::new(0.0, 8.0),
                    blur_radius: 20.0,
                })
        });
    iced::widget::stack![
        iced::widget::row![card, iced::widget::Space::new().height(height)],
        container(iced::widget::opaque(menu))
            .width(Length::Fill)
            .align_x(canopa_ui::direction::end())
            .padding(iced::Padding {
                top,
                right: 12.0,
                left: 12.0,
                ..Default::default()
            }),
    ]
    .into()
}

/// One choice: its label, and what it leads to at the end of the row.
fn menu_row<'a>(
    id: String,
    action: &PanelAction,
    provider: &str,
    focused: bool,
    height: f32,
) -> Element<'a, Message> {
    use iced::widget::button;
    let size = crate::theme::body_size();
    let text = |text: &str| {
        crate::theme::text(text.to_owned())
            .size(size)
            .wrapping(iced::widget::text::Wrapping::None)
    };
    let content = button(iced::widget::row![
        text(&action.label).width(Length::Fill),
        text(action.detail.as_deref().unwrap_or_default()).style(canopa_ui::muted),
    ])
    .width(Length::Fill)
    .height(height)
    .padding(MENU_ROW_PADDING)
    .on_press(Message::ExternalPanel(
        ExternalPanelEvent::ButtonActivated {
            provider_name: provider.to_owned(),
            element_id: id.clone(),
        },
    ))
    .style(move |theme, status| {
        let colors = canopa_ui::colors(theme);
        let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: engaged.then(|| colors.text.scale_alpha(0.12).into()),
            text_color: colors.text,
            border: iced::Border {
                color: colors.focus,
                width: if focused { 2.0 } else { 0.0 },
                radius: 9.0.into(),
            },
            ..Default::default()
        }
    });
    crate::surface::identity::identify(id, content)
}

fn round<'a>(
    id: String,
    glyph: &'static [u8],
    size: f32,
    provider: &str,
    focused: bool,
    filled: bool,
) -> Element<'a, Message> {
    use iced::widget::button;
    let palette = crate::theme::palette();
    let content = button(
        container(crate::theme::icon(
            glyph,
            size,
            if filled {
                palette.on_accent
            } else {
                palette.text
            },
        ))
        .center(28),
    )
    .padding(0)
    .on_press(Message::ExternalPanel(
        ExternalPanelEvent::ButtonActivated {
            provider_name: provider.to_owned(),
            element_id: id.clone(),
        },
    ))
    .style(move |theme, status| {
        let colors = canopa_ui::colors(theme);
        let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if filled {
                    colors.accent
                } else {
                    colors.text.scale_alpha(if engaged { 0.18 } else { 0.10 })
                }
                .into(),
            ),
            border: iced::Border {
                color: colors.focus,
                width: if focused { 2.0 } else { 0.0 },
                radius: 14.0.into(),
            },
            ..Default::default()
        }
    });
    crate::surface::identity::identify(id, content)
}

pub(super) fn preview<'a>(id: &str, label: &str, provider: &str) -> Element<'a, Message> {
    action(
        id.to_owned(),
        provider,
        // Preserve all sender-controlled context without consuming the panel.
        container(crate::theme::panel_scroll(
            crate::theme::text(fl!("shell-provider-selected", label = label.to_string()))
                .width(Length::Fill),
        ))
        .width(Length::Fill)
        .max_height(54)
        .into(),
        false,
        true,
        canopa_ui::Action::Normal,
    )
}

pub(super) fn link<'a>(
    id: String,
    label: &str,
    style: canopa_panel_protocol::StyledTextStyle,
    provider: &str,
    focused: bool,
) -> Element<'a, Message> {
    let content = styled_body(
        vec![StyledTextRun {
            text: label.into(),
            style: canopa_panel_protocol::StyledTextStyle {
                underline: true,
                ..style
            },
        }],
        true,
    );
    action(
        id,
        provider,
        content,
        true,
        focused,
        canopa_ui::Action::Quiet,
    )
}

fn action<'a>(
    id: String,
    provider: &str,
    content: Element<'a, Message>,
    link: bool,
    focused: bool,
    treatment: canopa_ui::Action,
) -> Element<'a, Message> {
    let content = crate::theme::action(
        content,
        Some(Message::ExternalPanel(
            ExternalPanelEvent::ButtonActivated {
                provider_name: provider.to_owned(),
                element_id: id.clone(),
            },
        )),
        treatment,
        focused,
    )
    .width(if link { Length::Fill } else { Length::Shrink });
    crate::surface::identity::identify(id, content)
}

/// The shell's glyph for a provider action's symbolic icon name, where it has one.
pub(super) fn symbol_glyph(name: &str) -> Option<&'static [u8]> {
    match name.strip_suffix("-symbolic").unwrap_or(name) {
        "preferences-system" | "emblem-system" => {
            Some(include_bytes!("../../../assets/settings.svg"))
        }
        "view-group" => Some(include_bytes!("../../../assets/group.svg")),
        "alarm" => Some(include_bytes!("../../../assets/clock.svg")),
        "media-skip-backward" => Some(crate::surface::media::PREVIOUS),
        "media-playback-start" => Some(crate::surface::media::PLAY),
        "media-playback-pause" => Some(crate::surface::media::PAUSE),
        "media-skip-forward" => Some(crate::surface::media::NEXT),
        "view-refresh" => Some(include_bytes!("../../../assets/refresh.svg")),
        _ => None,
    }
}

/// A view or settings action drawn as a round icon button beside the panel's
/// close button, its label the tooltip. A switch (`toggle`) keeps its label
/// beside the icon, so what it does and whether it is on read at a glance; on,
/// it takes the accent.
pub(super) fn symbol_button<'a>(
    id: String,
    glyph: &'static [u8],
    label: &str,
    provider: &str,
    focused: bool,
    toggle: Option<bool>,
) -> Element<'a, Message> {
    use iced::widget::button;
    let colors = crate::theme::palette();
    let pressed = toggle == Some(true);
    let icon = crate::theme::icon(
        glyph,
        16.0,
        if pressed { colors.accent } else { colors.text },
    );
    let inner: Element<'a, Message> = if toggle.is_some() {
        iced::widget::row![
            icon,
            crate::theme::strong_text(label.to_owned())
                .size(crate::theme::label_size())
                .color(if pressed { colors.accent } else { colors.text })
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center)
        .into()
    } else {
        icon
    };
    let content = button(container(inner).center_y(32).padding(if toggle.is_some() {
        [0, 12]
    } else {
        [0, 8]
    }))
    .padding(0)
    .height(32)
    .on_press(Message::ExternalPanel(
        ExternalPanelEvent::ButtonActivated {
            provider_name: provider.to_owned(),
            element_id: id.clone(),
        },
    ))
    .style(move |theme, status| {
        let colors = canopa_ui::colors(theme);
        let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let wash = if pressed {
            colors.accent.scale_alpha(if engaged { 0.30 } else { 0.20 })
        } else {
            colors.text.scale_alpha(if engaged { 0.16 } else { 0.07 })
        };
        button::Style {
            background: Some(wash.into()),
            text_color: colors.text,
            border: iced::Border {
                color: colors.focus,
                width: if focused { 2.0 } else { 0.0 },
                radius: 16.0.into(),
            },
            ..Default::default()
        }
    });
    let content = iced::widget::tooltip(
        content,
        crate::theme::text(label.to_owned()).size(crate::theme::label_size()),
        iced::widget::tooltip::Position::Bottom,
    )
    .style(crate::theme::card)
    .padding(6)
    .gap(4);
    crate::surface::identity::identify(id, content)
}
