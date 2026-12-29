use super::*;
use crate::accessibility_ui::{self as a11y, Node, semantic};
use crate::dialog_ui;
use crate::print::{
    Orientation, Pages,
    worker::{PrinterState, Sides},
};
use draft::Edit;
use iced::{
    Length,
    widget::{checkbox, column, container, pick_list, row, scrollable, text, text_input},
};

/// A length in millimetres, with up to two decimals.
fn millimetres(value: f64) -> String {
    canopa_i18n::format::decimal(value, 2, false)
}
/// Common PWG paper keywords have familiar names. The full keyword is still
/// carried by the choice, and unrecognized variants keep their printer label.
fn paper_label(id: &str) -> String {
    match id {
        "iso_a3_297x420mm" => "A3".into(),
        "iso_a4_210x297mm" => "A4".into(),
        "iso_a5_148x210mm" => "A5".into(),
        "na_letter_8.5x11in" => fl!("portal-print-paper-letter"),
        "na_legal_8.5x14in" => fl!("portal-print-paper-legal"),
        _ => id.to_owned(),
    }
}

fn choice<T>(value: T, label: impl Into<String>) -> Choice<T> {
    Choice {
        value,
        label: label.into(),
    }
}
/// A pick list and its options for assistive technologies.
fn combo<'a, T: Clone + PartialEq + 'a>(
    key: impl Into<String>,
    label: String,
    options: Vec<Choice<T>>,
    current: Option<usize>,
    placeholder: Option<String>,
    message: impl Fn(Choice<T>) -> Message + 'a,
) -> Element<'a, Message> {
    let selected = current.map(|index| options[index].clone());
    let requests = options
        .iter()
        .map(|option| (option.label.clone(), message(option.clone())))
        .collect();
    let mut list = pick_list(options, selected, message).width(Length::Fill);
    if let Some(placeholder) = placeholder {
        list = list.placeholder(placeholder);
    }
    a11y::combo_box(key, label, requests, current, list)
}
fn select<'a, T: Clone + PartialEq + 'a>(
    key: impl Into<String>,
    label: String,
    options: Vec<Choice<T>>,
    value: &T,
    edit: impl Fn(Choice<T>) -> Edit + 'static,
) -> Element<'a, Message> {
    let current = options.iter().position(|option| &option.value == value);
    column![
        text(label.clone()).size(14),
        combo(key, label, options, current, None, move |choice| {
            Message::Edit(edit(choice))
        })
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}
fn field<'a>(
    label: String,
    value: &'a str,
    id: &'static str,
    edit: impl Fn(String) -> Edit + Clone + Send + Sync + 'static,
) -> Element<'a, Message> {
    let request = edit.clone();
    column![
        dialog_ui::section(label.clone()),
        semantic(
            Node::text_input(label.clone(), value)
                .key(format!("{id}-field"))
                .on_text(move |value| Message::Edit(request(value))),
            text_input(&label, value)
                .id(id)
                .style(dialog_ui::field)
                .padding([7, 10])
                .on_input(move |value| Message::Edit(edit(value)))
        )
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}
fn toggle<'a>(
    key: &'static str,
    label: String,
    value: bool,
    edit: fn(bool) -> Edit,
) -> Element<'a, Message> {
    a11y::check_box(
        key,
        label.clone(),
        value,
        Some(Message::Edit(edit(!value))),
        checkbox(value)
            .label(label)
            .on_toggle(move |value| Message::Edit(edit(value)))
            .style(canopa_ui::checkbox_style),
    )
}
/// A compact button beside the setting it acts on.
fn button<'a>(key: &'static str, label: String, message: Option<Message>) -> Element<'a, Message> {
    a11y::button(
        key,
        label.clone(),
        message.clone(),
        canopa_ui::action(text(label), message, canopa_ui::Action::Normal, false),
    )
}
/// An error shown beside the settings; announced when it appears.
fn problem<'a>(error: &'a str) -> Element<'a, Message> {
    semantic(Node::alert(error).key("print-error"), text(error).size(14))
}
fn status<'a>(key: &'static str, label: String) -> Element<'a, Message> {
    semantic(
        Node::status(label.clone()).key(key),
        text(label).style(canopa_ui::muted),
    )
}

pub(super) fn view(dialog: &Dialog) -> Element<'_, Message> {
    match &dialog.screen {
        Screen::Picker(generation, picker) => {
            let generation = *generation;
            return a11y::map(picker.view(), move |message| {
                Message::Picker(generation, message)
            });
        }
        Screen::Preparing(_) => {
            return container(
                column![
                    semantic(
                        Node::status(fl!("portal-print-preparing-picker"))
                            .key("print-picker-status"),
                        text(fl!("portal-print-preparing-picker"))
                    ),
                    button(
                        "print-back",
                        canopa_ui::direction::back_label(),
                        Some(Message::Back)
                    )
                ]
                .spacing(16),
            )
            .padding(20)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(dialog_ui::surface)
            .into();
        }
        Screen::Main => {}
    }
    let request = &dialog.request.prepare;
    let draft = &dialog.draft;
    let mut choices = dialog
        .printers
        .iter()
        .map(|printer| {
            let instance = printer
                .destination
                .instance
                .as_ref()
                .map(|instance| format!(" / {instance}"))
                .unwrap_or_default();
            choice(
                DestinationChoice::Printer(printer.destination.clone()),
                format!("{}{instance}", printer.label),
            )
        })
        .collect::<Vec<_>>();
    if !dialog.request.formats().is_empty() {
        choices.push(choice(DestinationChoice::File, fl!("portal-print-to-file")));
    }
    let selected = choices
        .iter()
        .position(|choice| Some(&choice.value) == dialog.target.as_ref());
    let destination = combo(
        "print-destination",
        fl!("portal-print-destination"),
        choices,
        selected,
        Some(fl!("portal-print-choose-destination")),
        Message::Destination,
    );
    let title = if request.context.title.is_empty() {
        fl!("portal-print-title")
    } else {
        request.context.title.clone()
    };
    let mut content = column![
        semantic(Node::heading(&title, 1), dialog_ui::heading(title.clone())),
        dialog_ui::detail(fl!(
            "portal-requested-by",
            requester = dialog.requester.as_str()
        )),
    ]
    .spacing(12)
    .width(Length::Fill);

    if let Some(error) = &dialog.error
        && dialog.target.is_none()
        && !dialog.loading
        && dialog.printers.is_empty()
    {
        let mut actions = vec![
            dialog_ui::labelled(
                "print-cancel",
                fl!("portal-cancel"),
                Some(Message::Cancel),
                canopa_ui::Action::Quiet,
            ),
            dialog_ui::labelled(
                "print-refresh",
                fl!("portal-print-retry"),
                Some(Message::Refresh),
                canopa_ui::Action::Normal,
            ),
        ];
        let formats = dialog.request.formats();
        if !formats.is_empty() {
            actions.push(dialog_ui::labelled(
                "print-to-file",
                if formats.as_slice() == [crate::print::Format::Pdf] {
                    fl!("portal-print-save-pdf")
                } else {
                    fl!("portal-print-to-file")
                },
                Some(Message::Destination(choice(
                    DestinationChoice::File,
                    fl!("portal-print-to-file"),
                ))),
                canopa_ui::Action::Primary,
            ));
        }
        let guidance = column![
            semantic(
                Node::heading(fl!("portal-print-printers-unavailable"), 2),
                text(fl!("portal-print-printers-unavailable")).size(18)
            ),
            problem(error),
        ]
        .spacing(10);
        content = content.push(
            container(guidance.push(dialog_ui::footer(actions)))
                .padding(16)
                .width(Length::Fill)
                .style(dialog_ui::card),
        );
        return container(
            scrollable(container(content).padding([18, 24]).width(Length::Fill))
                .style(canopa_ui::scrollbar)
                .height(Length::Shrink),
        )
        .center(Length::Fill)
        .style(dialog_ui::surface)
        .into();
    }
    let printer = match &dialog.target {
        Some(DestinationChoice::Printer(destination)) => dialog
            .printers
            .iter()
            .find(|printer| &printer.destination == destination),
        _ => None,
    };
    let mut destination_heading = vec![
        dialog_ui::section(fl!("portal-print-destination"))
            .width(Length::Fill)
            .into(),
    ];
    if printer.is_some_and(|printer| printer.accepting && printer.state == PrinterState::Idle) {
        destination_heading.push(dialog_ui::detail(fl!("portal-print-idle")).into());
    }
    content = content
        .push(canopa_ui::direction::row(destination_heading).align_y(iced::Center))
        .push(
            canopa_ui::direction::row([
                destination,
                button(
                    "print-refresh",
                    fl!("portal-print-refresh"),
                    Some(Message::Refresh),
                ),
            ])
            .spacing(8)
            .align_y(iced::Center),
        );
    if let Some(notice) = dialog.notice.clone() {
        content = content.push(semantic(
            Node::status(notice.clone()).key("print-notice"),
            text(notice).size(14).style(canopa_ui::muted),
        ));
    }
    if dialog.loading && dialog.capabilities.is_none() {
        content = content.push(status("print-status", fl!("portal-print-loading")));
    } else if dialog.printers.is_empty() && dialog.target.is_none() && dialog.error.is_none() {
        content = content.push(status("print-status", fl!("portal-print-no-printers")));
    }
    if let Some(printer) = printer {
        if !printer.location.is_empty() {
            content = content.push(text(&printer.location).style(canopa_ui::muted));
        }
        let state = match (printer.accepting, printer.state) {
            (false, _) => Some(fl!("portal-print-not-accepting")),
            (_, PrinterState::Stopped) => Some(fl!("portal-print-stopped")),
            (_, PrinterState::Processing) => Some(fl!("portal-print-busy")),
            _ => None,
        };
        if let Some(state) = state {
            content = content.push(dialog_ui::detail(state));
        }
    }
    if !dialog.loading || dialog.capabilities.is_some() {
        if dialog.target == Some(DestinationChoice::File) {
            let formats = dialog
                .request
                .formats()
                .into_iter()
                .map(|format| choice(format, format.name().to_uppercase()))
                .collect();
            if let Some(format) = draft.format {
                content = content.push(select(
                    "print-format",
                    fl!("portal-print-file-format"),
                    formats,
                    &format,
                    Edit::Format,
                ));
            }
            content = content.push(
                canopa_ui::direction::row([
                    text(
                        draft
                            .path
                            .as_deref()
                            .map(path_label)
                            .unwrap_or_else(|| fl!("portal-print-choose-file-hint")),
                    )
                    .width(Length::Fill)
                    .into(),
                    button(
                        "print-choose-file",
                        fl!("portal-print-choose-file"),
                        Some(Message::ChooseFile),
                    ),
                ])
                .spacing(12)
                .align_y(iced::Center),
            );
        }
        if dialog.target.is_some() {
            content = content.push(semantic(
                Node::tab_list(fl!("portal-print-title")).key("print-tabs"),
                canopa_ui::direction::row([
                    dialog_ui::semantic_tab(
                        "print-document-tab",
                        fl!("portal-print-document-tab"),
                        dialog.section == Section::Document,
                        Some(Message::Section(Section::Document)),
                    ),
                    dialog_ui::semantic_tab(
                        "print-paper-tab",
                        if dialog.target == Some(DestinationChoice::File) {
                            fl!("portal-print-paper-tab")
                        } else {
                            fl!("portal-print-printer-tab")
                        },
                        dialog.section == Section::Paper,
                        Some(Message::Section(Section::Paper)),
                    ),
                ])
                .spacing(8),
            ));
        }
        let mut options = column![].spacing(6).width(Length::Fill);
        if dialog.section == Section::Paper {
            if let Some(caps) = &dialog.capabilities {
                let mut media = vec![choice(None, fl!("portal-print-printer-default"))];
                media.extend(caps.media.iter().map(|media| {
                    choice(
                        Some(media.id.clone()),
                        fl!(
                            "portal-print-media",
                            name = paper_label(&media.id),
                            width = millimetres(media.width_mm),
                            height = millimetres(media.height_mm)
                        ),
                    )
                }));
                let mut sides = vec![choice(None, fl!("portal-print-printer-default"))];
                sides.extend(caps.sides.iter().map(|value| {
                    choice(
                        Some(*value),
                        match value {
                            Sides::OneSided => fl!("portal-print-one-sided"),
                            Sides::LongEdge => fl!("portal-print-two-sided-long"),
                            Sides::ShortEdge => fl!("portal-print-two-sided-short"),
                        },
                    )
                }));
                let mut colors = vec![choice(None, fl!("portal-print-printer-default"))];
                colors.extend(caps.colors.iter().map(|value| {
                    choice(
                        Some(*value),
                        if *value {
                            fl!("portal-print-color")
                        } else {
                            fl!("portal-print-monochrome")
                        },
                    )
                }));
                if caps.custom_media {
                    options = options.push(toggle(
                        "print-custom-paper",
                        fl!("portal-print-custom-paper"),
                        draft.custom,
                        Edit::Custom,
                    ));
                }
                if draft.custom {
                    options = options
                        .push(
                            row![
                                field(
                                    fl!("portal-print-width"),
                                    &draft.custom_dimensions[0],
                                    "print-custom-width",
                                    |value| Edit::CustomDimension(0, value)
                                ),
                                field(
                                    fl!("portal-print-height"),
                                    &draft.custom_dimensions[1],
                                    "print-custom-height",
                                    |value| Edit::CustomDimension(1, value)
                                )
                            ]
                            .spacing(12),
                        )
                        .push(button(
                            "print-check",
                            fl!("portal-print-check-paper"),
                            dialog.custom_size().map(|_| Message::CheckCustomMedia),
                        ));
                    if let Some(media) = &draft.device.custom_media
                        && dialog.checked.is_some()
                    {
                        options = options.push(
                            text(fl!(
                                "portal-print-paper-confirmed",
                                top = millimetres(media.top_mm),
                                bottom = millimetres(media.bottom_mm),
                                left = millimetres(media.left_mm),
                                right = millimetres(media.right_mm)
                            ))
                            .size(13)
                            .style(canopa_ui::muted),
                        );
                    } else {
                        options = options.push(
                            text(fl!("portal-print-custom-paper-hint"))
                                .size(13)
                                .style(canopa_ui::muted),
                        );
                    }
                    if let Some(error) = &dialog.error {
                        options = options.push(problem(error));
                    }
                } else {
                    options = options.push(select(
                        "print-media",
                        fl!("portal-print-paper"),
                        media,
                        &draft.device.media,
                        Edit::Media,
                    ));
                }
                options = options.push(
                    row![
                        select(
                            "print-sides",
                            fl!("portal-print-sides"),
                            sides,
                            &draft.device.sides,
                            Edit::Sides
                        ),
                        select(
                            "print-color",
                            fl!("portal-print-color"),
                            colors,
                            &draft.device.color,
                            Edit::Color
                        )
                    ]
                    .spacing(12),
                );
                let mut controls = crate::print::worker::SettingField::ALL
                    .into_iter()
                    .filter_map(|field| {
                        let control = caps.controls.get(field);
                        let mut choices = vec![choice(None, fl!("portal-print-printer-default"))];
                        choices.extend(
                            control
                                .choices
                                .iter()
                                .map(|c| choice(Some(c.value.clone()), c.label.clone())),
                        );
                        (!control.choices.is_empty()).then(|| {
                            select(
                                format!("print-setting-{field:?}"),
                                field.label(),
                                choices,
                                draft.device.settings.get(field),
                                move |value| Edit::Setting(field, value),
                            )
                        })
                    });
                while let Some(first) = controls.next() {
                    let second = controls
                        .next()
                        .unwrap_or_else(|| iced::widget::space().width(Length::Fill).into());
                    options = options.push(canopa_ui::direction::row([first, second]).spacing(12));
                }
                if caps.resolution_limited {
                    options = options.push(
                        text(fl!("portal-print-resolution-limited"))
                            .size(13)
                            .style(canopa_ui::muted),
                    );
                }
                if !draft.custom && dialog.checked.is_none() {
                    options = options.push(button(
                        "print-check",
                        fl!("portal-print-check-settings"),
                        Some(Message::CheckCustomMedia),
                    ));
                }
                if !draft.custom
                    && let Some(error) = &dialog.error
                {
                    options = options.push(problem(error));
                }
            }
            if dialog.target == Some(DestinationChoice::File) {
                let papers = vec![
                    choice((2100, 2970), "A4"),
                    choice((2159, 2794), fl!("portal-print-paper-letter")),
                    choice((2159, 3556), fl!("portal-print-paper-legal")),
                    choice((1480, 2100), "A5"),
                ];
                let paper = draft.geometry[0]
                    .parse::<f64>()
                    .ok()
                    .zip(draft.geometry[1].parse::<f64>().ok())
                    .and_then(|(w, h)| {
                        papers.iter().position(|paper| {
                            (f64::from(paper.value.0) / 10. - w).abs() < 0.001
                                && (f64::from(paper.value.1) / 10. - h).abs() < 0.001
                        })
                    });
                options = options.push(
                    column![
                        text(fl!("portal-print-paper")).size(14),
                        combo(
                            "print-paper",
                            fl!("portal-print-paper"),
                            papers,
                            paper,
                            Some(fl!("portal-print-custom-size")),
                            |choice| Message::Edit(Edit::Paper(choice)),
                        )
                    ]
                    .spacing(4),
                );
                options = options
                    .push(
                        row![
                            field(
                                fl!("portal-print-width"),
                                &draft.geometry[0],
                                "print-width",
                                |v| Edit::Geometry(0, v)
                            ),
                            field(
                                fl!("portal-print-height"),
                                &draft.geometry[1],
                                "print-height",
                                |v| Edit::Geometry(1, v)
                            )
                        ]
                        .spacing(12),
                    )
                    .push(
                        row![
                            field(
                                fl!("portal-print-margin-top"),
                                &draft.geometry[2],
                                "print-top",
                                |v| Edit::Geometry(2, v)
                            ),
                            field(
                                fl!("portal-print-margin-bottom"),
                                &draft.geometry[3],
                                "print-bottom",
                                |v| Edit::Geometry(3, v)
                            )
                        ]
                        .spacing(12),
                    )
                    .push(
                        row![
                            field(
                                fl!("portal-print-margin-left"),
                                &draft.geometry[4],
                                "print-left",
                                |v| Edit::Geometry(4, v)
                            ),
                            field(
                                fl!("portal-print-margin-right"),
                                &draft.geometry[5],
                                "print-right",
                                |v| Edit::Geometry(5, v)
                            )
                        ]
                        .spacing(12),
                    );
            }
        } else if dialog.target.is_some() {
            let mut pages = vec![
                choice(Pages::All, fl!("portal-print-all-pages")),
                choice(Pages::Ranges, fl!("portal-print-page-ranges")),
            ];
            if request.page_choices.current {
                pages.push(choice(Pages::Current, fl!("portal-print-current-page")));
            }
            if request.page_choices.selection {
                pages.push(choice(Pages::Selection, fl!("portal-print-selection")));
            }
            options = options.push(
                canopa_ui::direction::row([
                    select(
                        "print-pages",
                        fl!("portal-print-pages"),
                        pages,
                        &draft.layout.pages,
                        Edit::Pages,
                    ),
                    select(
                        "print-orientation",
                        fl!("portal-print-orientation"),
                        vec![
                            choice(Orientation::Portrait, fl!("portal-print-portrait")),
                            choice(Orientation::Landscape, fl!("portal-print-landscape")),
                            choice(
                                Orientation::ReversePortrait,
                                fl!("portal-print-reverse-portrait"),
                            ),
                            choice(
                                Orientation::ReverseLandscape,
                                fl!("portal-print-reverse-landscape"),
                            ),
                        ],
                        &draft.layout.orientation,
                        Edit::Orientation,
                    ),
                ])
                .spacing(12),
            );
            if draft.layout.pages == Pages::Ranges {
                options = options.push(field(
                    fl!("portal-print-page-ranges-field"),
                    &draft.ranges,
                    "print-ranges",
                    Edit::Ranges,
                ));
            }
            options = options
                .push(
                    row![
                        field(
                            fl!("portal-print-copies"),
                            &draft.copies,
                            "print-copies",
                            Edit::Copies
                        ),
                        field(
                            fl!("portal-print-scale"),
                            &draft.scale,
                            "print-scale",
                            Edit::Scale
                        )
                    ]
                    .spacing(12),
                )
                .push(
                    row![
                        toggle(
                            "print-collate",
                            fl!("portal-print-collate"),
                            draft.layout.collate,
                            Edit::Collate
                        ),
                        toggle(
                            "print-reverse",
                            fl!("portal-print-reverse"),
                            draft.layout.reverse,
                            Edit::Reverse
                        )
                    ]
                    .spacing(20),
                )
                .push(
                    row![
                        select(
                            "print-page-set",
                            fl!("portal-print-page-set"),
                            vec![
                                choice("all".to_owned(), fl!("portal-print-page-set-all")),
                                choice("even".into(), fl!("portal-print-even-pages")),
                                choice("odd".into(), fl!("portal-print-odd-pages"))
                            ],
                            &draft.layout.page_set,
                            Edit::PageSet
                        ),
                        select(
                            "print-pages-per-sheet",
                            fl!("portal-print-pages-per-sheet"),
                            (1..=16)
                                .map(|value| choice(
                                    value,
                                    canopa_i18n::format::integer(value.into())
                                ))
                                .collect(),
                            &draft.layout.number_up,
                            Edit::NumberUp
                        )
                    ]
                    .spacing(12),
                );
            if draft.layout.number_up > 1 {
                options = options.push(select(
                    "print-arrangement",
                    fl!("portal-print-arrangement"),
                    [
                        "lrtb", "lrbt", "rltb", "rlbt", "tblr", "tbrl", "btlr", "btrl",
                    ]
                    .into_iter()
                    .map(|value| {
                        choice(
                            value.to_owned(),
                            fl!("portal-print-arrangement-order", order = value),
                        )
                    })
                    .collect(),
                    &draft.layout.number_up_layout,
                    Edit::NumberLayout,
                ));
            }
            if let Some(caps) = &dialog.capabilities {
                options = options.push(
                    dialog_ui::detail(match caps.copies {
                        Some((minimum, maximum)) => fl!(
                            "portal-print-copies-range",
                            minimum = minimum,
                            maximum = maximum
                        ),
                        None => fl!("portal-print-copies-unknown"),
                    })
                    .size(13),
                );
            }
        }
        if dialog.target.is_some() {
            content = content.push(options);
        }
    }
    if let Some(error) = &dialog.error
        && dialog.capabilities.is_none()
    {
        content = content.push(semantic(
            Node::alert(error).key("print-error"),
            text(error).size(14).style(text::danger),
        ));
    }
    if dialog.target.is_some()
        && !dialog.loading
        && draft
            .values(
                &dialog.request,
                dialog.target == Some(DestinationChoice::File),
            )
            .is_err()
    {
        content = content.push(semantic(
            Node::status(fl!("portal-print-check-values")).key("print-check-values"),
            text(fl!("portal-print-check-values")).size(14),
        ));
    }
    let label = if matches!(dialog.request.purpose, Purpose::Prepare) {
        request.accept_label.clone()
    } else {
        fl!("portal-print-accept")
    };
    let ready = dialog.grant().is_some();
    let progress = if dialog.loading && dialog.capabilities.is_some() {
        fl!("portal-print-checking-printer")
    } else if dialog.target == Some(DestinationChoice::File) && draft.path.is_none() {
        fl!("portal-print-awaiting-destination")
    } else if ready {
        fl!("portal-screencast-confirm-keys")
    } else {
        String::new()
    };
    let actions = canopa_ui::direction::row([
        semantic(
            Node::status(progress.clone()).key("print-progress"),
            dialog_ui::detail(progress).width(Length::Fill),
        ),
        dialog_ui::labelled(
            "print-cancel",
            fl!("portal-cancel"),
            Some(Message::Cancel),
            canopa_ui::Action::Normal,
        ),
        dialog_ui::confirm(
            "print-accept",
            label,
            ready.then_some(Message::Approve(dialog.generation)),
        ),
    ])
    .spacing(8)
    .align_y(iced::Center);
    dialog_ui::layout(content, actions)
}
