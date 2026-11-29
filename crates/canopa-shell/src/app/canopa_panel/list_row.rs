//! Compact list rows: items that name a `symbol`, such as Wi-Fi networks.
//!
//! A row is one line about 36 px high: the symbol (or a spinner while
//! `busy`), the title with the body as a second line, the trailing badge, then
//! actions that name a symbol as icon buttons. Clicking the row invokes its
//! `primary` action. Other actions and the input sit below the row, indented
//! under its title: a `pressed` action as a switch row, the rest as quiet
//! text buttons, the input as a field with its error under it.
use super::*;
use canopa_panel_protocol::{PanelInput, PanelItem};
use canopa_ui::network_glyphs::Glyph;
use iced::widget::{button, canvas, column, row};

/// The symbol column: glyph size plus the gap to the title.
const GLYPH: f32 = 18.0;
/// The trailing columns: the badge (a lock), then each icon button.
const BADGE: f32 = 14.0;
const ICON_SLOT: f32 = 28.0;

/// The trailing columns every row of a list reserves, so locks and "⋯" line
/// up down the list whether or not a row has them.
#[derive(Clone, Copy, Default)]
pub(super) struct Columns {
    pub badge: bool,
    pub icons: usize,
}

impl Columns {
    pub(super) fn of<'a>(items: impl IntoIterator<Item = &'a PanelItem>) -> Self {
        items.into_iter().filter(|item| item.symbol.is_some()).fold(
            Self::default(),
            |columns, item| Self {
                badge: columns.badge || item.badge.is_some(),
                icons: columns.icons.max(
                    item.actions
                        .iter()
                        .filter(|action| action.symbol.is_some())
                        .count(),
                ),
            },
        )
    }
}
const GAP: f32 = 10.0;
/// The name and status that fit `room` on one line: the status shortens or
/// goes first, then the name ends in an ellipsis.
pub(super) fn fit_line(
    title: &str,
    status: Option<&str>,
    room: f32,
    title_font: iced::Font,
    size: f32,
) -> (String, Option<String>) {
    let width = |text: &str, font| crate::theme::text_width_in_font(text, size, font);
    let title_width = width(title, title_font);
    if title_width > room {
        return (ellipsize(title, room, |text| width(text, title_font)), None);
    }
    let status = status.and_then(|status| {
        let room = room - title_width;
        let font = crate::theme::font();
        let fitted = ellipsize(status, room, |text| width(text, font));
        // A status cut to its separator says nothing.
        (fitted.trim_start_matches([' ', '·']).chars().count() > 1).then_some(fitted)
    });
    (title.to_owned(), status)
}

/// `text` cut to `room` with an ellipsis, measured by `width`.
fn ellipsize(text: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let mut end = text.len();
    while let Some((cut, _)) = text[..end].char_indices().next_back() {
        end = cut;
        let candidate = format!("{}…", text[..end].trim_end());
        if width(&candidate) <= room {
            return candidate;
        }
    }
    "…".to_owned()
}

/// How an action that does nothing now reads: dimmed.
fn dim(color: iced::Color) -> iced::Color {
    color.scale_alpha(0.4)
}

/// A row's content inset, which dividers share.
pub(super) const ROW_PADDING: f32 = 8.0;

pub(super) fn render<'a>(
    snapshot: &'a CanopaSnapshot,
    provider: &'a str,
    item: &'a PanelItem,
    columns: Columns,
) -> Element<'a, Message> {
    let palette = crate::theme::palette();
    let target = || InteractionTarget::Item {
        id: item.id.clone(),
    };
    let primary = item.actions.iter().find(|action| action.primary);
    let primary_id = primary.map(|action| snapshot.action_id(target(), action));
    let focused = |id: &str| snapshot.focused_action_id() == Some(id);
    // While the panel is held (a network joining), a row reads disabled;
    // the joining row and the one in use keep their state legible.
    let inert = primary_id
        .as_deref()
        .is_some_and(|id| snapshot.action_inert(id));
    let faded = inert && !item.busy && !item.current;
    let tone = move |color: iced::Color| if faded { dim(color) } else { color };

    let leading: Element<'a, Message> = if item.busy {
        spinner(if item.current {
            palette.accent
        } else {
            palette.text
        })
    } else {
        symbol(
            item.symbol.as_deref().unwrap_or_default(),
            GLYPH,
            tone(if item.current {
                palette.accent
            } else {
                palette.text
            }),
        )
    };
    // The network in use reads in medium weight beside its accent glyph.
    let title_font = if item.current {
        iced::Font {
            weight: iced::font::Weight::Medium,
            ..crate::theme::font()
        }
    } else {
        crate::theme::font()
    };
    let size = crate::theme::body_size();
    // One line for every state: the status follows the name, muted
    // ("Home · Connected", "Cafe · Connecting…"), so rows keep one height.
    // A long name never reaches the trailing columns: the status yields
    // first, then the name ends in an ellipsis.
    let status = item.body.as_ref().map(|body| format!(" · {body}"));
    let label = container(iced::widget::responsive(move |space| {
        let (title, status) = fit_line(
            &item.title,
            status.as_deref(),
            space.width,
            title_font,
            size,
        );
        let mut title = crate::theme::text(title)
            .font(title_font)
            .size(size)
            .wrapping(iced::widget::text::Wrapping::None);
        if faded {
            title = title.color(dim(palette.text));
        }
        let mut line = row![title];
        if let Some(status) = status {
            let status = crate::theme::text(status)
                .size(size)
                .wrapping(iced::widget::text::Wrapping::None);
            line = line.push(semantic(
                snapshot,
                provider,
                &SemanticNode::Body(item.id.clone(), None),
                if faded {
                    status.color(dim(palette.muted))
                } else {
                    status.style(canopa_ui::muted)
                },
            ));
        }
        line.into()
    }))
    .width(Length::Fill)
    .height(size * 1.3);
    let mut line = row![leading, label]
        .spacing(GAP)
        .align_y(iced::Alignment::Center);
    if columns.badge {
        line = line.push(match &item.badge {
            Some(badge) => symbol(badge, BADGE, tone(palette.muted)),
            None => iced::widget::Space::new().width(BADGE).into(),
        });
    }
    let icons: Vec<_> = item
        .actions
        .iter()
        .filter(|action| action.symbol.is_some())
        .collect();
    for action in &icons {
        let id = snapshot.action_id(target(), action);
        line = line.push(icon_button(snapshot, provider, action, id));
    }
    for _ in icons.len()..columns.icons {
        line = line.push(iced::widget::Space::new().width(ICON_SLOT));
    }
    let row_focused = primary_id.as_deref().is_some_and(focused);
    let disabled = primary.is_none() || inert;
    let line = button(line)
        .padding([6.0, ROW_PADDING])
        .width(Length::Fill)
        .on_press_maybe(primary_id.clone().filter(|_| !inert).map(|element_id| {
            Message::ExternalPanel(ExternalPanelEvent::ButtonActivated {
                provider_name: provider.to_owned(),
                element_id,
            })
        }))
        .style(move |theme, status| {
            let colors = canopa_ui::colors(theme);
            let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: (engaged && !disabled).then(|| colors.text.scale_alpha(0.07).into()),
                text_color: colors.text,
                border: iced::Border {
                    color: colors.focus,
                    width: if row_focused { 2.0 } else { 0.0 },
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        });
    let line: Element<'a, Message> = match &primary_id {
        Some(id) => container(crate::surface::identity::identify(id.clone(), line))
            .id(super::super::canopa_accessibility_bounds::widget_id(
                &semantic_key(snapshot, provider, &SemanticNode::Action(id.clone())),
            ))
            .into(),
        None => line.into(),
    };

    let mut below = column![].spacing(4);
    let expanded = is_open(item);
    // Notes too long for the status line sit under the row.
    for note in &item.metadata {
        below = below.push(
            crate::theme::text(super::super::canopa_semantics::metadata_label(note))
                .size(crate::theme::label_size())
                .style(canopa_ui::muted),
        );
    }
    if let Some(input) = &item.input {
        below = below.push(input_field(snapshot, provider, item, input));
    }
    let mut buttons = Vec::new();
    for action in item
        .actions
        .iter()
        .filter(|action| !action.primary && action.symbol.is_none())
    {
        let id = snapshot.action_id(target(), action);
        if let Some(on) = action.pressed {
            below = below.push(switch_row(snapshot, provider, action, id, on));
        } else {
            // The input's own submit action is the row's main button.
            let submit = item
                .input
                .as_ref()
                .filter(|input| input.key == action.key && action.value.is_none());
            buttons.push(match submit {
                Some(input) => submit_button(
                    snapshot,
                    provider,
                    action,
                    id,
                    !item.busy && snapshot.can_submit(&item.id, &input.key),
                ),
                None => {
                    let enabled = !snapshot.action_inert(&id);
                    text_button(snapshot, provider, action, id, enabled)
                }
            });
        }
    }
    if !buttons.is_empty() {
        below = below.push(row(buttons).spacing(4).wrap());
    }
    let mut block = column![line];
    if expanded {
        block = block.push(container(below).padding(iced::Padding {
            left: ROW_PADDING + GLYPH + GAP,
            right: ROW_PADDING,
            bottom: 6.0,
            ..Default::default()
        }));
    }
    container(block)
        .id(super::super::canopa_accessibility_bounds::widget_id(
            &semantic_key(snapshot, provider, &SemanticNode::Item(item.id.clone())),
        ))
        .width(Length::Fill)
        .into()
}

/// The quiet hairline between groups of rows.
pub(super) fn divider<'a>() -> Element<'a, Message> {
    iced::widget::rule::horizontal(1)
        .style(|theme| iced::widget::rule::Style {
            color: canopa_ui::colors(theme).text.scale_alpha(0.08),
            radius: 0.into(),
            fill_mode: iced::widget::rule::FillMode::Full,
            snap: true,
        })
        .into()
}

/// Whether a row shows something under it: a field, notes or actions.
pub(super) fn is_open(item: &PanelItem) -> bool {
    item.input.is_some()
        || !item.metadata.is_empty()
        || item
            .actions
            .iter()
            .any(|action| !action.primary && action.symbol.is_none())
}

/// The widget id of an item input, stable across replacements so focus and
/// cursor survive while the same input remains.
pub(in crate::app) fn input_widget_id(provider: &str, item: &str, key: &str) -> iced::widget::Id {
    iced::widget::Id::from(
        serde_json::to_string(&("canopa-input", provider, item, key)).expect("strings serialize"),
    )
}

fn input_field<'a>(
    snapshot: &'a CanopaSnapshot,
    provider: &'a str,
    item: &'a PanelItem,
    input: &'a PanelInput,
) -> Element<'a, Message> {
    let id = snapshot.input_id(&item.id, input);
    let change = (provider.to_owned(), id.clone());
    let revealed = input.secret && snapshot.revealed(&item.id, &input.key);
    let mut field = crate::theme::input(&input.label, snapshot.draft(&item.id, &input.key))
        .id(input_widget_id(provider, &item.id, &input.key))
        .secure(input.secret && !revealed)
        .size(crate::theme::body_size())
        .padding(iced::Padding {
            top: 6.0,
            bottom: 6.0,
            left: 10.0,
            // Room for the reveal button over the field's trailing edge.
            right: if input.secret { ICON_SLOT + 6.0 } else { 10.0 },
        });
    if !snapshot.input_read_only(&item.id, &input.key) {
        field = field
            .on_input(move |value| {
                Message::ExternalPanel(ExternalPanelEvent::RichInputChanged {
                    provider_name: change.0.clone(),
                    element_id: change.1.clone(),
                    value: super::super::messages::Typed(value),
                })
            })
            .on_submit(Message::ExternalPanel(
                ExternalPanelEvent::ButtonActivated {
                    provider_name: provider.to_owned(),
                    element_id: id.clone(),
                },
            ));
    }
    let field: Element<'a, Message> = if input.secret {
        let reveal_focused = snapshot.focused_action_id()
            == Some(snapshot.reveal_focus_id(&item.id, input).as_str());
        let reveal = iced::widget::button(
            container(symbol(
                if revealed {
                    Glyph::Conceal.symbol()
                } else {
                    Glyph::Reveal.symbol()
                },
                16.0,
                crate::theme::palette().muted,
            ))
            .center(ICON_SLOT),
        )
        .padding(0)
        .on_press(Message::ExternalPanel(
            ExternalPanelEvent::RichInputReveal {
                provider_name: provider.to_owned(),
                element_id: id.clone(),
            },
        ))
        .style(move |theme, status| {
            quiet(
                theme,
                reveal_focused,
                matches!(status, button::Status::Hovered | button::Status::Pressed),
            )
        });
        let reveal = container(semantic(
            snapshot,
            provider,
            &SemanticNode::Reveal(item.id.clone(), input.key.clone()),
            reveal,
        ))
        .width(ICON_SLOT)
        .padding([0, 4]);
        iced::widget::stack![
            field,
            container(reveal)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(canopa_ui::direction::end())
                .align_y(iced::Alignment::Center),
        ]
        .into()
    } else {
        field.into()
    };
    let mut field = column![semantic(
        snapshot,
        provider,
        &SemanticNode::Input(item.id.clone(), input.key.clone()),
        field,
    )]
    .spacing(4);
    // A hint or error shows under the field only while there is one, as in
    // Settings; typing hides an error about earlier text. The open row holds
    // the panel's height, so it appearing moves nothing above the row.
    if let Some((feedback, rejected)) = snapshot.input_feedback(&item.id, input) {
        let palette = crate::theme::palette();
        field = field.push(
            crate::theme::text(feedback.to_owned())
                .size(crate::theme::label_size())
                .color(if rejected {
                    palette.danger
                } else {
                    palette.muted
                }),
        );
    }
    field.into()
}

/// A labelled switch under a row.
fn switch_row<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
    id: String,
    on: bool,
) -> Element<'a, Message> {
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let enabled = !snapshot.action_inert(&id);
    let content = row![
        crate::theme::text(action.label.clone())
            .size(crate::theme::label_size() + 1.0)
            .color(if enabled {
                crate::theme::palette().text
            } else {
                dim(crate::theme::palette().text)
            })
            .width(Length::Fill),
        switch_track(on, false, enabled),
    ]
    .align_y(iced::Alignment::Center);
    labelled(
        snapshot,
        provider,
        id.clone(),
        button(content)
            .padding([4, 0])
            .width(Length::Fill)
            .on_press_maybe(enabled.then(|| activate(provider, id)))
            .style(move |theme, _| quiet(theme, focused, false)),
    )
}

/// The submit action of a row's field (Join): filled with the accent, and
/// inert until the text can be submitted.
fn submit_button<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
    id: String,
    enabled: bool,
) -> Element<'a, Message> {
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let label = crate::theme::strong_text(action.label.clone()).size(crate::theme::label_size());
    labelled(
        snapshot,
        provider,
        id.clone(),
        button(label)
            .padding([4, 12])
            .on_press_maybe(enabled.then(|| activate(provider, id)))
            .style(move |theme, status| {
                let mut style =
                    canopa_ui::action_style(theme, status, canopa_ui::Action::Primary, false);
                let colors = canopa_ui::colors(theme);
                if !enabled {
                    style.background = Some(colors.accent.scale_alpha(0.35).into());
                    style.text_color = colors.on_accent.scale_alpha(0.6);
                }
                style.border = iced::Border {
                    color: colors.focus,
                    width: if focused { 2.0 } else { 0.0 },
                    radius: 6.0.into(),
                };
                style
            }),
    )
}

/// A quiet text action under a row: Cancel, Disconnect, Forget, Details.
fn text_button<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
    id: String,
    enabled: bool,
) -> Element<'a, Message> {
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let palette = crate::theme::palette();
    let color = if action.destructive {
        palette.danger
    } else {
        palette.text
    };
    // Disabled reads dimmed, like an inert Join.
    let label = crate::theme::strong_text(action.label.clone())
        .size(crate::theme::label_size())
        .color(if enabled { color } else { dim(color) });
    labelled(
        snapshot,
        provider,
        id.clone(),
        button(label)
            .padding([4, 6])
            .on_press_maybe(enabled.then(|| activate(provider, id)))
            .style(move |theme, status| {
                quiet(
                    theme,
                    focused,
                    matches!(status, button::Status::Hovered | button::Status::Pressed),
                )
            }),
    )
}

/// A trailing icon button, such as "⋯"; its label is the tooltip.
fn icon_button<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
    id: String,
) -> Element<'a, Message> {
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let enabled = !snapshot.action_inert(&id);
    let color = crate::theme::palette().text;
    let content = button(
        container(symbol(
            action.symbol.as_deref().unwrap_or_default(),
            GLYPH,
            if enabled { color } else { dim(color) },
        ))
        .center(ICON_SLOT),
    )
    .padding(0)
    .on_press_maybe(enabled.then(|| activate(provider, id.clone())))
    .style(move |theme, status| {
        quiet(
            theme,
            focused,
            matches!(status, button::Status::Hovered | button::Status::Pressed),
        )
    });
    labelled(
        snapshot,
        provider,
        id,
        iced::widget::tooltip(
            content,
            crate::theme::text(action.label.clone()).size(crate::theme::label_size()),
            iced::widget::tooltip::Position::Bottom,
        )
        .style(crate::theme::card)
        .padding(6)
        .gap(4),
    )
}

fn labelled<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    id: String,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(crate::surface::identity::identify(id.clone(), content))
        .id(super::super::canopa_accessibility_bounds::widget_id(
            &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
        ))
        .into()
}

fn activate(provider: &str, element_id: String) -> Message {
    Message::ExternalPanel(ExternalPanelEvent::ButtonActivated {
        provider_name: provider.to_owned(),
        element_id,
    })
}

fn quiet(theme: &Theme, focused: bool, engaged: bool) -> button::Style {
    let colors = canopa_ui::colors(theme);
    button::Style {
        background: engaged.then(|| colors.text.scale_alpha(0.08).into()),
        text_color: colors.text,
        border: iced::Border {
            color: colors.focus,
            width: if focused { 2.0 } else { 0.0 },
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

/// A symbolic icon name the Shell draws: a network glyph, or one of the
/// panel's own symbols. Unknown names keep their space empty.
fn symbol<'a>(name: &str, size: f32, color: iced::Color) -> Element<'a, Message> {
    if let Some(glyph) = Glyph::from_symbol(name) {
        return crate::theme::network_glyph(glyph, size, color);
    }
    match action_widget::symbol_glyph(name) {
        Some(bytes) => crate::theme::icon(bytes, size, color),
        None => iced::widget::Space::new().width(size).height(size).into(),
    }
}

/// Progress in place of a row's symbol: an arc turning once a second, or a
/// still arc under reduced motion.
fn spinner<'a>(color: iced::Color) -> Element<'a, Message> {
    canvas(Spinner {
        color,
        animate: !crate::theme::appearance().reduced_motion(),
    })
    .width(GLYPH)
    .height(GLYPH)
    .into()
}

struct Spinner {
    color: iced::Color,
    animate: bool,
}

impl canvas::Program<Message> for Spinner {
    type State = ();

    fn update(
        &self,
        _state: &mut (),
        event: &iced::Event,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        (self.animate
            && matches!(
                event,
                iced::Event::Window(iced::window::Event::RedrawRequested(_))
            ))
        .then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use canvas::{Path, Stroke, path::Arc};
        use std::f32::consts::TAU;
        static START: std::sync::LazyLock<std::time::Instant> =
            std::sync::LazyLock::new(std::time::Instant::now);
        let turn = if self.animate {
            START.elapsed().as_secs_f32().fract() * TAU
        } else {
            0.0
        };
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let center = frame.center();
        let radius = bounds.width.min(bounds.height) / 2.0 - 1.5;
        let stroke = |alpha: f32| {
            Stroke::default()
                .with_width(2.0)
                .with_color(self.color.scale_alpha(alpha))
                .with_line_cap(canvas::LineCap::Round)
        };
        frame.stroke(&Path::circle(center, radius), stroke(0.25));
        frame.stroke(
            &Path::new(|path| {
                path.arc(Arc {
                    center,
                    radius,
                    start_angle: iced::Radians(turn),
                    end_angle: iced::Radians(turn + TAU / 4.0),
                })
            }),
            stroke(1.0),
        );
        vec![frame.into_geometry()]
    }
}

/// A footer action of a list panel, drawn as a link: "Other network…".
pub(super) fn footer_link<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
) -> Element<'a, Message> {
    let id = snapshot.action_id(InteractionTarget::Content, action);
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let enabled = !snapshot.action_inert(&id);
    let palette = crate::theme::palette();
    let color = if action.destructive {
        palette.danger
    } else {
        palette.accent
    };
    let label = crate::theme::text(action.label.clone())
        .size(crate::theme::label_size() + 1.0)
        .color(if enabled { color } else { dim(color) });
    labelled(
        snapshot,
        provider,
        id.clone(),
        button(label)
            .padding([6, 8])
            .on_press_maybe(enabled.then(|| activate(provider, id)))
            .style(move |theme, status| {
                quiet(
                    theme,
                    focused,
                    matches!(status, button::Status::Hovered | button::Status::Pressed),
                )
            }),
    )
}

/// The switch for the panel's own switch and for switches under rows: one
/// size everywhere.
fn switch_track<'a>(on: bool, focused: bool, enabled: bool) -> Element<'a, Message> {
    let palette = crate::theme::palette();
    let tone = move |color: iced::Color| if enabled { color } else { dim(color) };
    let knob = container(iced::widget::Space::new().width(14).height(14)).style(move |_| {
        container::Style::default()
            .background(tone(if on { palette.on_accent } else { palette.text }))
            .border(iced::Border::default().rounded(7))
    });
    container(knob)
        .width(38)
        .height(22)
        .padding(4)
        .align_x(if on {
            canopa_ui::direction::end()
        } else {
            canopa_ui::direction::start()
        })
        .align_y(iced::Alignment::Center)
        .style(move |_| {
            container::Style::default()
                .background(tone(if on {
                    palette.accent
                } else {
                    palette.muted.scale_alpha(0.4)
                }))
                .border(iced::Border {
                    color: palette.focus,
                    width: if focused { 2.0 } else { 0.0 },
                    radius: 11.0.into(),
                })
        })
        .into()
}

/// The panel's own switch beside its title, such as Wi-Fi's radio.
pub(super) fn header_switch<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
    on: bool,
) -> Element<'a, Message> {
    let id = snapshot.action_id(InteractionTarget::Content, action);
    let focused = snapshot.focused_action_id() == Some(id.as_str());
    let enabled = !snapshot.action_inert(&id);
    let track = switch_track(on, focused, enabled);
    labelled(
        snapshot,
        provider,
        id.clone(),
        button(track)
            .padding([5, 2])
            .on_press_maybe(enabled.then(|| activate(provider, id)))
            .style(|_, _| button::Style::default()),
    )
}

/// A hairline under the header that shows a background refresh: a segment
/// sweeping across it, or the whole line lit under reduced motion. Idle, it
/// keeps its height.
pub(super) fn progress_line<'a>(busy: bool) -> Element<'a, Message> {
    canvas(Progress {
        color: crate::theme::palette().accent,
        busy,
        animate: !crate::theme::appearance().reduced_motion(),
    })
    .width(Length::Fill)
    .height(2)
    .into()
}

struct Progress {
    color: iced::Color,
    busy: bool,
    animate: bool,
}

impl canvas::Program<Message> for Progress {
    type State = ();

    fn update(
        &self,
        _state: &mut (),
        event: &iced::Event,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        (self.busy
            && self.animate
            && matches!(
                event,
                iced::Event::Window(iced::window::Event::RedrawRequested(_))
            ))
        .then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        if !self.busy {
            return Vec::new();
        }
        static START: std::sync::LazyLock<std::time::Instant> =
            std::sync::LazyLock::new(std::time::Instant::now);
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let width = bounds.width;
        if self.animate {
            // A third of the line crosses it every 1.4 s.
            let phase = (START.elapsed().as_secs_f32() / 1.4).fract();
            let segment = width / 3.0;
            let start = phase * (width + segment) - segment;
            frame.fill_rectangle(
                iced::Point::new(start.max(0.0), 0.0),
                iced::Size::new((start + segment).min(width) - start.max(0.0), 2.0),
                self.color,
            );
        } else {
            frame.fill_rectangle(
                iced::Point::ORIGIN,
                iced::Size::new(width, 2.0),
                self.color.scale_alpha(0.5),
            );
        }
        vec![frame.into_geometry()]
    }
}
