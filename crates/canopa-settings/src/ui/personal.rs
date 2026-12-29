//! The font, theme and lock screen choices of the Personalization page.
//!
//! Fonts and the lock screen's choices belong to the page's draft and wait for
//! Save. The icon and cursor themes apply at once, each in its owner's file.
use super::{Message, State, focus, kit, semantic, settings_group, task, users};
use crate::{input::Cursor, themes};
use canopa_ui::{accessibility::Node, direction};
use iced::{
    Alignment, Element, Font, Length, Task,
    widget::{column, container, image, row, space, text},
};
use std::path::PathBuf;

/// Fonts listed at once; the search finds the others.
const MATCHES: usize = 8;
const SAMPLE: &str = "Aa Bb 123";
/// The side of a theme's drawings, and of the lock screen's picture.
const DRAWING: f32 = 28.0;
const PICTURE: f32 = 40.0;

/// Which font a list chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Interface,
    Monospace,
    Lock,
}

/// Which lock screen text a pattern formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clock {
    Time,
    Date,
}

impl Clock {
    /// The patterns offered besides the region's own format.
    fn presets(self) -> &'static [&'static str] {
        match self {
            Self::Time => &["%H:%M", "%-I:%M\u{a0}%p"],
            Self::Date => &[
                "%A %-d %B",
                "%a %-d %b",
                "%-d %B %Y",
                "%d/%m/%Y",
                "%Y-%m-%d",
            ],
        }
    }

    /// `pattern` applied to the current time, unless it is not valid.
    fn example(self, pattern: &str) -> Option<String> {
        use canopa_i18n::format;
        let now = chrono::Local::now();
        if pattern.is_empty() {
            return Some(match self {
                Self::Time => format::time(now.time()),
                Self::Date => {
                    format::weekday_month_day_with(now.date_naive(), format::Length::Long)
                }
            });
        }
        chrono::format::StrftimeItems::new(pattern)
            .all(|item| !matches!(item, chrono::format::Item::Error))
            .then(|| format::pattern(&now, pattern))
    }
}

/// How a clock or date is formatted, as its list offers it.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Format {
    Region,
    Preset(&'static str),
    Custom,
}

#[derive(Clone, Debug)]
pub(super) enum Edit {
    /// Show or hide a font's list.
    List(Slot),
    Query(String),
    /// Choose a font; `None` follows the default the list names.
    Font(Slot, Option<String>),
    ThemesRead(Box<Installed>),
    Icons(String),
    IconsStored(Result<String, String>),
    Format(Clock, Format),
    Pattern(Clock, String),
    ChoosePicture,
    /// A picture for the lock screen; `None` uses the account's.
    Picture(Option<PathBuf>),
    PictureChosen(Result<Option<PathBuf>, String>),
    PictureRead(Option<image::Handle>),
}

pub(super) fn edit(edit: Edit) -> Message {
    Message::PersonalForm(edit)
}

/// An installed theme with its drawings ready to show.
#[derive(Clone, Debug)]
pub(super) struct Theme {
    id: String,
    name: String,
    drawings: Vec<image::Handle>,
}

#[derive(Clone, Debug)]
pub(super) struct Installed {
    icons: Vec<Theme>,
    cursors: Vec<Theme>,
    default_cursor: Option<image::Handle>,
    /// The icon theme in use.
    icon_theme: Option<String>,
    /// Font families, and whether they are fixed-width.
    fonts: Vec<(&'static str, bool)>,
}

impl Installed {
    fn read(foreground: [u8; 3]) -> Self {
        let themes = themes::installed(foreground);
        let ready = |themes: Vec<themes::Theme>| {
            themes
                .into_iter()
                .map(|theme| Theme {
                    id: theme.id,
                    name: theme.name,
                    drawings: theme
                        .samples
                        .into_iter()
                        .map(canopa_ui::icons::handle)
                        .collect(),
                })
                .collect()
        };
        Self {
            icons: ready(themes.icons),
            cursors: ready(themes.cursors),
            default_cursor: themes.default_cursor.map(canopa_ui::icons::handle),
            icon_theme: themes::icon_theme(),
            fonts: canopa_ui::text_families(),
        }
    }
}

/// What the page shows besides its draft.
#[derive(Default)]
pub(super) struct PersonalForms {
    /// The font list that is open, and its search.
    list: Option<Slot>,
    query: String,
    /// `None` until read.
    themes: Option<Installed>,
    /// Formats typed as patterns although a preset has the same one.
    custom_time: bool,
    custom_date: bool,
    /// The lock screen's picture as last read.
    picture: Option<image::Handle>,
}

impl PersonalForms {
    fn custom(&mut self, clock: Clock) -> &mut bool {
        match clock {
            Clock::Time => &mut self.custom_time,
            Clock::Date => &mut self.custom_date,
        }
    }
    /// The draft was read again: show its formats as presets where they match.
    pub(super) fn reset(&mut self) {
        self.custom_time = false;
        self.custom_date = false;
    }
}

/// The picture the lock screen shows: its own, or the account's as
/// `canopa-lock` looks it up.
fn read_picture(own: Option<PathBuf>) -> Option<image::Handle> {
    if let Some(own) = own {
        return users::decode_picture(&own);
    }
    let account = std::env::var("USER")
        .ok()
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .map(|name| PathBuf::from("/var/lib/AccountsService/icons").join(name));
    let face = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".face"));
    account
        .into_iter()
        .chain(face)
        .find_map(|path| users::decode_picture(&path))
}

impl State {
    /// Read what the page shows from the system: the themes installed and in
    /// use, and the lock screen's picture.
    pub(super) fn personal_opened(&mut self) -> Task<Message> {
        self.personal_forms.list = None;
        let canopa_theme::Rgb(r, g, b) = self.personal.value.values.appearance.palette().text;
        Task::batch([
            task(
                move || Ok(Installed::read([r, g, b])),
                |themes| match themes {
                    Ok(themes) => edit(Edit::ThemesRead(Box::new(themes))),
                    Err(_) => Message::Noop,
                },
            ),
            self.read_lock_picture(),
        ])
    }

    pub(super) fn read_lock_picture(&self) -> Task<Message> {
        let own = self.personal.value.values.lock.avatar.clone();
        task(
            move || Ok(read_picture(own)),
            |picture| edit(Edit::PictureRead(picture.ok().flatten())),
        )
    }

    pub(super) fn personal_edit(&mut self, change: Edit) -> Task<Message> {
        let forms = &mut self.personal_forms;
        let values = &mut self.personal.value.values;
        match change {
            Edit::List(slot) => {
                forms.query.clear();
                if forms.list == Some(slot) {
                    forms.list = None;
                } else {
                    forms.list = Some(slot);
                    return iced::widget::operation::focus("settings-font-search");
                }
            }
            Edit::Query(query) => forms.query = query,
            Edit::Font(slot, family) => {
                match (slot, family) {
                    (Slot::Interface, Some(family)) => values.set_interface_font(family),
                    // An interface always has a font.
                    (Slot::Interface, None) => {}
                    (Slot::Monospace, family) => values.set_monospace_font(family),
                    (Slot::Lock, family) => values.lock_font = family,
                }
                forms.list = None;
                return iced::widget::operation::focus(slot.id());
            }
            Edit::ThemesRead(themes) => forms.themes = Some(*themes),
            Edit::Icons(theme) => {
                self.busy = true;
                self.notice.clear();
                return task(
                    move || themes::set_icon_theme(&theme).map(|()| theme),
                    |stored| edit(Edit::IconsStored(stored)),
                );
            }
            Edit::IconsStored(stored) => {
                self.busy = false;
                match stored {
                    Ok(theme) => {
                        if let Some(themes) = &mut forms.themes {
                            themes.icon_theme = Some(theme);
                        }
                        self.notice = fl!("settings-personal-icons-applied");
                    }
                    Err(error) => self.notice = error,
                }
            }
            Edit::Format(clock, format) => {
                *forms.custom(clock) = format == Format::Custom;
                let pattern = match clock {
                    Clock::Time => &mut values.lock.clock_format,
                    Clock::Date => &mut values.lock.date_format,
                };
                match format {
                    Format::Region => pattern.clear(),
                    Format::Preset(preset) => preset.clone_into(pattern),
                    // Something to start from.
                    Format::Custom if pattern.is_empty() => {
                        clock.presets()[0].clone_into(pattern);
                    }
                    Format::Custom => {}
                }
            }
            Edit::Pattern(clock, pattern) => {
                *forms.custom(clock) = true;
                match clock {
                    Clock::Time => values.lock.clock_format = pattern,
                    Clock::Date => values.lock.date_format = pattern,
                }
            }
            Edit::ChoosePicture => {
                self.notice.clear();
                let title = fl!("settings-users-choose-picture");
                let filter = fl!("settings-personal-wallpaper-file-filter");
                return Task::perform(
                    async move {
                        crate::network::choose_picture(&title, &filter)
                            .await
                            .map_err(|error| format!("{error:#}"))
                    },
                    |chosen| edit(Edit::PictureChosen(chosen)),
                );
            }
            Edit::PictureChosen(Ok(Some(file))) => match crate::users::check_picture(&file) {
                Ok(()) => return self.personal_edit(Edit::Picture(Some(file))),
                Err(error) => self.notice = error,
            },
            Edit::PictureChosen(Ok(None)) => {}
            Edit::PictureChosen(Err(error)) => self.notice = error,
            Edit::Picture(picture) => {
                values.lock.avatar = picture;
                return self.read_lock_picture();
            }
            Edit::PictureRead(picture) => forms.picture = picture,
        }
        Task::none()
    }

    pub(super) fn fonts_section(&self) -> Element<'_, Message> {
        let values = &self.personal.value.values;
        let monospace = values.appearance.typography().monospace.as_deref();
        settings_group(
            fl!("settings-personal-fonts"),
            kit::rows([
                self.font_row(
                    Slot::Interface,
                    fl!("settings-personal-font-interface"),
                    Some(values.interface_font()),
                    None,
                ),
                self.font_row(
                    Slot::Monospace,
                    fl!("settings-personal-font-monospace"),
                    monospace,
                    Some(fl!("settings-personal-font-system")),
                ),
            ]),
        )
    }

    /// A font drawn in itself, and a list to choose another. `default` names
    /// the choice of no font of its own.
    fn font_row<'a>(
        &'a self,
        slot: Slot,
        label: String,
        chosen: Option<&'a str>,
        default: Option<String>,
    ) -> Element<'a, Message> {
        let open = self.personal_forms.list == Some(slot);
        let font = match (slot, chosen) {
            (_, Some(name)) => canopa_ui::family(name),
            (Slot::Monospace, None) => Some(Font::MONOSPACE),
            _ => canopa_ui::family(self.personal.value.values.interface_font()),
        }
        .unwrap_or(Font::DEFAULT);
        let name = chosen
            .map(str::to_owned)
            .or_else(|| default.clone())
            .unwrap_or_default();
        let toggle = edit(Edit::List(slot));
        let button = semantic(
            Node::combo_box(label.clone(), name.clone())
                .key(slot.id())
                .expanded(open)
                .on_click(Some(toggle.clone())),
            focus::control(
                slot.id(),
                Some(toggle.clone()),
                None,
                None,
                false,
                super::styled_button(
                    direction::row([
                        text(name)
                            .width(Length::Fill)
                            .align_x(direction::text_start())
                            .wrapping(text::Wrapping::None)
                            .into(),
                        // The mark a pick list draws.
                        text(<iced::Renderer as iced::advanced::text::Renderer>::ARROW_DOWN_ICON)
                            .font(<iced::Renderer as iced::advanced::text::Renderer>::ICON_FONT)
                            .style(canopa_ui::muted)
                            .into(),
                    ])
                    .align_y(Alignment::Center),
                    Some(toggle),
                    kit::Treatment::Secondary,
                )
                .padding([5, 12])
                .width(Length::Fixed(kit::PICK_WIDTH)),
            ),
        );
        let header = kit::row(
            label.clone(),
            None,
            direction::row([text(SAMPLE).font(font).size(17).into(), button])
                .spacing(16)
                .align_y(Alignment::Center),
        );
        if !open {
            return header;
        }
        let query = self.personal_forms.query.trim().to_lowercase();
        let mut list = column![super::bare_field(
            "settings-font-search",
            fl!("settings-personal-font-search"),
            &fl!("settings-personal-font-search"),
            &self.personal_forms.query,
            |query| edit(Edit::Query(query)),
            Length::Fill,
        )]
        .spacing(2);
        if let Some(default) = default.filter(|_| query.is_empty()) {
            list = list.push(font_choice(slot, default, None, chosen.is_none()));
        }
        // The font in use first, then the others by name.
        let Some(themes) = &self.personal_forms.themes else {
            return column![
                header,
                kit::loading(fl!("settings-personal-themes-loading"))
            ]
            .spacing(10)
            .into();
        };
        let mut found: Vec<&'static str> = themes
            .fonts
            .iter()
            .filter(|(name, monospaced)| {
                (*monospaced || slot != Slot::Monospace) && name.to_lowercase().contains(&query)
            })
            .map(|(name, _)| *name)
            .collect();
        found.sort_by_key(|name| (Some(*name) != chosen, name.to_lowercase()));
        if found.is_empty() {
            list = list.push(kit::caption(fl!("settings-personal-font-none")));
        }
        let more = found.len().saturating_sub(MATCHES) as u64;
        for name in found.into_iter().take(MATCHES) {
            list = list.push(font_choice(
                slot,
                name.to_owned(),
                Some(name),
                Some(name) == chosen,
            ));
        }
        if more > 0 {
            list = list.push(kit::caption(fl!(
                "settings-personal-font-more",
                count = more
            )));
        }
        column![header, list].spacing(10).into()
    }

    pub(super) fn icons_section(&self) -> Element<'_, Message> {
        let content = match &self.personal_forms.themes {
            None => kit::loading(fl!("settings-personal-themes-loading")),
            Some(themes) if themes.icons.is_empty() => {
                kit::caption(fl!("settings-personal-icons-none"))
            }
            Some(themes) => tiles(themes.icons.iter().map(|theme| {
                let chosen = themes.icon_theme.as_ref() == Some(&theme.id);
                self.tile(
                    format!("settings-icons-{}", theme.id),
                    &theme.name,
                    &theme.drawings,
                    chosen,
                    edit(Edit::Icons(theme.id.clone())),
                )
            })),
        };
        settings_group(fl!("settings-personal-icons"), content)
    }

    pub(super) fn cursor_section(&self) -> Element<'_, Message> {
        let content = if !self.paths.active() {
            kit::caption(fl!("settings-cursor-needs-session"))
        } else if let Some(problem) = self.input_problem() {
            kit::caption(problem.to_owned())
        } else if let Some(themes) = &self.personal_forms.themes {
            let chosen = self.input.value.cursor_theme.as_deref();
            let system = self.tile(
                "settings-cursor-system".into(),
                &fl!("settings-personal-cursor-system"),
                themes.default_cursor.as_slice(),
                chosen.is_none(),
                Message::Cursor(Cursor::Theme(None)),
            );
            tiles(
                std::iter::once(system).chain(themes.cursors.iter().map(|theme| {
                    self.tile(
                        format!("settings-cursor-{}", theme.id),
                        &theme.name,
                        &theme.drawings,
                        chosen == Some(theme.id.as_str()),
                        Message::Cursor(Cursor::Theme(Some(theme.id.clone()))),
                    )
                })),
            )
        } else {
            kit::loading(fl!("settings-personal-themes-loading"))
        };
        settings_group(fl!("settings-personal-cursor"), content)
    }

    /// A theme shown by its drawings, chosen by a press.
    fn tile<'a>(
        &self,
        id: String,
        name: &str,
        drawings: &[image::Handle],
        chosen: bool,
        choose: Message,
    ) -> Element<'a, Message> {
        let choose = (!chosen).then_some(choose);
        let drawings = row(drawings.iter().map(|drawing| {
            image(drawing.clone())
                .width(DRAWING)
                .height(DRAWING)
                .content_fit(iced::ContentFit::Contain)
                .into()
        }))
        .spacing(8);
        semantic(
            Node::radio(name.to_owned(), chosen)
                .key(id.clone())
                .on_click(choose.clone()),
            focus::control(
                id,
                choose.clone(),
                None,
                None,
                true,
                super::styled_button(
                    column![
                        container(drawings).height(DRAWING),
                        text(name.to_owned())
                            .size(kit::size::CAPTION)
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(8)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
                    choose,
                    if chosen {
                        kit::Treatment::Selected
                    } else {
                        kit::Treatment::Secondary
                    },
                )
                .padding([12, 10])
                .width(Length::Fixed(TILE_WIDTH)),
            ),
        )
    }

    /// The lock screen's picture, clock, date and font.
    pub(super) fn lock_rows(&self) -> Vec<Element<'_, Message>> {
        let lock = &self.personal.value.values.lock;
        let own = lock.avatar.is_some();
        let name = std::env::var("USER").unwrap_or_default();
        let mut picture = vec![users::portrait(
            &name,
            PICTURE,
            self.personal_forms.picture.clone(),
        )];
        if own {
            picture.push(self.action(
                "settings-lock-picture-remove",
                fl!("settings-users-remove-picture"),
                Some(edit(Edit::Picture(None))),
                false,
            ));
        }
        picture.push(self.action(
            "settings-lock-picture-choose",
            fl!("settings-users-choose-picture-button"),
            Some(edit(Edit::ChoosePicture)),
            false,
        ));
        let mut rows = vec![kit::row(
            fl!("settings-personal-lock-picture"),
            Some(if own {
                fl!("settings-personal-lock-picture-own")
            } else {
                fl!("settings-personal-lock-picture-account")
            }),
            direction::row(picture)
                .spacing(8)
                .align_y(Alignment::Center),
        )];
        rows.push(self.format_row(
            Clock::Time,
            fl!("settings-personal-lock-clock"),
            &lock.clock_format,
        ));
        rows.push(self.format_row(
            Clock::Date,
            fl!("settings-personal-lock-date"),
            &lock.date_format,
        ));
        rows.push(self.font_row(
            Slot::Lock,
            fl!("settings-personal-lock-font"),
            self.personal.value.values.lock_font.as_deref(),
            Some(fl!("settings-personal-font-same")),
        ));
        rows
    }

    /// A list of formats shown by what they give, and the pattern when it is
    /// the person's own.
    fn format_row<'a>(
        &self,
        clock: Clock,
        label: String,
        pattern: &'a str,
    ) -> Element<'a, Message> {
        let (id, typed) = match clock {
            Clock::Time => ("settings-lock-clock", self.personal_forms.custom_time),
            Clock::Date => ("settings-lock-date", self.personal_forms.custom_date),
        };
        let preset = clock.presets().iter().find(|preset| **preset == pattern);
        let chosen = match preset {
            _ if typed => Format::Custom,
            _ if pattern.is_empty() => Format::Region,
            Some(preset) => Format::Preset(preset),
            None => Format::Custom,
        };
        // A region may separate the time and its period by a narrow space.
        let example = |pattern: &str| {
            clock
                .example(pattern)
                .unwrap_or_default()
                .replace('\u{202f}', "\u{a0}")
        };
        let region = example("");
        let mut options = vec![(Format::Region, region.clone())];
        // One that looks like the region's is only listed while chosen.
        options.extend(
            clock
                .presets()
                .iter()
                .map(|preset| (Format::Preset(preset), example(preset)))
                .filter(|(format, example)| *example != region || *format == chosen),
        );
        options.push((Format::Custom, fl!("settings-personal-format-custom")));
        let list = kit::row(
            label,
            (chosen == Format::Region).then(|| fl!("settings-personal-format-region")),
            super::pick(id, options, Some(chosen.clone()), move |format| {
                edit(Edit::Format(clock, format))
            }),
        );
        if chosen != Format::Custom {
            return list;
        }
        column![
            list,
            kit::row(
                fl!("settings-personal-format-pattern"),
                Some(match clock.example(pattern) {
                    Some(example) => fl!("settings-personal-format-shows", example = example),
                    None => fl!("settings-personal-format-invalid"),
                }),
                super::bare_field(
                    format!("{id}-pattern"),
                    fl!("settings-personal-format-pattern"),
                    clock.presets()[0],
                    pattern,
                    move |pattern| edit(Edit::Pattern(clock, pattern)),
                    Length::Fixed(kit::PICK_WIDTH),
                ),
            ),
        ]
        .spacing(10)
        .into()
    }
}

/// Four tiles fit beside each other in the page's column.
const TILE_WIDTH: f32 = 154.0;

fn tiles<'a>(tiles: impl Iterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    row(tiles).spacing(10).wrap().vertical_spacing(10).into()
}

impl Slot {
    fn id(self) -> &'static str {
        match self {
            Self::Interface => "settings-font-interface",
            Self::Monospace => "settings-font-monospace",
            Self::Lock => "settings-font-lock",
        }
    }
}

/// A font in a list, with a sample of it.
fn font_choice<'a>(
    slot: Slot,
    label: String,
    family: Option<&'static str>,
    chosen: bool,
) -> Element<'a, Message> {
    let choose = edit(Edit::Font(slot, family.map(str::to_owned)));
    let id = format!("{}-{}", slot.id(), family.unwrap_or("default"));
    let name = text(label.clone())
        .width(Length::Fill)
        .align_x(direction::text_start())
        .wrapping(text::Wrapping::None);
    let mark = if chosen {
        kit::glyph("check", 16.0, kit::Tint::Muted)
    } else {
        space().width(16).into()
    };
    let mut content = vec![mark, name.into()];
    if let Some(font) = family.and_then(canopa_ui::family) {
        content.push(text(SAMPLE).font(font).into());
    }
    semantic(
        Node::option(label, chosen)
            .key(id.clone())
            .on_click(Some(choose.clone())),
        focus::control(
            id,
            Some(choose.clone()),
            None,
            None,
            false,
            super::styled_button(
                direction::row(content)
                    .spacing(10)
                    .align_y(Alignment::Center),
                Some(choose),
                kit::Treatment::Flat,
            )
            .padding([6, 12])
            .width(Length::Fill),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_screen_choices_edit_the_draft() {
        let (root, mut state) = super::super::tests::fresh();
        let _ = state.update(Message::Page(crate::Page::Personal));
        let mut change = |change| {
            let _ = state.update(edit(change));
            let lock = &state.personal.value.values.lock;
            (
                lock.date_format.clone(),
                lock.avatar.clone(),
                state.personal_forms.custom_date,
                state.notice.clone(),
            )
        };
        let preset = Clock::Date.presets()[0];
        // A custom format starts from a preset and stays one while it matches.
        let (format, _, custom, _) = change(Edit::Format(Clock::Date, Format::Custom));
        assert_eq!((format.as_str(), custom), (preset, true));
        let (format, _, custom, _) = change(Edit::Pattern(Clock::Date, "%".into()));
        assert_eq!((format.as_str(), custom), ("%", true));
        assert_eq!(Clock::Date.example("%"), None);
        let (format, _, custom, _) = change(Edit::Format(Clock::Date, Format::Region));
        assert_eq!((format.as_str(), custom), ("", false));

        // The picture follows the login screen's limits.
        let file = root.path().join("notes.png");
        std::fs::write(&file, "not a picture").unwrap();
        let (_, avatar, _, notice) = change(Edit::PictureChosen(Ok(Some(file))));
        assert_eq!(avatar, None);
        assert_eq!(notice, fl!("settings-users-picture-format"));
        let file = root.path().join("me.png");
        ::image::RgbaImage::new(4, 4).save(&file).unwrap();
        let (_, avatar, _, _) = change(Edit::PictureChosen(Ok(Some(file.clone()))));
        assert_eq!(avatar, Some(file));
        assert_eq!(change(Edit::Picture(None)).1, None);
    }
}
