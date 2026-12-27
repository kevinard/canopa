use super::*;
use crate::{
    accessibility_ui::{self as a11y, Node, semantic},
    dialog_ui,
};
use iced::{
    Length,
    widget::{column, container, scrollable, text},
};

fn action<'a>(
    key: &'static str,
    label: String,
    message: Option<Message>,
    primary: bool,
) -> Element<'a, Message> {
    a11y::button(
        key,
        label.clone(),
        message.clone(),
        canopa_ui::action(text(label), message, canopa_ui::Action::Normal, primary),
    )
}
/// The emphasized action of a tab, which Ctrl+Enter presses.
fn confirm<'a>(key: &'static str, label: String, message: Option<Message>) -> Element<'a, Message> {
    semantic(
        Node::button(label.clone())
            .key(key)
            .shortcut("Ctrl+Enter")
            .disabled(message.is_none())
            .on_click(message.clone()),
        canopa_ui::action(text(label), message, canopa_ui::Action::Normal, true),
    )
}
/// A title that is announced when its screen appears or its state changes.
fn state<'a>(label: String, size: u32) -> Element<'a, Message> {
    semantic(
        Node::status(label.clone()).key("print-recovery-state"),
        text(label).size(size),
    )
}
/// A row of the retained work list.
fn entry<'a>(
    id: &str,
    (index, count): (usize, usize),
    title: String,
    details: Vec<(String, u32)>,
    selected: bool,
    select: Option<Message>,
) -> Element<'a, Message> {
    let description = details
        .iter()
        .map(|(detail, _)| detail.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut rows = column![text(title.clone()).size(16)].spacing(5);
    for (detail, size) in details {
        rows = rows.push(text(detail).size(size));
    }
    semantic(
        Node::option(title, selected)
            .key(format!("print-recovery-{id}"))
            .description(description)
            .position(index + 1, count)
            .disabled(select.is_none())
            .focused(selected)
            .hide_text()
            .on_click(select.clone()),
        canopa_ui::action(rows, select, canopa_ui::Action::Normal, selected).width(Length::Fill),
    )
}
fn status(status: RecoveryStatus) -> String {
    match status {
        RecoveryStatus::Busy => fl!("portal-recovery-status-busy"),
        RecoveryStatus::Missing => fl!("portal-recovery-status-missing"),
        RecoveryStatus::Incomplete => fl!("portal-recovery-status-incomplete"),
        RecoveryStatus::Interrupted => fl!("portal-recovery-status-interrupted"),
        RecoveryStatus::Uncertain => fl!("portal-recovery-status-uncertain"),
        RecoveryStatus::Published => fl!("portal-recovery-status-published"),
        RecoveryStatus::Unavailable => fl!("portal-recovery-status-unavailable"),
    }
}
fn explanation(status: RecoveryStatus) -> String {
    match status {
        RecoveryStatus::Busy => fl!("portal-recovery-explain-busy"),
        RecoveryStatus::Missing => fl!("portal-recovery-explain-missing"),
        RecoveryStatus::Incomplete => fl!("portal-recovery-explain-incomplete"),
        RecoveryStatus::Interrupted => fl!("portal-recovery-explain-interrupted"),
        RecoveryStatus::Uncertain => fl!("portal-recovery-explain-uncertain"),
        RecoveryStatus::Published => fl!("portal-recovery-explain-published"),
        RecoveryStatus::Unavailable => fl!("portal-recovery-explain-unavailable"),
    }
}

pub(super) fn view(app: &Recovery) -> Element<'_, Message> {
    if let Screen::Picker(picker) = &app.screen {
        let generation = app.generation;
        return a11y::map(picker.view(), move |message| {
            Message::Picker(generation, message)
        });
    }
    let content: Element<'_, Message> = match app.screen {
        Screen::Preparing => column![
            state(fl!("portal-recovery-preparing"), 22),
            text(fl!("portal-recovery-files-stay")),
            action(
                "print-recovery-back",
                canopa_ui::direction::back_label(),
                Some(Message::Back),
                false
            )
        ]
        .spacing(16)
        .into(),
        Screen::Saving => column![
            state(fl!("portal-recovery-saving"), 22),
            text(fl!("portal-recovery-saving-hint"))
        ]
        .spacing(16)
        .into(),
        Screen::CheckingPrinters => column![
            state(fl!("portal-recovery-checking"), 22),
            text(fl!("portal-recovery-checking-hint"))
        ]
        .spacing(16)
        .into(),
        Screen::RemovingPrinter => column![
            state(fl!("portal-recovery-removing"), 22),
            text(fl!("portal-recovery-removing-hint"))
        ]
        .spacing(16)
        .into(),
        Screen::PrinterDismiss => {
            let title = app
                .printer()
                .map(printer_title)
                .unwrap_or_else(|| fl!("portal-recovery-printed-document"));
            column![
                state(fl!("portal-recovery-remove-printer-question"), 24),
                text(title).size(18),
                text(fl!("portal-recovery-remove-printer-explain")),
                text(fl!("portal-recovery-remove-printer-effect")),
                canopa_ui::direction::row([
                    action(
                        "print-recovery-keep",
                        fl!("portal-recovery-keep"),
                        Some(Message::Keep),
                        true
                    ),
                    action(
                        "print-recovery-remove",
                        fl!("portal-recovery-remove-record"),
                        Some(Message::DismissPrinter),
                        false
                    ),
                ])
                .spacing(10)
            ]
            .spacing(18)
            .into()
        }
        Screen::Dismiss => {
            let folder = app
                .item()
                .map(|item| label(&item.directory))
                .unwrap_or_default();
            column![
                state(fl!("portal-recovery-remove-work-question"), 24),
                text(fl!("portal-recovery-remove-work-explain")),
                text(folder).size(14),
                canopa_ui::direction::row([
                    action(
                        "print-recovery-keep",
                        fl!("portal-recovery-keep"),
                        Some(Message::Keep),
                        true
                    ),
                    action(
                        "print-recovery-remove",
                        fl!("portal-recovery-remove-from-list"),
                        Some(Message::Dismiss),
                        false
                    ),
                ])
                .spacing(10)
            ]
            .spacing(18)
            .into()
        }
        Screen::List => {
            let mut entries = column![].spacing(8).width(Length::Fill);
            for (index, item) in app.items.iter().enumerate() {
                let path = PathBuf::from(std::ffi::OsString::from_vec(item.destination.clone()));
                let title = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| fl!("portal-recovery-printed-file"));
                let selected = app.selected.as_ref() == Some(&item.id);
                entries = entries.push(entry(
                    &item.id,
                    (index, app.items.len()),
                    title,
                    vec![(status(item.status), 12)],
                    selected,
                    app.editable().then(|| Message::Select(item.id.clone())),
                ));
            }
            let details: Element<'_, Message> = if let Some(item) = app.item() {
                column![
                    text(status(item.status)).size(22),
                    text(explanation(item.status)),
                    text(fl!("portal-recovery-original-destination")).size(13),
                    text(label(&item.destination)).size(14),
                    confirm(
                        "print-recovery-save",
                        fl!("portal-recovery-save-document"),
                        (app.editable() && available(item, RecoveryBody::Document))
                            .then_some(Message::Save(RecoveryBody::Document)),
                    ),
                    action(
                        "print-recovery-save-displaced",
                        fl!("portal-recovery-save-displaced"),
                        (app.editable() && available(item, RecoveryBody::Displaced))
                            .then_some(Message::Save(RecoveryBody::Displaced)),
                        false
                    ),
                    text(fl!("portal-recovery-displaced-hint")).size(13),
                    text(fl!(
                        "portal-recovery-size-limit",
                        size = canopa_i18n::format::size(128 * 1024 * 1024)
                    ))
                    .size(13),
                    text(fl!("portal-recovery-retained-folder")).size(13),
                    text(label(&item.directory)).size(14),
                    canopa_ui::direction::row([
                        action(
                            "print-recovery-folder",
                            fl!("portal-recovery-open-folder"),
                            app.editable().then_some(Message::OpenFolder),
                            false
                        ),
                        action(
                            "print-recovery-ask-remove",
                            fl!("portal-recovery-remove-from-list-ellipsis"),
                            (app.editable() && dismissible(item)).then_some(Message::AskDismiss),
                            false
                        ),
                    ])
                    .spacing(8)
                ]
                .spacing(12)
                .width(Length::Fill)
                .into()
            } else {
                column![
                    state(
                        if app.busy {
                            fl!("portal-recovery-loading")
                        } else if app.error.is_some() || app.file_load_error.is_some() {
                            fl!("portal-recovery-unavailable")
                        } else {
                            fl!("portal-recovery-empty")
                        },
                        18
                    ),
                    dialog_ui::detail(
                        if app.busy || app.error.is_some() || app.file_load_error.is_some() {
                            String::new()
                        } else {
                            fl!("portal-recovery-empty-hint")
                        }
                    )
                ]
                .spacing(12)
                .into()
            };
            // Embedded scrollbars reserve width instead of covering path text.
            let details = container(details)
                .padding(16)
                .width(Length::Fill)
                .style(dialog_ui::card);
            let file_body: Element<'_, Message> = if app.items.is_empty() {
                scrollable(details)
                    .style(canopa_ui::scrollbar)
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            } else {
                canopa_ui::direction::row([
                    semantic(
                        Node::list(fl!("portal-recovery-title")).key("print-recovery-list"),
                        scrollable(entries).spacing(6).width(Length::FillPortion(2)),
                    ),
                    scrollable(details)
                        .spacing(6)
                        .width(Length::FillPortion(3))
                        .into(),
                ])
                .spacing(16)
                .height(Length::Fill)
                .into()
            };
            let body = if app.tab == Tab::Printers {
                printer_body(app)
            } else {
                file_body
            };
            let tab = |key, view, label: String| {
                let message = app.editable().then_some(Message::Tab(view));
                dialog_ui::semantic_tab(key, label, app.tab == view, message)
            };
            let tabs = semantic(
                Node::tab_list(fl!("portal-recovery-title")).key("print-recovery-tabs"),
                canopa_ui::direction::row([
                    tab(
                        "print-recovery-files",
                        Tab::Files,
                        fl!("portal-recovery-files-tab", count = app.items.len()),
                    ),
                    tab(
                        "print-recovery-printers",
                        Tab::Printers,
                        fl!("portal-recovery-printers-tab", count = app.printers.len()),
                    ),
                ])
                .spacing(8),
            );
            let mut layout = column![
                canopa_ui::direction::row([
                    semantic(
                        Node::heading(fl!("portal-recovery-title"), 1),
                        dialog_ui::heading(fl!("portal-recovery-title")).width(Length::Fill),
                    ),
                    action(
                        "print-recovery-refresh",
                        fl!("portal-print-refresh"),
                        app.editable().then_some(Message::Refresh),
                        false
                    ),
                ])
                .spacing(10),
                tabs,
                body
            ]
            .spacing(18);
            let load_error = if app.tab == Tab::Printers {
                &app.printer_load_error
            } else {
                &app.file_load_error
            };
            for (key, error) in [
                ("print-recovery-load-error", load_error),
                ("print-recovery-error", &app.error),
            ] {
                if let Some(error) = error {
                    layout = layout.push(semantic(Node::alert(error).key(key), text(error)));
                }
            }
            if let Some(notice) = &app.notice {
                layout = layout.push(semantic(
                    Node::status(notice).key("print-recovery-notice"),
                    text(notice),
                ));
            }
            return dialog_ui::frame(
                container(layout)
                    .padding([20, 24])
                    .width(Length::Fill)
                    .height(Length::Fill),
                dialog_ui::footer([action(
                    "print-recovery-close",
                    fl!("portal-close"),
                    Some(Message::Close),
                    false,
                )]),
            );
        }
        Screen::Picker(_) => unreachable!(),
    };
    container(content)
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(dialog_ui::surface)
        .into()
}

fn printer_title(item: &PrinterRecoveryItem) -> String {
    if item.title.trim().is_empty() {
        fl!("portal-recovery-printed-document")
    } else {
        item.title.clone()
    }
}

fn printer_status(status: PrinterRecoveryStatus) -> String {
    match status {
        PrinterRecoveryStatus::Busy => fl!("portal-recovery-status-busy"),
        PrinterRecoveryStatus::Unconfirmed => fl!("portal-recovery-printer-unconfirmed"),
        PrinterRecoveryStatus::Accepted => fl!("portal-recovery-printer-accepted"),
        PrinterRecoveryStatus::Unavailable => fl!("portal-recovery-printer-unavailable"),
    }
}

fn printer_explanation(status: PrinterRecoveryStatus) -> String {
    match status {
        PrinterRecoveryStatus::Busy => fl!("portal-recovery-printer-explain-busy"),
        PrinterRecoveryStatus::Unconfirmed => fl!("portal-recovery-printer-explain-unconfirmed"),
        PrinterRecoveryStatus::Accepted => fl!("portal-recovery-printer-explain-accepted"),
        PrinterRecoveryStatus::Unavailable => fl!("portal-recovery-printer-explain-unavailable"),
    }
}

fn printer_body(app: &Recovery) -> Element<'_, Message> {
    let mut entries = column![].spacing(8).width(Length::Fill);
    for (index, item) in app.printers.iter().enumerate() {
        entries = entries.push(entry(
            &item.id,
            (index, app.printers.len()),
            printer_title(item),
            vec![
                (item.destination.queue.clone(), 13),
                (printer_status(item.status), 12),
            ],
            app.selected_printer.as_ref() == Some(&item.id),
            app.editable()
                .then(|| Message::SelectPrinter(item.id.clone())),
        ));
    }
    let mut details = column![].spacing(12).width(Length::Fill);
    if let Some(item) = app.printer() {
        let destination = match &item.destination.instance {
            Some(instance) => format!("{} / {}", item.destination.queue, instance),
            None => item.destination.queue.clone(),
        };
        details = details
            .push(text(printer_status(item.status)).size(22))
            .push(text(printer_title(item)).size(18))
            .push(text(printer_explanation(item.status)))
            .push(text(fl!("portal-recovery-printer")).size(13))
            .push(text(destination))
            .push(text(fl!("portal-recovery-server")).size(13))
            .push(text(&item.server).size(14))
            .push(
                text(
                    item.job
                        .map(|id| fl!("portal-recovery-job", id = id.to_string()))
                        .unwrap_or_else(|| fl!("portal-recovery-job-unknown")),
                )
                .size(14),
            )
            .push(action(
                "print-recovery-ask-remove",
                fl!("portal-recovery-remove-record-ellipsis"),
                (app.editable() && item.dismissible()).then_some(Message::AskPrinterDismiss),
                false,
            ));
    } else {
        details = details
            .push(state(
                if app.busy {
                    fl!("portal-recovery-printers-loading")
                } else if app.printer_load_error.is_some() {
                    fl!("portal-recovery-printers-unavailable")
                } else {
                    fl!("portal-recovery-printers-empty")
                },
                18,
            ))
            .push(dialog_ui::detail(
                if app.busy || app.printer_load_error.is_some() {
                    String::new()
                } else {
                    fl!("portal-recovery-printers-empty-hint")
                },
            ));
    }
    if !app.printers.is_empty() {
        details = details
            .push(text(fl!("portal-recovery-check-all")).size(18))
            .push(text(fl!("portal-recovery-check-all-hint")))
            .push(confirm(
                "print-recovery-check",
                fl!("portal-recovery-check-cleanup"),
                (app.editable() && !app.printers.is_empty() && app.printer_load_error.is_none())
                    .then_some(Message::CheckPrinters),
            ))
            .push(text(fl!("portal-recovery-record-limit", count = 16)).size(13));
    }
    let details = container(details)
        .padding(16)
        .width(Length::Fill)
        .style(dialog_ui::card);
    if app.printers.is_empty() {
        return scrollable(details)
            .style(canopa_ui::scrollbar)
            .height(Length::Fill)
            .width(Length::Fill)
            .into();
    }
    canopa_ui::direction::row([
        semantic(
            Node::list(fl!("portal-recovery-title")).key("print-recovery-list"),
            scrollable(entries).spacing(6).width(Length::FillPortion(2)),
        ),
        scrollable(details)
            .spacing(6)
            .width(Length::FillPortion(3))
            .into(),
    ])
    .spacing(22)
    .height(Length::Fill)
    .into()
}
