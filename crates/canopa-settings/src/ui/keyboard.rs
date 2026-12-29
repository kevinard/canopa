//! The layouts and special keys of the Keyboard & pointer page.
use super::{Message, State, kit, text};
use crate::{
    input::Input,
    keyboard_layouts::{self, Choice, Layout},
};
use canopa_ui::direction;
use iced::{Alignment, Element, Length};

/// Layouts shown for a search, at most.
const MATCHES: usize = 6;

fn id(layout: &Layout) -> String {
    format!("{}-{}", layout.code, layout.variant)
}

impl State {
    /// One row per layout by name, one that adds another, and the keys that
    /// XKB options change. The codes stay editable below.
    pub(super) fn layout_rows<'a>(&self, input: &'a Input) -> Vec<Element<'a, Message>> {
        let layouts = keyboard_layouts::list(&input.layouts, &input.variants);
        let single = layouts.len() <= 1;
        let mut rows: Vec<Element<'a, Message>> = layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| {
                let mut row = vec![text(layout.name()).into()];
                // The first layout is the one in use at login.
                if index == 0 {
                    row.push(kit::badge(fl!("settings-input-layout-first")));
                }
                let mut row = vec![
                    direction::row(row)
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .width(Length::Fill)
                        .into(),
                ];
                let id = id(layout);
                if index > 0 {
                    let mut first = layouts.clone();
                    first[..=index].rotate_right(1);
                    row.push(self.treated_action(
                        format!("settings-input-layout-default-{id}"),
                        fl!("settings-input-layout-make-default"),
                        Some(Message::InputLayouts(first)),
                        kit::Treatment::Flat,
                    ));
                }
                // The only layout cannot be removed.
                if !single {
                    let mut remaining = layouts.clone();
                    remaining.remove(index);
                    row.push(self.treated_action(
                        format!("settings-input-layout-remove-{id}"),
                        fl!("settings-input-layout-remove"),
                        Some(Message::InputLayouts(remaining)),
                        kit::Treatment::Destructive,
                    ));
                }
                direction::row(row)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
            })
            .collect();
        rows.push(kit::row(
            fl!("settings-input-layouts-add-label"),
            single.then(|| fl!("settings-input-layout-only")),
            super::bare_field(
                "settings-input-layout-search",
                fl!("settings-input-layouts-add-label"),
                &fl!("settings-input-layouts-search"),
                &self.layout_query,
                Message::LayoutSearch,
                Length::Fixed(kit::PICK_WIDTH),
            ),
        ));
        let found: Vec<_> = keyboard_layouts::search(&self.layout_query)
            .into_iter()
            .filter(|(layout, _)| !layouts.contains(layout))
            .take(MATCHES)
            .collect();
        if found.is_empty() && !self.layout_query.trim().is_empty() {
            rows.push(kit::caption(fl!("settings-input-layouts-none")));
        }
        for (layout, name) in found {
            let mut with = layouts.clone();
            with.push(layout.clone());
            rows.push(kit::row(
                name.clone(),
                None,
                self.action(
                    format!("settings-input-layout-add-{}", id(layout)),
                    fl!("settings-input-layout-add"),
                    Some(Message::InputLayouts(with)),
                    false,
                ),
            ));
        }
        // With one layout there is nothing to switch.
        if !single || Choice::Switch.chosen(&input.options).is_some() {
            rows.push(option_row(Choice::Switch, &input.options));
        }
        rows.push(option_row(Choice::Compose, &input.options));
        rows.push(option_row(Choice::CapsLock, &input.options));
        rows
    }
}

/// A list of what the keys of `choice` can do.
fn option_row<'a>(choice: Choice, options: &'a str) -> Element<'a, Message> {
    let (id, title, description) = match choice {
        Choice::Switch => ("switch", fl!("settings-input-switch"), None),
        Choice::Compose => (
            "compose",
            fl!("settings-input-compose"),
            Some(fl!("settings-input-compose-hint")),
        ),
        Choice::CapsLock => ("caps", fl!("settings-input-caps"), None),
    };
    let chosen = choice.chosen(options);
    let mut listed = vec![(
        None,
        match choice {
            Choice::Switch | Choice::Compose => fl!("settings-input-key-none"),
            Choice::CapsLock => fl!("settings-input-caps-unchanged"),
        },
    )];
    listed.extend(
        choice
            .codes()
            .iter()
            .map(|code| (Some((*code).to_owned()), option_label(code))),
    );
    // One set by its code stays listed.
    if let Some(code) = chosen
        && !choice.codes().contains(&code)
    {
        listed.push((Some(code.to_owned()), keyboard_layouts::option_name(code)));
    }
    kit::row(
        title,
        description,
        super::pick(
            format!("settings-input-option-{id}"),
            listed,
            Some(chosen.map(str::to_owned)),
            move |code| Message::InputText(2, choice.with(options, code.as_deref())),
        ),
    )
}

fn option_label(code: &str) -> String {
    match code {
        "grp:alt_shift_toggle" => fl!("settings-input-keys-alt-shift"),
        "grp:ctrl_shift_toggle" => fl!("settings-input-keys-ctrl-shift"),
        "grp:shifts_toggle" => fl!("settings-input-keys-shifts"),
        "grp:toggle" | "compose:ralt" => fl!("settings-input-key-right-alt"),
        "grp:caps_toggle" | "compose:caps" => fl!("settings-input-caps-unchanged"),
        "grp:menu_toggle" | "compose:menu" => fl!("settings-input-key-menu"),
        "compose:rctrl" => fl!("settings-input-key-right-ctrl"),
        "compose:rwin" => fl!("settings-input-key-right-super"),
        "caps:escape_shifted_capslock" => fl!("settings-input-caps-also-escape"),
        "caps:escape" => fl!("settings-key-escape"),
        "ctrl:nocaps" => fl!("settings-key-ctrl"),
        "caps:backspace" => fl!("settings-key-backspace"),
        "caps:swapescape" => fl!("settings-input-caps-swap-escape"),
        "caps:none" => fl!("settings-input-caps-nothing"),
        _ => keyboard_layouts::option_name(code),
    }
}
