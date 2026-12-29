//! The Windows page: the layout of the scrolling columns, and the applications
//! whose windows open in their own way. Niri takes each choice at once.
use super::{Message, State, kit, pick, semantic, settings_group, sized_pick, task};
use crate::{
    niri::{ApplicationRule, Opening},
    registry::{Document, Page},
    storage::Snapshot,
};
use canopa_assets::{
    DecoderAllocation, FileAccess, Formats, RasterBatch, RasterBudget, RasterPolicy,
    icons::{IconQuery, IconResolver},
    svg,
};
use canopa_ui::{accessibility::Node, direction};
use iced::{
    Alignment, Element, Length, Task,
    widget::{image, space, text},
};
use std::{collections::HashMap, path::PathBuf};

const ICON_SIZE: u32 = 26;
const ICON_PIXELS: u32 = 64;
const OPENING_WIDTH: f32 = 150.0;

/// An installed application that opens windows of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct App {
    name: String,
    /// The app ids its windows can have: its desktop file ID, and
    /// `StartupWMClass` when that differs.
    ids: Vec<String>,
    icon: Option<String>,
}

/// The installed applications, and the icons of those with a rule by their
/// first app id.
#[derive(Clone, Debug, Default)]
pub(super) struct Installed {
    apps: Vec<App>,
    icons: HashMap<String, image::Handle>,
}

#[derive(Default)]
pub(super) struct Applications {
    rules: Vec<ApplicationRule>,
    installed: Option<Installed>,
}

#[derive(Clone, Debug)]
pub(super) enum Edit {
    Installed(Result<Installed, String>),
    /// How this application's windows open; `None` follows the layout.
    Open(Vec<String>, Option<Opening>),
    Stored(Result<Vec<ApplicationRule>, String>),
}

fn edit(edit: Edit) -> Message {
    Message::Windows(edit)
}

impl App {
    fn owns(&self, rule: &ApplicationRule) -> bool {
        self.ids
            .iter()
            .any(|id| rule.ids.iter().any(|other| other.eq_ignore_ascii_case(id)))
    }
}

/// Read the applications and the icons `rules` need. Reads files: call it on
/// a worker.
fn installed(rules: &[ApplicationRule], foreground: [u8; 3]) -> anyhow::Result<Installed> {
    let mut apps: Vec<_> = canopa_apps::discover_installed_applications()?
        .into_iter()
        .filter(|app| !app.terminal)
        .map(|app| {
            let mut ids = vec![app.id.trim_end_matches(".desktop").to_owned()];
            if let Some(class) = app.startup_wm_class
                && !class.eq_ignore_ascii_case(&ids[0])
            {
                ids.push(class);
            }
            App {
                name: app.name,
                ids,
                icon: app.icon,
            }
        })
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    let icons = rules
        .iter()
        .filter_map(|rule| {
            let app = apps.iter().find(|app| app.owns(rule))?;
            let icon = icon(app.icon.as_deref()?, foreground)?;
            Some((rule.ids.first()?.clone(), icon))
        })
        .collect();
    Ok(Installed { apps, icons })
}

fn icon(name: &str, foreground: [u8; 3]) -> Option<image::Handle> {
    const BYTES: usize = 8 * 1024 * 1024;
    let path = if name.starts_with('/') {
        PathBuf::from(name)
    } else {
        IconResolver::system().resolve(
            &IconQuery {
                scale: 2,
                ..IconQuery::new(&[name.to_owned()], ICON_SIZE as u16)
            },
            &|| false,
        )?
    };
    let raster = RasterBatch::new(
        RasterPolicy {
            max_encoded_bytes: BYTES,
            max_dimension: 2048,
            max_pixels: 2048 * 2048,
            decoder_allocation: DecoderAllocation::IncludingOutput(32 * 1024 * 1024),
            formats: Formats::EnabledRasterCodecs,
            file_access: FileAccess::Follow,
            apply_orientation: false,
            thumbnail: Some(ICON_PIXELS),
        },
        RasterBudget {
            file_attempts: 1,
            encoded_bytes: BYTES,
            pixel_bytes: 2048 * 2048 * 4,
        },
        &|| false,
    )
    .load_image_or_svg(
        &path,
        &svg::Policy {
            max_encoded_bytes: BYTES,
            max_dimension: 2048,
            max_pixels: 2048 * 2048,
            output_side: ICON_PIXELS,
            foreground,
        },
    )?;
    Some(canopa_ui::icons::handle(raster))
}

fn openings() -> Vec<(Opening, String)> {
    Opening::ALL
        .into_iter()
        .map(|opening| {
            let label = match opening {
                Opening::Third => fl!("settings-window-width-third"),
                Opening::Half => fl!("settings-window-width-half"),
                Opening::TwoThirds => fl!("settings-window-width-two-thirds"),
                Opening::Maximized => fl!("settings-window-opening-maximized"),
                Opening::Floating => fl!("settings-window-opening-floating"),
            };
            (opening, label)
        })
        .collect()
}

impl State {
    /// Read the layout, the rules and the applications.
    pub(super) fn windows_opened(&mut self) -> Task<Message> {
        self.window_layout = Self::load_window_layout(&self.paths);
        self.windows.rules = Snapshot::load(self.paths.niri())
            .map(|source| crate::niri::application_rules(&source))
            .unwrap_or_default();
        self.load_window_applications()
    }

    fn load_window_applications(&self) -> Task<Message> {
        let rules = self.windows.rules.clone();
        let canopa_theme::Rgb(r, g, b) = self.personal.value.values.appearance.palette().text;
        task(
            move || installed(&rules, [r, g, b]),
            |found| edit(Edit::Installed(found)),
        )
    }

    pub(super) fn windows_edit(&mut self, change: Edit) -> Task<Message> {
        match change {
            Edit::Installed(found) => self.windows.installed = Some(found.unwrap_or_default()),
            Edit::Open(ids, opening) if !self.busy && self.trial.is_none() => {
                if matches!(&self.shortcuts, Some(Ok(editor)) if editor.dirty()) {
                    self.notice = fl!("settings-compositor-motion-unsaved-shortcuts");
                    return Task::none();
                }
                self.busy = true;
                self.notice.clear();
                let paths = self.paths.clone();
                return task(
                    move || crate::niri::set_application_rule(&paths, ids, opening),
                    |stored| edit(Edit::Stored(stored)),
                );
            }
            Edit::Open(..) => {}
            Edit::Stored(result) => {
                self.busy = false;
                match result {
                    Ok(rules) => {
                        self.windows.rules = rules;
                        self.document_saved(Page::Windows, Document::Niri, None);
                        return self.load_window_applications();
                    }
                    Err(error) => self.notice = error,
                }
            }
        }
        Task::none()
    }

    pub(super) fn windows_view(&self) -> Element<'_, Message> {
        let layout = settings_group(fl!("settings-window-layout"), self.window_layout_view());
        if self.window_layout.is_none() {
            return layout;
        }
        iced::widget::column![
            layout,
            super::noted_group(
                fl!("settings-window-applications"),
                self.window_applications(),
                [fl!("settings-window-applications-note")],
            ),
        ]
        .spacing(28)
        .into()
    }

    fn window_applications(&self) -> Element<'_, Message> {
        let installed = self.windows.installed.as_ref();
        let apps = installed.map_or(&[][..], |installed| &installed.apps);
        let mut rows: Vec<Element<'_, Message>> = self
            .windows
            .rules
            .iter()
            .map(|rule| {
                let key = rule.ids.first().map_or("", String::as_str);
                let name = apps
                    .iter()
                    .find(|app| app.owns(rule))
                    .map_or(key, |app| app.name.as_str())
                    .to_owned();
                let icon: Element<'_, Message> =
                    match installed.and_then(|installed| installed.icons.get(key)) {
                        Some(handle) => image(handle.clone())
                            .width(ICON_SIZE)
                            .height(ICON_SIZE)
                            .into(),
                        None => space().width(ICON_SIZE).height(ICON_SIZE).into(),
                    };
                let ids = rule.ids.clone();
                let controls = direction::row([
                    sized_pick(
                        format!("settings-window-opening-{key}"),
                        openings(),
                        Some(rule.opening),
                        OPENING_WIDTH,
                        move |opening| edit(Edit::Open(ids.clone(), Some(opening))),
                    ),
                    self.action(
                        format!("settings-window-remove-{key}"),
                        fl!("settings-input-layout-remove"),
                        Some(edit(Edit::Open(rule.ids.clone(), None))),
                        false,
                    ),
                ])
                .spacing(8)
                .align_y(Alignment::Center);
                semantic(
                    Node::group(name.clone()),
                    direction::row([icon, kit::row(name, None, controls)])
                        .spacing(12)
                        .align_y(Alignment::Center)
                        .width(Length::Fill),
                )
            })
            .collect();
        let others: Vec<_> = apps
            .iter()
            .filter(|app| !self.windows.rules.iter().any(|rule| app.owns(rule)))
            .map(|app| (app.ids.clone(), app.name.clone()))
            .collect();
        rows.push(kit::row(
            fl!("settings-window-applications-add"),
            None,
            super::hinted_pick(
                "settings-window-applications-add",
                others,
                None,
                fl!("settings-window-applications-choose"),
                |ids| edit(Edit::Open(ids, Some(Opening::TwoThirds))),
            ),
        ));
        kit::rows(rows)
    }

    /// Gaps, centering and the width of new columns, applied to Niri at once.
    fn window_layout_view(&self) -> Element<'_, Message> {
        use crate::niri::{CenterColumn, ColumnWidth, WindowBar, WindowLayout};
        let layout = match &self.window_layout {
            None => {
                return text(fl!("settings-motion-needs-session"))
                    .size(13)
                    .style(canopa_ui::muted)
                    .into();
            }
            Some(Err(error)) => {
                return text(error.clone()).size(13).style(canopa_ui::muted).into();
            }
            Some(Ok(layout)) => *layout,
        };
        let current = layout.unwrap_or(WindowLayout::SHIPPED);
        let gaps = WindowLayout::GAPS
            .into_iter()
            .map(|gaps| {
                let label = match gaps {
                    0 => fl!("settings-window-gaps-none"),
                    6 => fl!("settings-window-gaps-small"),
                    12 => fl!("settings-window-gaps-medium"),
                    16 => fl!("settings-window-gaps-comfortable"),
                    _ => fl!("settings-window-gaps-large"),
                };
                (gaps, label)
            })
            .collect();
        let center = CenterColumn::ALL
            .into_iter()
            .map(|center| {
                let label = match center {
                    CenterColumn::Never => fl!("settings-window-center-never"),
                    CenterColumn::OnOverflow => fl!("settings-window-center-on-overflow"),
                    CenterColumn::Always => fl!("settings-window-center-always"),
                };
                (center, label)
            })
            .collect();
        let width = ColumnWidth::ALL
            .into_iter()
            .map(|width| {
                let label = match width {
                    ColumnWidth::Third => fl!("settings-window-width-third"),
                    ColumnWidth::Half => fl!("settings-window-width-half"),
                    ColumnWidth::TwoThirds => fl!("settings-window-width-two-thirds"),
                    ColumnWidth::Full => fl!("settings-window-width-full"),
                };
                (width, label)
            })
            .collect();
        let bar = WindowBar::ALL
            .into_iter()
            .map(|bar| {
                let label = match bar {
                    WindowBar::Always => fl!("settings-window-bar-always"),
                    WindowBar::OnDemand => fl!("settings-window-bar-on-demand"),
                    WindowBar::Off => fl!("settings-window-bar-off"),
                };
                (bar, label)
            })
            .collect();
        // Niri takes these at once, unlike the rest of the page.
        let labelled =
            |label: String, control: Element<'static, Message>| kit::row(label, None, control);
        let mut content = vec![
            labelled(
                fl!("settings-window-gaps"),
                pick(
                    "settings-window-gaps",
                    gaps,
                    Some(current.gaps),
                    move |gaps| Message::WindowLayout(Some(WindowLayout { gaps, ..current })),
                ),
            ),
            labelled(
                fl!("settings-window-center"),
                pick(
                    "settings-window-center",
                    center,
                    Some(current.center),
                    move |center| Message::WindowLayout(Some(WindowLayout { center, ..current })),
                ),
            ),
            labelled(
                fl!("settings-window-width"),
                pick(
                    "settings-window-width",
                    width,
                    Some(current.width),
                    move |width| Message::WindowLayout(Some(WindowLayout { width, ..current })),
                ),
            ),
            kit::row(
                fl!("settings-window-bar"),
                Some(fl!("settings-window-bar-detail")),
                pick("settings-window-bar", bar, Some(current.bar), move |bar| {
                    Message::WindowLayout(Some(WindowLayout { bar, ..current }))
                }),
            ),
        ];
        if layout.is_some() {
            content.push(self.action(
                "settings-button-window-layout-reset",
                fl!("settings-window-layout-reset"),
                Some(Message::WindowLayout(None)),
                false,
            ));
        }
        kit::rows(content)
    }
}
