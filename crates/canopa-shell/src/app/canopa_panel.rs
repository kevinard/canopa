use super::canopa_semantics::{
    Body, Key as SemanticKey, Node as SemanticNode, body as selected_body, metadata_label,
};
// Host-owned layout for Canopa's declarative model. No notification-domain keys here.
use crate::surface::slider::{NumericSlider, Playback};
use canopa_panel_protocol::{
    InteractionTarget, PanelAction, PanelIcon, PanelMetadata, RichBodySegment, StyledTextRun,
};
use canopa_shell::external_panel::canopa::{CanopaSnapshot, slider_value_action};
use canopa_ui::metrics;
use iced::widget::{column, container, rich_text, row, span};
use iced::{Element, Length, Theme};

use super::{Message, messages::ExternalPanelEvent};

mod action_widget;
mod list_row;
pub(super) use list_row::input_widget_id;
mod reading;
mod steady;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) fn render<'a>(
    snapshot: &'a CanopaSnapshot,
    provider: &'a str,
    drawer: bool,
    ui: canopa_theme::ResolvedStyle,
) -> Element<'a, Message> {
    render_with_back(snapshot, provider, drawer, ui, false, false, false, 0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_with_back<'a>(
    snapshot: &'a CanopaSnapshot,
    provider: &'a str,
    drawer: bool,
    ui: canopa_theme::ResolvedStyle,
    back: bool,
    adaptive: bool,
    at_end: bool,
    content_width: f32,
) -> Element<'a, Message> {
    // A list row that is open (a password, actions) holds the panel's height:
    // the row grows into the list, which scrolls, and nothing above it moves.
    let open_row = snapshot
        .content
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find(|item| item.symbol.is_some() && list_row::is_open(item));
    // A row joining (its status line appears) holds it too.
    let busy_row = snapshot
        .content
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .any(|item| item.symbol.is_some() && item.busy);
    let hold = adaptive && (open_row.is_some() || busy_row);
    let height = if adaptive && !hold {
        Length::Shrink
    } else {
        Length::Fill
    };
    let reading_id = iced::widget::Id::from(format!("canopa-reading/{provider}"));
    let card_ui = crate::theme::ui(canopa_theme::UiKind::Card);
    let card_overrides =
        crate::theme::appearance().customization.ui[canopa_theme::UiKind::Card as usize];
    // A panel of list rows (Wi-Fi networks) is dense: sections sit close and
    // the footer actions read as links.
    let list = snapshot
        .content
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .any(|item| item.symbol.is_some());
    let mut panel = column![].spacing(if ui.custom_gap {
        ui.gap.px()
    } else if list {
        6.0
    } else {
        16.0
    });
    let mut focused_slider = None;
    if let Some(error) = &snapshot.content.error {
        panel = panel.push(semantic(
            snapshot,
            provider,
            &SemanticNode::Error,
            crate::theme::text(error.clone()).color(crate::theme::palette().danger),
        ));
    }
    // Actions on the content form a footer below the list: everyday ones lead
    // and the destructive ones (Clear all) sit apart at its end. View and
    // settings actions join the heading, as icon buttons where they name a
    // symbol the shell draws.
    let (secondary, primary): (Vec<&PanelAction>, Vec<&PanelAction>) = snapshot
        .content
        .actions
        .iter()
        .partition(|action| action.secondary);
    let chips = |actions: Vec<&PanelAction>| {
        row(actions
            .into_iter()
            .map(|action| chip_button(snapshot, provider, InteractionTarget::Content, action)))
        .spacing(5)
        .wrap()
        .vertical_spacing(5)
    };
    let footer = (!primary.is_empty()).then(|| {
        let (destructive, everyday): (Vec<&PanelAction>, Vec<&PanelAction>) =
            primary.into_iter().partition(|action| action.destructive);
        if list {
            // The first link leads ("Other network…"); the rest trail it.
            let (leading, trailing) = everyday.split_at(everyday.len().min(1));
            let links = |actions: &[&PanelAction]| {
                row(actions
                    .iter()
                    .chain(&destructive)
                    .map(|action| list_row::footer_link(snapshot, provider, action)))
                .spacing(4)
            };
            return column![
                // The same line as under the row in use, inset to the rows'
                // content edges (the list keeps a gutter on the right).
                container(list_row::divider()).padding(iced::Padding {
                    left: list_row::ROW_PADDING,
                    right: list_row::ROW_PADDING + LIST_GUTTER,
                    ..Default::default()
                }),
                row![
                    row(leading
                        .iter()
                        .map(|action| list_row::footer_link(snapshot, provider, action))),
                    iced::widget::Space::new().width(Length::Fill),
                    links(trailing),
                ]
                // The links' own padding is the rows' inset; past the gutter,
                // the last one ends where the divider does.
                .padding(iced::Padding {
                    right: LIST_GUTTER,
                    ..Default::default()
                })
                .align_y(iced::Alignment::Center),
            ]
            .spacing(4);
        }
        // A bar of its own below a hairline, like the launcher's command bar.
        column![
            iced::widget::rule::horizontal(1).style(|theme| iced::widget::rule::Style {
                color: canopa_ui::colors(theme).text.scale_alpha(0.12),
                radius: 0.into(),
                fill_mode: iced::widget::rule::FillMode::Full,
                snap: true,
            }),
            row![
                chips(everyday),
                iced::widget::Space::new().width(Length::Fill),
                chips(destructive),
            ]
            .spacing(5)
            .padding([0, 2])
            .align_y(iced::Alignment::Center),
        ]
        .spacing(10)
    });
    // Trailing glyphs line up down the whole list, across its sections.
    let columns = list_row::Columns::of(
        snapshot
            .content
            .sections
            .iter()
            .flat_map(|section| &section.items),
    );
    // The connected network stays in view above the scrolling list, with
    // the line that sets it apart: leading sections of `current` rows.
    let pinned = if list { pinned_sections(snapshot) } else { 0 };
    let mut pinned_rows = column![];
    let mut rows_above = false;
    for (index, section) in snapshot.content.sections.iter().enumerate() {
        let is_pinned = index < pinned;
        let identifies_each_item = !section.items.is_empty()
            && section.items.iter().all(|item| {
                item.attribution
                    .as_ref()
                    .is_some_and(|source| source.label == section.title)
            });
        let rows = section.items.iter().any(|item| item.symbol.is_some());
        let mut group = column![].spacing(if rows { 0 } else { 10 });
        // Lists of rows part with a quiet hairline, such as after the
        // network in use.
        if rows && !is_pinned && std::mem::replace(&mut rows_above, true) {
            group =
                group.push(container(list_row::divider()).padding([3.0, list_row::ROW_PADDING]));
        }
        if !section.title.is_empty() && (!identifies_each_item || !section.controls.is_empty()) {
            let label = crate::theme::strong_text(section.title.clone())
                .size(crate::theme::label_size())
                .style(canopa_ui::muted);
            // Over rows, the heading lines up with their glyphs.
            let label = container(label).padding(if rows { [4, 8] } else { [0, 0] });
            group = group.push(if let Some(icon) = &section.icon {
                Element::from(
                    row![source_icon(snapshot, Some(icon), &section.title, 24), label]
                        .spacing(10)
                        .align_y(iced::Alignment::Center),
                )
            } else {
                label.into()
            });
        }
        for control in &section.controls {
            // Nothing to compare: one line with its button.
            if let [option] = control.options.as_slice() {
                let action = PanelAction {
                    value: Some(option.value.clone()),
                    ..PanelAction::new(control.key.clone(), option.label.clone())
                };
                let glyph = control
                    .symbol
                    .as_deref()
                    .and_then(action_widget::symbol_glyph)
                    .map(|glyph| crate::theme::icon(glyph, 16.0, crate::theme::palette().text));
                group = group.push(semantic(
                    snapshot,
                    provider,
                    &SemanticNode::Control(section.id.clone(), control.key.clone()),
                    row![]
                        .push(glyph)
                        .push(
                            crate::theme::text(control.label.clone())
                                .size(crate::theme::body_size())
                                .width(Length::Fill),
                        )
                        .push(chip_button(
                            snapshot,
                            provider,
                            InteractionTarget::Section {
                                id: section.id.clone(),
                            },
                            &action,
                        ))
                        .spacing(10)
                        .padding(iced::Padding {
                            left: 12.0,
                            ..Default::default()
                        })
                        .align_y(iced::Alignment::Center),
                ));
                continue;
            }
            let mut options = row![].spacing(metrics::GAP);
            for option in &control.options {
                let action = PanelAction {
                    request_activation_token: false,
                    destructive: false,
                    pressed: None,
                    secondary: false,
                    primary: false,
                    symbol: None,
                    dismiss: false,
                    detail: None,
                    key: control.key.clone(),
                    label: format!(
                        "{}{}",
                        if option.value == control.value {
                            "✓ "
                        } else {
                            ""
                        },
                        option.label
                    ),
                    value: Some(option.value.clone()),
                };
                options = options.push(action_button(
                    snapshot,
                    provider,
                    InteractionTarget::Section {
                        id: section.id.clone(),
                    },
                    &action,
                ));
            }
            group = group.push(semantic(
                snapshot,
                provider,
                &SemanticNode::Control(section.id.clone(), control.key.clone()),
                column![
                    crate::theme::text(control.label.clone()).size(crate::theme::body_size()),
                    options.wrap()
                ]
                .spacing(metrics::GAP),
            ));
        }
        for item in &section.items {
            if item.symbol.is_some() {
                group = group.push(list_row::render(snapshot, provider, item, columns));
                continue;
            }
            if let Some(playback) = &item.playback {
                group = group.push(media_card(snapshot, provider, item, playback));
                continue;
            }
            let title_size = (crate::theme::body_size() + crate::theme::title_size()) / 2.0;
            // An attributed item names its source and moment on one line:
            // "Messages · 5 minutes ago". Further details stay below the body.
            let inline_metadata = item.attribution.as_ref().and_then(|_| {
                item.metadata
                    .iter()
                    .enumerate()
                    .find(|(_, metadata)| !metadata.value.is_empty())
            });
            let detail_label = |index, metadata: &PanelMetadata| {
                semantic(
                    snapshot,
                    provider,
                    &SemanticNode::Metadata(item.id.clone(), index),
                    crate::theme::text(metadata_label(metadata))
                        .size(crate::theme::label_size())
                        .style(canopa_ui::muted),
                )
            };
            let inline_slider_actions = adaptive
                && item.slider.is_some()
                && item.attribution.is_none()
                && !item.actions.is_empty()
                && !ui.custom_padding
                && card_overrides.padding.is_none()
                && crate::theme::text_width(&item.title, title_size)
                    + item
                        .actions
                        .iter()
                        .map(|action| {
                            crate::theme::text_width(&action.label, crate::theme::body_size())
                                + 30.0
                        })
                        .sum::<f32>()
                    + item
                        .metadata
                        .iter()
                        .filter(|entry| entry.value.is_empty())
                        .map(|entry| {
                            crate::theme::text_width(&entry.label, crate::theme::label_size())
                                + 20.0
                        })
                        .sum::<f32>()
                    + 54.0
                    <= content_width;
            let actions = || {
                let target = InteractionTarget::Item {
                    id: item.id.clone(),
                };
                row(item
                    .actions
                    .iter()
                    .map(|action| action_button(snapshot, provider, target.clone(), action)))
                .spacing(metrics::GAP)
                .wrap()
            };
            let attributed = item.attribution.is_some();
            // On a message card, a destructive item action is the card's
            // close control, an action with a symbol is an icon button beside
            // it, and actions with a detail open below as a menu. Other
            // actions keep their visible labels.
            let (menu, actions_shown): (Vec<&PanelAction>, Vec<&PanelAction>) = item
                .actions
                .iter()
                .partition(|action| attributed && action.detail.is_some());
            let (removals, actions_shown): (Vec<&PanelAction>, Vec<&PanelAction>) = actions_shown
                .into_iter()
                .partition(|action| attributed && action.destructive);
            let symbol = |action: &PanelAction| {
                action
                    .symbol
                    .as_deref()
                    .and_then(action_widget::symbol_glyph)
                    .filter(|_| attributed)
            };
            let (icons, card_actions): (Vec<&PanelAction>, Vec<&PanelAction>) = actions_shown
                .into_iter()
                .partition(|action| symbol(action).is_some());
            let statuses = row(item
                .metadata
                .iter()
                .enumerate()
                .filter(|(_, metadata)| metadata.value.is_empty())
                .map(|(index, metadata)| {
                    // On a message card a status such as "Unread" is a quiet
                    // accent dot; its label stays the accessible name.
                    let marker = if item.attribution.is_some() {
                        container(
                            container(iced::widget::Space::new().width(8).height(8)).style(|_| {
                                container::Style::default()
                                    .background(crate::theme::palette().accent)
                                    .border(iced::Border::default().rounded(4))
                            }),
                        )
                        .padding([0, 2])
                    } else {
                        container(
                            crate::theme::strong_text(metadata_label(metadata))
                                .size(crate::theme::label_size())
                                .style(canopa_ui::link),
                        )
                        .padding([2, 6])
                        .style(|_| {
                            container::Style::default()
                                .background(crate::theme::accent_surface())
                                .border(iced::Border::default().rounded(6))
                        })
                    };
                    marker
                        .id(super::canopa_accessibility_bounds::widget_id(
                            &semantic_key(
                                snapshot,
                                provider,
                                &SemanticNode::Metadata(item.id.clone(), index),
                            ),
                        ))
                        .into()
                }))
            .spacing(5);
            let mut leading_icon: Option<Element<'a, Message>> = None;
            let mut card = column![].spacing(
                card_overrides
                    .gap
                    .map(|p| p.px())
                    .unwrap_or(if inline_metadata.is_some() { 4.0 } else { 6.0 }),
            );
            let title = crate::theme::strong_text(item.title.clone())
                .size(title_size)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .width(Length::Fill);
            if let Some(source) = &item.attribution {
                let attribution = container(
                    crate::theme::strong_text(source.label.clone())
                        .size(crate::theme::label_size())
                        .style(canopa_ui::muted)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .id(super::canopa_accessibility_bounds::widget_id(
                    &semantic_key(
                        snapshot,
                        provider,
                        &SemanticNode::Attribution(item.id.clone()),
                    ),
                ));
                // An unread dot leads the source line, before the app's name.
                let has_status = item.metadata.iter().any(|entry| entry.value.is_empty());
                let mut identity = row![]
                    .push(has_status.then_some(statuses))
                    .push(attribution)
                    .spacing(6)
                    .width(Length::Fill);
                if let Some((index, metadata)) = inline_metadata {
                    identity = identity.push(
                        container(
                            crate::theme::text(format!("· {}", metadata.value))
                                .size(crate::theme::label_size())
                                .style(canopa_ui::muted)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .id(super::canopa_accessibility_bounds::widget_id(
                            &semantic_key(
                                snapshot,
                                provider,
                                &SemanticNode::Metadata(item.id.clone(), index),
                            ),
                        )),
                    );
                }
                let identity = identity.align_y(iced::Center);
                // As on banners, the source icon leads the whole message when
                // the card is wide enough; narrow cards keep it on the source line.
                let source_row = if content_width >= 300.0 {
                    leading_icon = Some(source_icon(
                        snapshot,
                        source.icon.as_ref(),
                        &source.label,
                        32,
                    ));
                    row![identity]
                } else {
                    row![
                        source_icon(snapshot, source.icon.as_ref(), &source.label, 24),
                        identity
                    ]
                }
                .spacing(8)
                .align_y(iced::Alignment::Center);
                let mut source_row = source_row;
                for action in &icons {
                    let id = snapshot.action_id(
                        InteractionTarget::Item {
                            id: item.id.clone(),
                        },
                        action,
                    );
                    source_row = source_row.push(
                        container(action_widget::card_icon(
                            id.clone(),
                            symbol(action).expect("partitioned by symbol"),
                            &action.label,
                            provider,
                            snapshot.focused_action_id() == Some(id.as_str()),
                            action.pressed == Some(true),
                        ))
                        .id(
                            super::canopa_accessibility_bounds::widget_id(&semantic_key(
                                snapshot,
                                provider,
                                &SemanticNode::Action(id),
                            )),
                        ),
                    );
                }
                // The close control keeps the trailing corner to itself.
                for removal in &removals {
                    let id = snapshot.action_id(
                        InteractionTarget::Item {
                            id: item.id.clone(),
                        },
                        removal,
                    );
                    source_row = source_row.push(
                        container(action_widget::dismiss(
                            id.clone(),
                            provider,
                            snapshot.focused_action_id() == Some(id.as_str()),
                        ))
                        .id(
                            super::canopa_accessibility_bounds::widget_id(&semantic_key(
                                snapshot,
                                provider,
                                &SemanticNode::Action(id),
                            )),
                        ),
                    );
                }
                card = card.push(source_row);
                card = card.push(title);
            } else {
                let mut title_row = row![title, statuses.wrap()]
                    .spacing(8)
                    .align_y(iced::Alignment::Center);
                if inline_slider_actions {
                    title_row = title_row.push(actions());
                }
                card = card.push(title_row);
            }
            match selected_body(item) {
                Body::Rich(body) => {
                    let mut runs = Vec::new();
                    let mut run_start = 0;
                    for (index, segment) in body.segments.iter().enumerate() {
                        match segment {
                            RichBodySegment::Text { text, style } => {
                                if runs.is_empty() {
                                    run_start = index;
                                }
                                runs.push(StyledTextRun {
                                    text: text.clone(),
                                    style: *style,
                                });
                            }
                            RichBodySegment::Link { action, style, .. } => {
                                if !runs.is_empty() {
                                    card = card.push(semantic(
                                        snapshot,
                                        provider,
                                        &SemanticNode::Body(item.id.clone(), Some(run_start)),
                                        styled(std::mem::take(&mut runs)),
                                    ));
                                }
                                let id = snapshot.action_id(
                                    InteractionTarget::Item {
                                        id: item.id.clone(),
                                    },
                                    action,
                                );
                                card = card.push(semantic(
                                    snapshot,
                                    provider,
                                    &SemanticNode::Action(id.clone()),
                                    action_widget::link(
                                        id.clone(),
                                        &action.label,
                                        *style,
                                        provider,
                                        snapshot.focused_action_id() == Some(id.as_str()),
                                    ),
                                ));
                            }
                            RichBodySegment::Image { image } => {
                                if !runs.is_empty() {
                                    card = card.push(semantic(
                                        snapshot,
                                        provider,
                                        &SemanticNode::Body(item.id.clone(), Some(run_start)),
                                        styled(std::mem::take(&mut runs)),
                                    ));
                                }
                                let canopa_panel_protocol::RichBodyImageSource::LocalPath { path } =
                                    &image.source;
                                if let Some(handle) = snapshot.image(path) {
                                    card = card.push(semantic(
                                        snapshot,
                                        provider,
                                        &SemanticNode::Body(item.id.clone(), Some(index)),
                                        iced::widget::image(handle.clone())
                                            .width(Length::Fill)
                                            .height(160)
                                            .content_fit(iced::ContentFit::Contain),
                                    ));
                                } else {
                                    card = card.push(semantic(
                                        snapshot,
                                        provider,
                                        &SemanticNode::Body(item.id.clone(), Some(index)),
                                        crate::theme::text(
                                            image
                                                .alt
                                                .clone()
                                                .unwrap_or_else(|| "[image unavailable]".into()),
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                    if !runs.is_empty() {
                        card = card.push(semantic(
                            snapshot,
                            provider,
                            &SemanticNode::Body(item.id.clone(), Some(run_start)),
                            styled(runs),
                        ));
                    }
                }
                Body::Styled(body) => {
                    card = card.push(semantic(
                        snapshot,
                        provider,
                        &SemanticNode::Body(item.id.clone(), None),
                        styled(body.runs.clone()),
                    ));
                }
                Body::Plain(body) => {
                    card = card.push(semantic(
                        snapshot,
                        provider,
                        &SemanticNode::Body(item.id.clone(), None),
                        crate::theme::text(body.to_owned()).size(crate::theme::body_size()),
                    ));
                }
                Body::None => {}
            }
            let mut detail = column![].spacing(3);
            let mut has_detail = false;
            for (index, metadata) in item.metadata.iter().enumerate() {
                if metadata.value.is_empty()
                    || inline_metadata.is_some_and(|(header_index, _)| index == header_index)
                {
                    continue;
                }
                has_detail = true;
                detail = detail.push(detail_label(index, metadata));
            }
            if has_detail {
                card = card.push(detail);
            }
            if let Some(slider) = &item.slider {
                let id = snapshot.slider_id(&item.id, slider);
                if snapshot.focused_action_id() == Some(id.as_str()) {
                    focused_slider = Some(reading::Reveal {
                        identity: serde_json::to_string(&(provider, &item.id, &slider.key))
                            .expect("control identity is serializable"),
                        target: super::canopa_accessibility_bounds::widget_id(&semantic_key(
                            snapshot,
                            provider,
                            &SemanticNode::Action(id.clone()),
                        )),
                        rows: Vec::new(),
                    });
                }
                card = card.push(semantic(
                    snapshot,
                    provider,
                    &SemanticNode::Action(id.clone()),
                    item_slider(
                        id.clone(),
                        provider,
                        slider,
                        snapshot.focused_action_id() == Some(id.as_str()),
                        None,
                    ),
                ));
            }
            // A message card's actions share one place, its trailing bottom
            // edge, so the source line names only who and when.
            if !inline_slider_actions && !card_actions.is_empty() {
                card = card.push(if item.attribution.is_some() {
                    // Message actions are compact chips at the trailing edge.
                    let target = InteractionTarget::Item {
                        id: item.id.clone(),
                    };
                    // The application's own actions (one of them primary) share
                    // the card's width like the buttons of its banner.
                    if card_actions.iter().any(|action| action.primary) {
                        Element::from(
                            container(
                                row(card_actions.iter().map(|action| {
                                    let id = snapshot.action_id(target.clone(), action);
                                    container(action_widget::wide(
                                        id.clone(),
                                        &action.label,
                                        provider,
                                        snapshot.focused_action_id() == Some(id.as_str()),
                                        if action.primary {
                                            canopa_ui::Action::Primary
                                        } else {
                                            canopa_ui::Action::Normal
                                        },
                                    ))
                                    .id(super::canopa_accessibility_bounds::widget_id(
                                        &semantic_key(
                                            snapshot,
                                            provider,
                                            &SemanticNode::Action(id),
                                        ),
                                    ))
                                    .width(Length::FillPortion(1))
                                    .into()
                                }))
                                .spacing(8)
                                .width(Length::Fill),
                            )
                            .width(Length::Fill)
                            .padding(iced::Padding {
                                top: 4.0,
                                ..Default::default()
                            }),
                        )
                    } else {
                        Element::from(
                            container(
                                row(card_actions.iter().map(|action| {
                                    if action.request_activation_token && card_actions.len() == 1 {
                                        action_button_with_treatment(
                                            snapshot,
                                            provider,
                                            target.clone(),
                                            action,
                                            canopa_ui::Action::Normal,
                                        )
                                    } else {
                                        chip_button(snapshot, provider, target.clone(), action)
                                    }
                                }))
                                .spacing(6)
                                .width(Length::Fill)
                                .wrap()
                                .vertical_spacing(6)
                                .align_x(canopa_ui::direction::end()),
                            )
                            .width(Length::Fill)
                            .padding(iced::Padding {
                                top: 2.0,
                                ..Default::default()
                            }),
                        )
                    }
                } else {
                    actions().into()
                });
            }
            let card = container(
                container(match leading_icon {
                    Some(icon) => Element::from(row![container(icon).width(40), card].spacing(8)),
                    None => card.into(),
                })
                .id(super::canopa_accessibility_bounds::widget_id(
                    &semantic_key(snapshot, provider, &SemanticNode::Item(item.id.clone())),
                ))
                .padding(canopa_ui::content_padding(canopa_theme::ResolvedStyle {
                    padding: card_overrides
                        .padding
                        .unwrap_or(canopa_theme::Insets::all(12)),
                    ..card_ui
                }))
                .width(Length::Fill)
                .style(crate::theme::card),
            )
            .padding(canopa_ui::padding(card_ui.margin));
            group = group.push(if menu.is_empty() {
                Element::from(card)
            } else {
                action_widget::card_menu(snapshot, provider, item, &menu, card.into())
            });
        }
        let group = semantic(
            snapshot,
            provider,
            &SemanticNode::Section(section.id.clone()),
            group,
        );
        if is_pinned {
            pinned_rows = pinned_rows.push(group);
        } else {
            panel = panel.push(group);
        }
    }
    if pinned > 0 {
        // The pinned area already leaves the list's gutter on the right.
        pinned_rows = pinned_rows.push(container(list_row::divider()).padding(iced::Padding {
            top: 3.0,
            right: list_row::ROW_PADDING,
            left: list_row::ROW_PADDING,
            bottom: 0.0,
        }));
    }
    let title = crate::surface::panel::panel_header_with_controls(
        snapshot.content.title.clone(),
        back,
        secondary
            .into_iter()
            .map(|action| header_control(snapshot, provider, action))
            .collect(),
    );
    let mut header = column![title].spacing(6);
    if let (Some(id), Some(label)) = (snapshot.focused_action_id(), snapshot.focused_label())
        && snapshot.slider(id).is_none()
        && !list
    {
        header = header.push(action_widget::preview(id, label, provider));
    }
    if list || snapshot.content.busy {
        // Quiet progress for a background refresh; the space stays reserved
        // so the list does not move when it ends.
        header = header.push(list_row::progress_line(snapshot.content.busy));
    }
    let pinned_rows = (pinned > 0).then(|| {
        container(pinned_rows).padding(iced::Padding {
            right: LIST_GUTTER,
            ..Default::default()
        })
    });
    let mut body = column![header]
        .push(pinned_rows)
        .push(
            // The list takes the height the footer leaves.
            container(
                // A list keeps a gutter for a floating scrollbar, so its trailing
                // columns never move when it starts scrolling.
                if list {
                    crate::theme::panel_scroll(container(panel.width(Length::Fill)).padding(
                        iced::Padding {
                            right: LIST_GUTTER,
                            ..Default::default()
                        },
                    ))
                } else {
                    crate::theme::panel_scroll(panel.width(Length::Fill)).spacing(6)
                }
                .id(reading_id.clone())
                .height(height),
            )
            .height(height),
        )
        .spacing(10);
    if let Some(footer) = footer {
        body = body.push(footer);
    }
    let frame = reading::wrap(
        container(body)
            .id(super::canopa_accessibility_bounds::widget_id(
                &semantic_key(snapshot, provider, &SemanticNode::Root),
            ))
            .padding(iced::Padding {
                top: if ui.custom_padding {
                    ui.padding.top.px()
                } else {
                    canopa_ui::panel::HEADER_PADDING[0] as f32
                } + if ui.custom_border {
                    ui.border_width.px()
                } else {
                    0.0
                },
                ..canopa_ui::content_padding(ui)
            })
            .width(Length::Fill)
            .height(height)
            .style(move |_| {
                let mut frame = canopa_ui::frame(&crate::theme::appearance(), ui);
                if drawer && !ui.custom_radius {
                    frame.border.radius = 0.0.into();
                }
                crate::theme::glass(frame, crate::theme::Glass::Panel)
            })
            .into(),
        reading_id,
        focused_slider.or_else(|| list_reveal(snapshot, provider, open_row, pinned)),
    );
    // The same glass as every other panel: blurred behind its exact shape.
    let radius = if drawer && !ui.custom_radius {
        [canopa_theme::Pixels::ZERO; 4]
    } else {
        ui.radius
    };
    let frame = container(crate::theme::glass_region(frame, radius))
        .padding(canopa_ui::padding(ui.margin))
        .width(Length::Fill)
        .height(height);
    let frame = if adaptive {
        steady::steady(frame, hold)
    } else {
        frame.into()
    };
    super::view::panel_surface(frame, adaptive, at_end)
}

/// The room a list leaves for its scrollbar.
const LIST_GUTTER: f32 = 14.0;

/// What a list keeps in view: the open row whole when focus is in it (or
/// nowhere), else the focused control; scrolling stops at row tops.
/// How many leading sections hold only the row in use (`current`), which a
/// list keeps above its scrolling part.
fn pinned_sections(snapshot: &CanopaSnapshot) -> usize {
    snapshot
        .content
        .sections
        .iter()
        .take_while(|section| {
            !section.items.is_empty()
                && section
                    .items
                    .iter()
                    .all(|item| item.symbol.is_some() && item.current)
        })
        .count()
}

fn list_reveal(
    snapshot: &CanopaSnapshot,
    provider: &str,
    open_row: Option<&canopa_panel_protocol::PanelItem>,
    pinned: usize,
) -> Option<reading::Reveal> {
    // Pinned rows never scroll: neither a target nor a stop.
    let pinned_ids: Vec<&str> = snapshot.content.sections[..pinned]
        .iter()
        .flat_map(|section| &section.items)
        .map(|item| item.id.as_str())
        .collect();
    let open_row = open_row.filter(|row| !pinned_ids.contains(&row.id.as_str()));
    let widget = |node: SemanticNode| {
        super::canopa_accessibility_bounds::widget_id(&semantic_key(snapshot, provider, &node))
    };
    let focused_item = snapshot.focused_item();
    if focused_item
        .as_deref()
        .is_some_and(|item| pinned_ids.contains(&item))
    {
        return None;
    }
    let (identity, target) = match (open_row, snapshot.focused_action_id()) {
        (Some(row), focus)
            if focus.is_none() || focused_item.as_deref() == Some(row.id.as_str()) =>
        {
            (
                // Again when the row changes, such as an error under its field.
                serde_json::to_string(&(
                    "row",
                    &row.id,
                    row.input.as_ref().map(|input| &input.error),
                    row.actions.len(),
                ))
                .expect("strings serialize"),
                widget(SemanticNode::Item(row.id.clone())),
            )
        }
        (_, Some(focus)) => (
            focus.to_owned(),
            match snapshot.focused_input() {
                Some((item, key)) => widget(SemanticNode::Input(item, key)),
                None => widget(SemanticNode::Action(focus.to_owned())),
            },
        ),
        (_, None) => return None,
    };
    let rows = snapshot
        .content
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .filter(|item| item.symbol.is_some() && !pinned_ids.contains(&item.id.as_str()))
        .map(|item| widget(SemanticNode::Item(item.id.clone())))
        .collect();
    Some(reading::Reveal {
        identity,
        target,
        rows,
    })
}

fn source_icon<'a>(
    snapshot: &CanopaSnapshot,
    icon: Option<&PanelIcon>,
    label: &str,
    size: u16,
) -> Element<'a, Message> {
    icon.and_then(|icon| snapshot.icon(icon))
        .map(|handle| {
            iced::widget::image(handle.clone())
                .width(f32::from(size))
                .height(f32::from(size))
                .content_fit(iced::ContentFit::Contain)
                .into()
        })
        .unwrap_or_else(|| {
            container(
                crate::theme::strong_text(
                    label
                        .trim()
                        .chars()
                        .next()
                        .map(|c| c.to_ascii_uppercase().to_string())
                        .unwrap_or_else(|| "?".into()),
                )
                .size(if size > 24 {
                    crate::theme::body_size() + 2.0
                } else {
                    crate::theme::label_size()
                })
                .style(canopa_ui::link),
            )
            .center(f32::from(size))
            .style(move |_| {
                container::Style::default()
                    .background(crate::theme::accent_surface())
                    .border(iced::Border::default().rounded(f32::from(size) / 2.0))
            })
            .into()
        })
}

/// A compact, rounded action shared by panel toolbars and message cards.
/// A view or settings action in the heading: an icon button where the shell
/// draws its symbol, else a chip.
fn header_control<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    action: &PanelAction,
) -> Element<'a, Message> {
    // A switch named like the panel ("Wi-Fi") switches its subject: the
    // title already names it, so it is a bare switch.
    if let Some(on) = action.pressed
        && action.symbol.is_none()
        && action.label == snapshot.content.title
    {
        return list_row::header_switch(snapshot, provider, action, on);
    }
    let Some(glyph) = action
        .symbol
        .as_deref()
        .and_then(action_widget::symbol_glyph)
    else {
        return chip_button(snapshot, provider, InteractionTarget::Content, action);
    };
    let id = snapshot.action_id(InteractionTarget::Content, action);
    container(action_widget::symbol_button(
        id.clone(),
        glyph,
        &action.label,
        provider,
        snapshot.focused_action_id() == Some(id.as_str()),
        action.pressed,
    ))
    .id(super::canopa_accessibility_bounds::widget_id(
        &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
    ))
    .into()
}

fn chip_button<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    target: InteractionTarget,
    action: &PanelAction,
) -> Element<'a, Message> {
    let id = snapshot.action_id(target, action);
    container(action_widget::chip(
        id.clone(),
        &action.label,
        provider,
        snapshot.focused_action_id() == Some(id.as_str()),
        action.destructive,
        action.pressed,
        action.primary,
    ))
    .id(super::canopa_accessibility_bounds::widget_id(
        &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
    ))
    .into()
}

fn action_button<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    target: InteractionTarget,
    action: &PanelAction,
) -> Element<'a, Message> {
    action_button_with_treatment(
        snapshot,
        provider,
        target,
        action,
        canopa_ui::Action::Normal,
    )
}

fn action_button_with_treatment<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    target: InteractionTarget,
    action: &PanelAction,
    treatment: canopa_ui::Action,
) -> Element<'a, Message> {
    // A switch looks like one wherever it is: with its on/off state.
    if action.pressed.is_some() {
        return chip_button(snapshot, provider, target, action);
    }
    let id = snapshot.action_id(target, action);
    container(action_widget::render(
        id.clone(),
        &action.label,
        provider,
        snapshot.focused_action_id() == Some(id.as_str()),
        treatment,
    ))
    .id(super::canopa_accessibility_bounds::widget_id(
        &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
    ))
    .into()
}

fn styled<'a>(runs: Vec<StyledTextRun>) -> Element<'a, Message> {
    styled_body(runs, false)
}

fn styled_body<'a>(runs: Vec<StyledTextRun>, link: bool) -> Element<'a, Message> {
    let spans: Vec<iced::widget::text::Span<'static, (), iced::Font>> = runs
        .into_iter()
        .map(|run| {
            span(run.text)
                .font(iced::Font {
                    weight: if run.style.bold {
                        iced::font::Weight::Bold
                    } else {
                        iced::font::Weight::Normal
                    },
                    style: if run.style.italic {
                        iced::font::Style::Italic
                    } else {
                        iced::font::Style::Normal
                    },
                    ..crate::theme::font()
                })
                .underline(run.style.underline)
        })
        .collect();
    rich_text(spans)
        .size(crate::theme::body_size())
        .width(Length::Fill)
        .style(move |theme: &Theme| {
            if link {
                canopa_ui::link(theme)
            } else {
                iced::widget::text::Style::default()
            }
        })
        .into()
}

pub(super) fn semantic_key(
    snapshot: &CanopaSnapshot,
    provider: &str,
    node: &SemanticNode,
) -> SemanticKey {
    SemanticKey {
        provider: provider.to_owned(),
        generation: snapshot.generation(),
        node: node.clone(),
    }
}

/// The provider's slider; the panel's keyboard focus gives it the arrow keys.
fn item_slider<'a>(
    id: String,
    provider: &str,
    spec: &canopa_panel_protocol::PanelSlider,
    focused: bool,
    playback: Option<Playback>,
) -> Element<'a, Message> {
    let provider_name = provider.to_owned();
    let action = id.clone();
    NumericSlider {
        spec: spec.clone(),
        focused,
        commit: Box::new(move |value| {
            slider_value_action(&action, value).map(|element_id| {
                Message::ExternalPanel(ExternalPanelEvent::ButtonActivated {
                    provider_name: provider_name.clone(),
                    element_id,
                })
            })
        }),
        grabbed: Some(Message::CanopaAccessibilityFocus {
            provider: provider.to_owned(),
            action_id: id.clone(),
        }),
        playback,
    }
    .identified(id)
}

/// The track playing: artwork beside its title and controls, progress below.
fn media_card<'a>(
    snapshot: &'a CanopaSnapshot,
    provider: &'a str,
    item: &'a canopa_panel_protocol::PanelItem,
    playback: &canopa_panel_protocol::PanelPlayback,
) -> Element<'a, Message> {
    let target = InteractionTarget::Item {
        id: item.id.clone(),
    };
    let buttons = item.actions.iter().filter_map(|action| {
        let glyph = action
            .symbol
            .as_deref()
            .and_then(action_widget::symbol_glyph)?;
        let id = snapshot.action_id(target.clone(), action);
        let focused = snapshot.focused_action_id() == Some(id.as_str());
        let press = Some(Message::ExternalPanel(
            ExternalPanelEvent::ButtonActivated {
                provider_name: provider.to_owned(),
                element_id: id.clone(),
            },
        ));
        let button = if action.primary {
            crate::surface::media::main_button(glyph, press, focused)
        } else {
            crate::theme::icon_button(glyph, press, focused).into()
        };
        Some(
            container(button)
                .id(super::canopa_accessibility_bounds::widget_id(
                    &semantic_key(snapshot, provider, &SemanticNode::Action(id)),
                ))
                .into(),
        )
    });
    let picture = playback
        .artwork
        .as_deref()
        .and_then(|path| snapshot.image(path));
    let mut card = column![
        canopa_ui::direction::row([
            crate::surface::media::artwork(picture, 96.0),
            column![
                crate::theme::strong_text(item.title.clone())
                    .size(crate::theme::title_size())
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            ]
            .push(item.body.clone().map(|body| {
                semantic(
                    snapshot,
                    provider,
                    &SemanticNode::Body(item.id.clone(), None),
                    crate::theme::text(body)
                        .size(crate::theme::body_size())
                        .style(canopa_ui::muted),
                )
            }))
            .push(iced::widget::Space::new().height(8))
            // Transport controls keep their order in every language.
            .push(row(buttons).spacing(8).align_y(iced::Alignment::Center))
            .spacing(2)
            .width(Length::Fill)
            .into(),
        ])
        .spacing(14)
    ]
    .spacing(10);
    if let Some(slider) = &item.slider {
        let id = snapshot.slider_id(&item.id, slider);
        card = card.push(semantic(
            snapshot,
            provider,
            &SemanticNode::Action(id.clone()),
            item_slider(
                id.clone(),
                provider,
                slider,
                snapshot.focused_action_id() == Some(id.as_str()),
                Some(playback.into()),
            ),
        ));
    }
    container(card)
        .id(super::canopa_accessibility_bounds::widget_id(
            &semantic_key(snapshot, provider, &SemanticNode::Item(item.id.clone())),
        ))
        .padding(14)
        .width(Length::Fill)
        .style(crate::theme::card)
        .into()
}

fn semantic<'a>(
    snapshot: &CanopaSnapshot,
    provider: &str,
    key: &SemanticNode,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .id(super::canopa_accessibility_bounds::widget_id(
            &semantic_key(snapshot, provider, key),
        ))
        .width(Length::Fill)
        .into()
}
