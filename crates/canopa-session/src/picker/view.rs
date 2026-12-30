//! The picker's window: displays above, the selected picture and its fit
//! between, pictures below.
use super::{
    ACCESSIBILITY_ROOT, APPEAR, Display, FITS, Focus, Message, Picker, Thumbnail, library,
};
use crate::background::Fit;
use canopa_ui::{
    accessibility::{Node, semantic},
    colors,
    controls::{Treatment, blend, button_style, dark, hairline, segment_track},
    direction,
};
use iced::{
    Alignment, Border, Color, Element, Font, Length, Point, Rectangle, Theme,
    font::Weight,
    widget::{
        self, button, column, container, image, pin, responsive, rule, scrollable, space, stack,
        svg, text,
    },
};
use std::{ops::Range, time::Duration};

pub(super) const GRID: &str = "wallpaper-pictures";
const PADDING: f32 = 24.;
/// Beside the grid, whose tiles carry [`FRAME`] around their pictures.
const GRID_PADDING: f32 = PADDING - FRAME;
const GAP: f32 = 10.;
/// The narrowest a tile gets before the grid loses a column.
const TILE: f32 = 172.;
pub(super) const HEADING: f32 = 32.;
/// Above the first heading, as much as the row before the next one leaves.
pub(super) const TOP: f32 = 8.;
const TILE_RADIUS: f32 = 10.;
/// Space between a tile's edge and its picture, where the selection is drawn.
const FRAME: f32 = 4.;
/// Room the picture's name and what is said about it need beside the controls;
/// with less, the controls take a row of their own.
const NAME_WIDTH: f32 = 270.;
/// The bar with its controls in one row.
const BAR_HEIGHT: f32 = 68.;
/// Between the controls of the bar.
const CONTROL_GAP: f32 = 12.;

impl Picker {
    fn semibold(&self) -> Font {
        Font {
            weight: Weight::Semibold,
            ..self.font
        }
    }
    fn stage_height(&self) -> f32 {
        // A second row of controls takes its room here, not from the pictures.
        let second = (self.bar_height() - BAR_HEIGHT).max(0.);
        ((self.size.height * 0.32).min(320.) - second)
            .max(150.)
            .round()
    }
    fn bar_height(&self) -> f32 {
        // Nothing is chosen without the service.
        if self.unavailable {
            0.
        } else if self.narrow() {
            BAR_HEIGHT + 40.
        } else {
            BAR_HEIGHT
        }
    }
    fn narrow(&self) -> bool {
        let targets = if self.names_targets() {
            self.targets_width()
        } else if self.displays.len() > 1 {
            self.button_width(&fl!("wallpaper-all-displays"))
        } else {
            0.
        };
        let controls = targets + self.fits_width() + self.button_width(&self.revert_label());
        self.size.width - 2. * PADDING < NAME_WIDTH + controls + 3. * CONTROL_GAP
    }
    fn button_width(&self, label: &str) -> f32 {
        canopa_ui::text_width(label, 14., self.font) + 28.
    }
    /// How wide a choice between these is.
    fn segments_width<'a>(&self, labels: impl Iterator<Item = &'a str>) -> f32 {
        labels
            .map(|label| canopa_ui::text_width(label, 13., self.font) + 26.)
            .sum()
    }
    fn fits_width(&self) -> f32 {
        let labels = FITS.map(fit_label);
        self.segments_width(labels.iter().map(String::as_str))
    }
    /// How wide a choice between every display and each of them is.
    fn targets_width(&self) -> f32 {
        if self.displays.len() < 2 {
            return 0.;
        }
        let names = self.displays.iter().map(|d| d.title.as_str());
        let all = fl!("wallpaper-all-displays");
        self.segments_width(std::iter::once(all.as_str()).chain(names))
    }
    pub(super) fn grid_height(&self) -> f32 {
        (self.size.height - self.stage_height() - self.bar_height() - 1.).max(0.)
    }

    /// Where each tile is in the scrolled content, in reading order. Columns
    /// are counted from the reading direction's start.
    fn tiles(&self) -> Vec<(Focus, Rectangle)> {
        let width = self.size.width - 2. * GRID_PADDING;
        let columns = ((width + GAP) / (TILE + GAP)).floor().max(2.);
        let tile = ((width - (columns - 1.) * GAP) / columns).floor();
        let height = (tile * 0.625).round();
        let mut tiles = Vec::with_capacity(self.pictures.len() + 1);
        let mut top = TOP;
        let own = std::iter::once(Focus::Add).chain((0..self.own).map(Focus::Picture));
        let installed = (self.own..self.pictures.len()).map(Focus::Picture);
        for section in [own.collect::<Vec<_>>(), installed.collect()] {
            top += HEADING;
            for (index, focus) in section.iter().enumerate() {
                let (row, column) = (index / columns as usize, index % columns as usize);
                tiles.push((
                    *focus,
                    Rectangle {
                        x: column as f32 * (tile + GAP),
                        y: top + row as f32 * (height + GAP),
                        width: tile,
                        height,
                    },
                ));
            }
            top += section.len().div_ceil(columns as usize) as f32 * (height + GAP);
        }
        tiles
    }
    /// Where the grid can be scrolled to without cutting a row or a heading.
    pub(super) fn stops(&self) -> Vec<f32> {
        let mut tiles = self.tiles();
        tiles.dedup_by_key(|(_, tile)| tile.y);
        let heads = |focus| matches!(focus, Focus::Add) || focus == Focus::Picture(self.own);
        let above = |focus| if heads(focus) { HEADING } else { GAP };
        tiles
            .into_iter()
            .map(|(focus, tile)| tile.y - above(focus))
            .map(|top| if top <= TOP { 0. } else { top })
            .collect()
    }
    pub(super) fn content_height(&self) -> f32 {
        let last = self.tiles().last().map(|(_, tile)| tile.y + tile.height);
        last.unwrap_or(0.) + PADDING
    }
    pub(super) fn focused_tile(&self) -> Option<Rectangle> {
        self.tile_of(self.focus)
    }
    pub(super) fn tile_of(&self, wanted: Focus) -> Option<Rectangle> {
        self.tiles()
            .into_iter()
            .find(|(focus, _)| *focus == wanted)
            .map(|(_, tile)| tile)
    }
    /// The pictures on screen.
    pub(super) fn visible(&self) -> Range<usize> {
        let (top, bottom) = (self.scroll, self.scroll + self.grid_height());
        let mut visible = self
            .tiles()
            .into_iter()
            .filter_map(|(focus, tile)| match focus {
                Focus::Picture(index) if tile.y < bottom && tile.y + tile.height > top => {
                    Some(index)
                }
                _ => None,
            });
        let first = visible.next().unwrap_or(0);
        first..visible.next_back().unwrap_or(first) + 1
    }
    /// The tile next to the focused one, or itself at the edge of the grid.
    pub(super) fn neighbour(&self, across: isize, down: isize) -> Focus {
        let tiles = self.tiles();
        let Some(at) = tiles.iter().position(|(focus, _)| *focus == self.focus) else {
            return Focus::Add;
        };
        if down == 0 {
            let next = at.saturating_add_signed(across).min(tiles.len() - 1);
            return tiles[next].0;
        }
        self.nearest(&tiles, tiles[at].1, down as f32)
    }
    /// The tile in the same column, one screen up or down.
    pub(super) fn page(&self, direction: f32) -> Focus {
        let tiles = self.tiles();
        match tiles.iter().find(|(focus, _)| *focus == self.focus) {
            Some((_, tile)) => {
                let pitch = tile.height + GAP;
                let rows = (self.grid_height() / pitch).floor().max(1.);
                self.nearest(&tiles, *tile, direction * rows * pitch)
            }
            None => self.focus,
        }
    }
    /// The first or last picture.
    pub(super) fn edge(&self, last: bool) -> Focus {
        match self.pictures.len() {
            0 => Focus::Add,
            count => Focus::Picture(if last { count - 1 } else { 0 }),
        }
    }
    /// The tile closest to `by` below `from` in its column, in that direction.
    fn nearest(&self, tiles: &[(Focus, Rectangle)], from: Rectangle, by: f32) -> Focus {
        let distance = |tile: &Rectangle| ((tile.y - from.y - by).abs(), (tile.x - from.x).abs());
        tiles
            .iter()
            .filter(|(_, tile)| (tile.y - from.y) * by.signum() > 1.)
            .min_by(|(_, a), (_, b)| {
                distance(a)
                    .partial_cmp(&distance(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map_or(self.focus, |(focus, _)| *focus)
    }

    fn shows_focus(&self, focus: Focus) -> bool {
        self.keyboard && self.focus == focus
    }

    pub(super) fn view(&self) -> Element<'_, Message> {
        semantic(
            Node::window(ACCESSIBILITY_ROOT, fl!("wallpaper-title")),
            column![self.stage()]
                .push((!self.unavailable).then(|| self.bar()))
                .push(rule::horizontal(1).style(|theme| rule::Style {
                    color: hairline(theme),
                    radius: 0.0.into(),
                    fill_mode: rule::FillMode::Full,
                    snap: true,
                }))
                .push(self.grid()),
        )
    }

    /// The displays as they are arranged, showing their wallpapers.
    fn stage(&self) -> Element<'_, Message> {
        let height = self.stage_height();
        let content: Element<'_, Message> = if self.unavailable {
            let status = self
                .problem
                .clone()
                .unwrap_or_else(|| fl!("wallpaper-unavailable"));
            // Enter presses it from the start.
            let retry = self.button(
                "wallpaper-retry",
                if self.starting {
                    fl!("wallpaper-starting")
                } else if self.problem.is_none() {
                    fl!("wallpaper-start")
                } else {
                    fl!("wallpaper-retry")
                },
                (!self.starting).then_some(Message::Retry),
                Treatment::Primary,
                self.shows_focus(Focus::Retry),
            );
            let focused = self.shows_focus(Focus::Retry);
            column![
                semantic(
                    Node::alert(status.clone()).key("wallpaper-status"),
                    text(status)
                ),
                // The ring stands off a button filled with the accent.
                container(retry)
                    .padding(4)
                    .style(move |theme: &Theme| container::Style {
                        border: Border {
                            color: focus_color(theme),
                            width: if focused { 2. } else { 0. },
                            radius: 12.into(),
                        },
                        ..Default::default()
                    }),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .into()
        } else {
            self.arrangement(self.size.width - 2. * PADDING, height - 40.)
        };
        container(content)
            .center(Length::Fill)
            .height(height)
            .style(|theme: &Theme| {
                let p = colors(theme);
                let amount = if dark(theme) { 0.45 } else { 0.35 };
                container::background(blend(p.background, p.surface, amount))
            })
            .into()
    }

    fn arrangement(&self, width: f32, height: f32) -> Element<'_, Message> {
        let several = self.displays.len() > 1;
        let frames = arrange(&self.displays);
        let right = frames.iter().map(|f| f.x + f.width).fold(0., f32::max);
        let bottom = frames.iter().map(|f| f.y + f.height).fold(0., f32::max);
        // Names go under displays in a row; one above another has no room there.
        let stacked = frames.iter().any(|above| {
            frames.iter().any(|below| {
                below.y >= above.y + above.height - 1.
                    && below.x < above.x + above.width
                    && above.x < below.x + below.width
            })
        });
        let label = if several && !stacked { 24. } else { 0. };
        let ratio = (width / right).min((height - label) / bottom);
        if !ratio.is_finite() {
            return space().into();
        }
        let gap = if several { 5. } else { 0. };
        let mut desk = widget::Stack::new()
            .width(right * ratio)
            .height(bottom * ratio + label);
        for (index, (display, frame)) in self.displays.iter().zip(frames).enumerate() {
            let size = iced::Size::new(
                (frame.width * ratio - 2. * gap).max(1.),
                (frame.height * ratio - 2. * gap).max(1.),
            );
            let screen = self.display(index, display, size, several);
            let name = || {
                let room = size.width - if stacked { 32. } else { 0. };
                text(canopa_ui::ellipsize(&display.title, 12., room, self.font))
                    .size(12)
                    .align_x(Alignment::Center)
                    .wrapping(text::Wrapping::None)
            };
            let item: Element<'_, Message> = if !several {
                screen
            } else if !stacked {
                column![screen, name().width(size.width).style(canopa_ui::muted)]
                    .spacing(4)
                    .into()
            } else {
                let name =
                    container(name().color(Color::WHITE))
                        .padding([2, 8])
                        .style(|_: &Theme| container::Style {
                            background: Some(Color::from_rgba8(0, 0, 0, 0.6).into()),
                            border: iced::border::rounded(4),
                            ..Default::default()
                        });
                stack![
                    screen,
                    container(name)
                        .width(size.width)
                        .height(size.height)
                        .padding(8)
                        .align_x(Alignment::Center)
                        .align_y(Alignment::End)
                ]
                .into()
            };
            desk = desk
                .push(pin(item).position(Point::new(frame.x * ratio + gap, frame.y * ratio + gap)));
        }
        // The keyboard has one stop for every display when the bar does not
        // name them; each display is marked, and this is what has the focus.
        let every = several && self.marks_every_display();
        let name = if every {
            fl!("wallpaper-all-displays")
        } else {
            fl!("wallpaper-displays")
        };
        semantic(
            Node::group(name)
                .key("wallpaper-arrangement")
                .focused(every),
            desk,
        )
    }
    fn marks_every_display(&self) -> bool {
        !self.names_targets() && self.shows_focus(Focus::Target(0))
    }

    fn display<'a>(
        &'a self,
        index: usize,
        display: &'a Display,
        size: iced::Size,
        several: bool,
    ) -> Element<'a, Message> {
        let name = &display.output.name;
        let chosen = self.target.as_ref() == Some(name);
        // The next choice changes it.
        let targeted = several && self.target.as_ref().is_none_or(|target| target == name);
        let color = self.settings.color;
        let fade = self.fade();
        let progress = if display.previous.is_none() || fade.is_zero() {
            1.
        } else {
            ease(self.now.saturating_duration_since(display.changed), fade)
        };
        let picture = |handle: &image::Handle, opacity: f32| {
            image(handle.clone())
                .width(size.width)
                .height(size.height)
                .content_fit(iced::ContentFit::Cover)
                // Its corners stay under the frame's line.
                .border_radius(7)
                .opacity(opacity)
        };
        let focused = self.shows_focus(Focus::Target(index + 1));
        let ringed = several && (focused || self.marks_every_display());
        let screen = stack![
            container(space())
                .width(size.width)
                .height(size.height)
                .style(move |_: &Theme| container::Style {
                    background: Some(canopa_ui::color(color).into()),
                    border: iced::border::rounded(7),
                    ..Default::default()
                }),
        ]
        .push(display.previous.as_ref().map(|handle| picture(handle, 1.)))
        .push(
            display
                .thumbnail
                .as_ref()
                .map(|handle| picture(handle, progress)),
        )
        .push(
            display
                .image
                .as_ref()
                .map(|handle| picture(handle, progress)),
        )
        .push(
            container(space())
                .width(size.width)
                .height(size.height)
                .style(move |theme: &Theme| container::Style {
                    border: Border {
                        color: if ringed {
                            focus_color(theme)
                        } else if targeted {
                            colors(theme).accent
                        } else {
                            blend(hairline(theme), colors(theme).border, 0.6)
                        },
                        width: if targeted || ringed { 3. } else { 1. },
                        radius: 6.into(),
                    },
                    ..Default::default()
                }),
        );
        let picture = self.label(display.output.background.image.as_deref());
        if !several {
            return semantic(Node::image(picture).key("wallpaper-display"), screen);
        }
        // Clicking the chosen display chooses every display again.
        let target = (!chosen).then(|| name.clone());
        semantic(
            Node::radio(display.title.clone(), chosen)
                .key(format!("wallpaper-display-{name}"))
                .description(picture)
                .focused(focused)
                .on_click(Some(Message::Target(target.clone()))),
            button(screen)
                .padding(0)
                .on_press(Message::Target(target))
                // A display invites the click that targets it.
                .style(move |theme: &Theme, status| button::Style {
                    shadow: iced::Shadow {
                        color: match status {
                            button::Status::Hovered | button::Status::Pressed => Color {
                                a: 0.5,
                                ..colors(theme).text
                            },
                            _ => Color::TRANSPARENT,
                        },
                        offset: iced::Vector::ZERO,
                        blur_radius: 6.,
                    },
                    border: iced::border::rounded(6),
                    ..Default::default()
                }),
        )
    }

    fn label(&self, path: Option<&std::path::Path>) -> String {
        match path {
            Some(path) => library::title(path),
            None if crate::background::shows_built_in(
                self.settings.solid_color,
                &self.settings.appearance,
            ) =>
            {
                fl!("wallpaper-default-picture")
            }
            None => fl!("wallpaper-solid-color"),
        }
    }

    /// The chosen picture, and how and where it is shown.
    fn bar<'a>(&'a self) -> Element<'a, Message> {
        let picture = self.picture();
        let title = match picture {
            _ if self.displays.is_empty() => String::new(),
            Some(path) => self.label(path.map(std::path::PathBuf::as_path)),
            None => fl!("wallpaper-mixed"),
        };
        // The last picture's stays until the next one is read, a moment later.
        let size = picture
            .and_then(|_| self.targeted().find_map(|display| display.resolution))
            .map(|(width, height)| format!("{width} × {height}"));
        // Which display this is about, when the bar does not name them.
        let display = (self.displays.len() > 1 && !self.names_targets()).then(|| {
            match (&self.target, self.targeted().next()) {
                (Some(_), Some(display)) => display.title.clone(),
                _ => fl!("wallpaper-all-displays"),
            }
        });
        let slideshow = self.slideshow().map(|show| {
            // It can go on for one other display, not for several.
            let ends = self.target.is_some() && show.output.is_none() && self.displays.len() > 2;
            if ends {
                fl!("wallpaper-slideshow-ends")
            } else {
                fl!("wallpaper-slideshow")
            }
        });
        let details: Vec<_> = [display, slideshow, size].into_iter().flatten().collect();
        let detail = (!details.is_empty()).then(|| details.join(" · "));
        let status = match (&self.problem, detail) {
            (Some(problem), _) => semantic(
                Node::alert(problem.clone()).key("wallpaper-problem"),
                line(problem.clone(), 13., self.font, |theme| text::Style {
                    color: Some(colors(theme).danger),
                }),
            ),
            (None, Some(detail)) => line(detail, 13., self.font, canopa_ui::muted),
            (None, None) => space().into(),
        };
        let name = column![line(title, 16., self.semibold(), text::default), status]
            .spacing(1)
            .width(Length::Fill);

        let mut controls = Vec::new();
        if self.names_targets() {
            controls.push(self.targets());
        } else if self.target.is_some() {
            controls.push(self.button(
                "wallpaper-target-0",
                fl!("wallpaper-all-displays"),
                Some(Message::Target(None)),
                Treatment::Secondary,
                false,
            ));
        }
        if !self.displays.is_empty() {
            controls.push(self.fits());
        }
        let revert = (!self.displays.is_empty()).then(|| {
            self.button(
                "wallpaper-revert",
                self.revert_label(),
                self.changed().then_some(Message::Revert),
                Treatment::Secondary,
                self.shows_focus(Focus::Revert),
            )
        });
        let line = |items: Vec<Element<'a, Message>>| {
            direction::row(items)
                .spacing(CONTROL_GAP)
                .align_y(Alignment::Center)
        };
        let content: Element<'_, Message> = if self.narrow() {
            let named = std::iter::once(name.into()).chain(revert).collect();
            column![line(named), line(controls)].spacing(8).into()
        } else {
            controls.extend(revert);
            line(vec![name.into(), line(controls).into()]).into()
        };
        container(content)
            .padding([0., PADDING])
            .center_y(self.bar_height())
            .width(Length::Fill)
            .into()
    }

    fn revert_label(&self) -> String {
        if self.displays.len() > 1 {
            fl!("wallpaper-revert-all")
        } else {
            fl!("wallpaper-revert")
        }
    }
    /// Whether the bar offers the displays by name. When they do not fit, they
    /// are chosen in the preview only.
    pub(super) fn names_targets(&self) -> bool {
        let count = self.displays.len();
        let room = self.size.width - 2. * PADDING - CONTROL_GAP - self.fits_width();
        (2..=3).contains(&count) && self.targets_width() <= room
    }
    /// Every display or one of them.
    fn targets(&self) -> Element<'_, Message> {
        let segments = (0..=self.displays.len()).map(|index| {
            let target = self.target_at(index);
            let label = match index {
                0 => fl!("wallpaper-all-displays"),
                _ => self.displays[index - 1].title.clone(),
            };
            self.segment(
                format!("wallpaper-target-{index}"),
                label,
                self.target == target,
                Some(Message::Target(target)),
                self.shows_focus(Focus::Target(index)),
            )
        });
        semantic(
            Node::group(fl!("wallpaper-displays")).key("wallpaper-targets"),
            segmented(segments),
        )
    }
    /// Unavailable, but in place, when no single fit applies.
    fn fits(&self) -> Element<'_, Message> {
        let offered = self.offers_fits();
        let current = self.current_fit().filter(|_| offered);
        semantic(
            Node::group(fl!("wallpaper-fit"))
                .key("wallpaper-fit")
                .shortcut("F"),
            segmented(FITS.map(|fit| {
                self.segment(
                    format!("wallpaper-fit-{fit:?}"),
                    fit_label(fit),
                    Some(fit) == current,
                    offered.then_some(Message::Fit(fit)),
                    self.shows_focus(Focus::Fit(fit)),
                )
            })),
        )
    }
    fn segment<'a>(
        &self,
        key: String,
        label: String,
        selected: bool,
        message: Option<Message>,
        focused: bool,
    ) -> Element<'a, Message> {
        let treatment = if selected {
            Treatment::Selected
        } else {
            Treatment::Flat
        };
        semantic(
            Node::radio(label.clone(), selected)
                .key(key)
                .focused(focused)
                .disabled(message.is_none())
                .on_click(message.clone()),
            button(text(label).size(13).wrapping(text::Wrapping::None))
                .padding([5, 12])
                .on_press_maybe(message)
                .style(move |theme, status| {
                    focus_ring(theme, focused, button_style(theme, status, treatment))
                }),
        )
    }
    fn button<'a>(
        &self,
        key: &'static str,
        label: String,
        message: Option<Message>,
        treatment: Treatment,
        focused: bool,
    ) -> Element<'a, Message> {
        semantic(
            Node::button(label.clone())
                .key(key)
                .disabled(message.is_none())
                .focused(focused)
                .on_click(message.clone()),
            button(text(label).wrapping(text::Wrapping::None))
                .padding([7, 14])
                .on_press_maybe(message)
                .style(move |theme, status| {
                    // The one filled with the accent has its ring around it.
                    let ring = focused && treatment != Treatment::Primary;
                    focus_ring(theme, ring, button_style(theme, status, treatment))
                }),
        )
    }

    fn grid(&self) -> Element<'_, Message> {
        // The pictures appear at once, not one group after the other.
        if !(self.unavailable || self.scanned && self.opening.is_some()) {
            return container(
                text(fl!("wallpaper-looking"))
                    .size(14)
                    .style(canopa_ui::muted),
            )
            .center(Length::Fill)
            .into();
        }
        let selected = self.selected();
        let tiles = self.tiles();
        let width = self.size.width - 2. * GRID_PADDING;
        let visible = self.visible();
        let mut content = column![].width(width);
        let mut row: Vec<Element<'_, Message>> = Vec::new();
        let mut heading = Some(fl!("wallpaper-yours"));
        for (index, (focus, tile)) in tiles.iter().enumerate() {
            if *focus == Focus::Picture(self.own) {
                heading = Some(fl!("wallpaper-installed"));
            }
            if let Some(heading) = heading.take() {
                content = content.push(
                    container(semantic(
                        Node::heading(heading.clone(), 2),
                        text(heading)
                            .size(14)
                            .width(Length::Fill)
                            .align_x(direction::text_start())
                            .font(self.semibold()),
                    ))
                    .padding([0., FRAME])
                    .center_y(HEADING),
                );
            }
            row.push(self.tile(*focus, *tile, selected, &visible));
            let last = tiles
                .get(index + 1)
                .is_none_or(|(_, next)| next.y != tile.y);
            if last {
                content = content.push(
                    container(direction::row(std::mem::take(&mut row)).spacing(GAP))
                        .width(Length::Fill)
                        .align_x(direction::start())
                        .padding(iced::Padding::ZERO.bottom(GAP)),
                );
            }
        }
        scrollable(container(content).padding(iced::Padding {
            top: TOP,
            right: GRID_PADDING,
            bottom: PADDING - GAP,
            left: GRID_PADDING,
        }))
        // Clear of the pictures and of the window's edge.
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(6)
                .scroller_width(6)
                .margin(6),
        ))
        .id(GRID)
        .on_scroll(Message::Scrolled)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(canopa_ui::scrollbar)
        .into()
    }

    fn tile(
        &self,
        focus: Focus,
        tile: Rectangle,
        selected: Option<usize>,
        visible: &Range<usize>,
    ) -> Element<'_, Message> {
        let focused = self.shows_focus(focus);
        let (width, height) = (tile.width - 2. * FRAME, tile.height - 2. * FRAME);
        // Without the daemon there is nothing to choose for.
        let enabled = !self.unavailable;
        let dimmed = if enabled { 1. } else { 0.35 };
        let Focus::Picture(index) = focus else {
            let label = fl!("wallpaper-add");
            let tint: fn(&Theme) -> Color = if enabled && !self.adding {
                |theme| colors(theme).text
            } else {
                |theme| colors(theme).muted
            };
            let content = container(
                column![
                    glyph(ADD, 22., tint),
                    text(label.clone())
                        .size(13)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill);
            return semantic(
                Node::button(label)
                    .key("wallpaper-add")
                    .shortcut("Ctrl+O")
                    .disabled(self.adding || !enabled)
                    .focused(focused)
                    .on_click((!self.adding && enabled).then_some(Message::Add)),
                container(
                    button(content)
                        .width(width)
                        .height(height)
                        .on_press_maybe((!self.adding && enabled).then_some(Message::Add))
                        .style(move |theme: &Theme, status| {
                            let mut style = button_style(theme, status, Treatment::Secondary);
                            style.border.radius = (TILE_RADIUS - FRAME + 1.).into();
                            focus_ring(theme, focused, style)
                        }),
                )
                .padding(FRAME),
            );
        };
        let picture = &self.pictures[index];
        let chosen = selected == Some(index);
        let name = self.label(picture.path.as_deref());
        let color = self.settings.color;
        let base = |content: Element<'static, Message>, fill: Option<Color>| {
            container(content)
                .center_x(width)
                .center_y(height)
                .style(move |theme: &Theme| {
                    let p = colors(theme);
                    container::Style {
                        background: Some(
                            fill.unwrap_or_else(|| blend(p.background, p.text, 0.06))
                                .into(),
                        ),
                        border: iced::border::rounded(TILE_RADIUS - FRAME + 1.),
                        ..Default::default()
                    }
                })
        };
        let content: Element<'_, Message> = match &picture.thumbnail {
            // Off-screen pictures keep their place only.
            _ if !visible.contains(&index) => space().width(width).height(height).into(),
            Thumbnail::Ready(handle, at) => {
                let appear = self.motion(APPEAR);
                let opacity = if appear.is_zero() {
                    1.
                } else {
                    ease(self.now.saturating_duration_since(*at), appear)
                };
                stack![base(space().into(), None)]
                    .push(
                        image(handle.clone())
                            .width(width)
                            .height(height)
                            .content_fit(iced::ContentFit::Cover)
                            .border_radius(TILE_RADIUS - FRAME + 1.)
                            .opacity(opacity * dimmed),
                    )
                    .into()
            }
            // Without a picture, displays show the configured color.
            Thumbnail::Failed if picture.path.is_none() => {
                base(space().into(), Some(canopa_ui::color(color))).into()
            }
            Thumbnail::Failed => base(
                text(name.clone())
                    .size(12)
                    .align_x(Alignment::Center)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .style(canopa_ui::muted)
                    .into(),
                None,
            )
            .clip(true)
            .into(),
            Thumbnail::Waiting | Thumbnail::Loading => base(space().into(), None).into(),
        };
        let pointing = self.pointing;
        let badge = chosen.then(|| {
            container(
                container(glyph(CHECK, 14., |theme| colors(theme).on_accent))
                    .center(22)
                    .style(|theme: &Theme| container::Style {
                        background: Some(colors(theme).accent.into()),
                        border: iced::border::rounded(11),
                        ..Default::default()
                    }),
            )
            .width(width)
            .height(height)
            .padding(6)
            .align_x(direction::end())
            .align_y(Alignment::End)
        });
        // A pointer that only happens to be there, as when the window opens
        // under it or the keyboard is used, asks for no name.
        let name_after = if pointing {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(3600)
        };
        let tile = |content| {
            widget::tooltip(
                content,
                container(text(name.clone()).size(12)).max_width(320),
                widget::tooltip::Position::FollowCursor,
            )
            .gap(12)
            .padding(8)
            .delay(name_after)
            .style(|theme: &Theme| {
                let p = colors(theme);
                container::Style {
                    text_color: Some(p.text),
                    background: Some(p.raised.into()),
                    border: iced::border::rounded(6).color(p.border).width(1),
                    ..Default::default()
                }
            })
        };
        semantic(
            Node::radio(name.clone(), chosen)
                .key(format!("wallpaper-picture-{index}"))
                .position(index + 1, self.pictures.len())
                .disabled(!enabled)
                .focused(focused)
                .on_click(enabled.then_some(Message::Choose(index))),
            tile(
                button(stack![content].push(badge))
                    .padding(FRAME)
                    .on_press_maybe(enabled.then_some(Message::Choose(index)))
                    .style(move |theme: &Theme, status| {
                        let p = colors(theme);
                        let hovered = pointing
                            && matches!(status, button::Status::Hovered | button::Status::Pressed);
                        button::Style {
                            border: Border {
                                color: if focused {
                                    focus_color(theme)
                                } else if chosen {
                                    p.accent
                                } else if hovered {
                                    blend(p.background, p.text, 0.45)
                                } else {
                                    Color::TRANSPARENT
                                },
                                width: match (chosen, focused) {
                                    (true, _) => 2.5,
                                    (false, true) => 2.,
                                    // Lighter than the keyboard's ring.
                                    (false, false) => 1.,
                                },
                                radius: TILE_RADIUS.into(),
                            },
                            ..Default::default()
                        }
                    }),
            ),
        )
    }
}

/// Displays in a common coordinate space starting at the origin. Without
/// positions from the compositor they stand side by side.
fn arrange(displays: &[Display]) -> Vec<Rectangle> {
    let mut frames: Vec<_> = displays
        .iter()
        .map(|display| Rectangle {
            x: display.output.x as f32,
            y: display.output.y as f32,
            width: display.output.width as f32,
            height: display.output.height as f32,
        })
        .collect();
    let overlapping = frames
        .iter()
        .enumerate()
        .any(|(index, a)| frames[..index].iter().any(|b| a.intersects(b)));
    if overlapping {
        let mut x = 0.;
        for frame in &mut frames {
            (frame.x, frame.y) = (x, 0.);
            x += frame.width;
        }
    }
    let left = frames.iter().map(|f| f.x).fold(f32::INFINITY, f32::min);
    let top = frames.iter().map(|f| f.y).fold(f32::INFINITY, f32::min);
    for frame in &mut frames {
        frame.x -= left;
        frame.y -= top;
    }
    frames
}

fn ease(elapsed: Duration, duration: Duration) -> f32 {
    let progress = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
    progress * progress * (3. - 2. * progress)
}

fn fit_label(fit: Fit) -> String {
    match fit {
        Fit::Fill => fl!("wallpaper-fit-fill"),
        Fit::Fit => fl!("wallpaper-fit-fit"),
        Fit::Stretch => fl!("wallpaper-fit-stretch"),
        Fit::Center => fl!("wallpaper-fit-center"),
    }
}

/// One line across the room there is, shortened to fit it.
fn line<'a>(
    value: String,
    size: f32,
    font: Font,
    style: fn(&Theme) -> text::Style,
) -> Element<'a, Message> {
    responsive(move |room| {
        text(canopa_ui::ellipsize(&value, size, room.width, font))
            .size(size)
            .font(font)
            .width(Length::Fill)
            .align_x(direction::text_start())
            .wrapping(text::Wrapping::None)
            .style(style)
            .into()
    })
    .height(size * 1.3)
    .into()
}

fn segmented<'a>(segments: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    container(direction::row(segments).spacing(2))
        .padding(3)
        .style(segment_track)
        .into()
}

/// Keyboard focus is a crisp ring in the text colour, apart from the accent
/// that marks what is chosen.
fn focus_color(theme: &Theme) -> Color {
    colors(theme).text
}
fn focus_ring(theme: &Theme, focused: bool, style: button::Style) -> button::Style {
    if !focused {
        return style;
    }
    button::Style {
        border: Border {
            color: focus_color(theme),
            width: 2.,
            ..style.border
        },
        ..style
    }
}

const ADD: &str = r#"<path d="M12 5v14M5 12h14"/>"#;
const CHECK: &str = r#"<path d="M5 12.5l4.5 4.5L19 7.5" stroke-width="2.6"/>"#;
/// An outline glyph on a 24-unit grid.
fn glyph<'a>(body: &str, size: f32, color: fn(&Theme) -> Color) -> Element<'a, Message> {
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    );
    svg(svg::Handle::from_memory(source.into_bytes()))
        .width(size)
        .height(size)
        .style(move |theme: &Theme, _| svg::Style {
            color: Some(color(theme)),
        })
        .into()
}
