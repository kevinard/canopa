/// Shared view helpers for collapsed, panel, and horizontal module layouts.
///
/// These cover the layout patterns that repeat across battery, network, volume,
/// and focused-window. Keeping them here avoids duplicating widget construction code
/// in every module.
use std::path::PathBuf;

use iced::widget::{canvas, container, image, row, svg};
use iced::{Alignment, Element, Length, Pixels, Point, Rectangle, Size, Vector};

use crate::app::Message;
use crate::config::FormatMode;
use crate::theme::bar_metrics::ICON_SIZE;

mod rotated_text;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum IconLabelLayout {
    Collapsed,
    Expanded,
    Horizontal,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum FormattedSegmentVisual {
    Text {
        text: String,
        style: crate::config::ResolvedStyle,
    },
    Image {
        path: PathBuf,
        fallback_text: String,
        style: crate::config::ResolvedStyle,
    },
}

impl From<IconLabelLayout> for FormatMode {
    fn from(layout: IconLabelLayout) -> Self {
        match layout {
            IconLabelLayout::Collapsed => FormatMode::Collapsed,
            IconLabelLayout::Expanded => FormatMode::Expanded,
            IconLabelLayout::Horizontal => FormatMode::Horizontal,
        }
    }
}

/// State-derived data for modules that render as an icon plus a short label.
///
/// Modules that need extra rows, overlay badges, focus handling, or custom
/// click targets keep their bespoke `Module` view methods instead of using this.
pub trait IconLabel: Send + Sync {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        crate::config::ContentRotation::None
    }
    fn accepts_state(&self, _state: &super::ModuleState) -> bool {
        true
    }
    fn formatted_color(&self, state: &super::ModuleState, layout: IconLabelLayout) -> iced::Color {
        if layout == IconLabelLayout::Collapsed {
            self.color(state)
        } else {
            crate::theme::palette().muted
        }
    }
    fn formatted_size(&self, _layout: IconLabelLayout) -> u32 {
        crate::theme::label_size() as u32
    }
    fn fallback_view(
        &self,
        state: &super::ModuleState,
        layout: IconLabelLayout,
        style: &crate::config::Style,
    ) -> Element<'_, Message> {
        default_icon_label_view(self, state, layout, style)
    }
    fn decorate<'a>(
        &'a self,
        _state: &super::ModuleState,
        _layout: IconLabelLayout,
        _rotation: crate::config::ResolvedContentRotation,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        content
    }

    fn icon(&self, state: &super::ModuleState) -> String;
    fn label(&self, state: &super::ModuleState) -> String;
    fn label_for_layout(&self, state: &super::ModuleState, _layout: IconLabelLayout) -> String {
        self.label(state)
    }
    /// Render styled segments for a given layout if a format template is configured.
    /// Returns `None` to fall back to the default icon+label rendering.
    fn styled_segments_for_layout(
        &self,
        _state: &super::ModuleState,
        _layout: IconLabelLayout,
        _default_style: &crate::config::Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        None
    }

    fn color(&self, _state: &super::ModuleState) -> iced::Color {
        crate::theme::palette().text
    }
}

/// Centred icon in a 20 px-tall fill-width container — the standard collapsed view.
///
/// ```text
/// ┌────────────────┐  height: 20px
/// │       ⚡       │  icon centred, size 16
/// └────────────────┘
/// ```
pub(super) fn collapsed_icon_with_style<'a>(
    icon: impl ToString,
    color: iced::Color,
    default_style: &crate::config::Style,
) -> Element<'a, Message> {
    container(styled_segment_text(
        icon.to_string(),
        ICON_SIZE,
        color,
        fallback_resolved_style(default_style),
    ))
    .width(Length::Fill)
    .height(20)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .into()
}

/// Icon + label row that fills available height — the standard horizontal bar view.
///
/// Unlike `expanded_icon_label`, width shrinks to content (no `Length::Fill`), making
/// it suitable for modules laid out side-by-side in a horizontal bar.
///
/// ```text
/// ┌──────────────┐  height: Fill, padding [0, 6]
/// │ ⚡  75%      │  icon size 16 + label size 12 (subtext colour)
/// └──────────────┘
/// ```
pub(super) fn horizontal_icon_label_with_style<'a>(
    icon: impl ToString,
    icon_color: iced::Color,
    label: impl ToString,
    default_style: &crate::config::Style,
) -> Element<'a, Message> {
    container(
        row![
            styled_segment_text(
                icon.to_string(),
                ICON_SIZE,
                icon_color,
                fallback_resolved_style(default_style)
            ),
            styled_segment_text(
                label.to_string(),
                crate::theme::label_size() as u32,
                crate::theme::palette().muted,
                fallback_resolved_style(default_style)
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .height(Length::Fill)
    .align_y(Alignment::Center)
    .padding([0, 6])
    .into()
}

/// Icon + label row in a padded 20 px-tall container — the standard expanded view.
///
/// ```text
/// ┌───────────────────────────────┐  height: 20px, padding [0, 6]
/// │ ⚡  75%                       │  icon size 16 + label size 12 (subtext colour)
/// └───────────────────────────────┘
/// ```
pub(super) fn expanded_icon_label_with_style<'a>(
    icon: impl ToString,
    icon_color: iced::Color,
    label: impl ToString,
    default_style: &crate::config::Style,
) -> Element<'a, Message> {
    container(
        row![
            styled_segment_text(
                icon.to_string(),
                ICON_SIZE,
                icon_color,
                fallback_resolved_style(default_style)
            ),
            styled_segment_text(
                label.to_string(),
                crate::theme::label_size() as u32,
                crate::theme::palette().muted,
                fallback_resolved_style(default_style)
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(20)
    .align_y(Alignment::Center)
    .padding([0, 6])
    .into()
}

pub(super) fn icon_label_view_with_default<'a, M>(
    module: &'a M,
    state: &super::ModuleState,
    layout: IconLabelLayout,
    default_style: &crate::config::Style,
) -> Element<'a, Message>
where
    M: IconLabel + ?Sized,
{
    icon_label_view_with_rotation(
        module,
        state,
        layout,
        default_style,
        crate::config::ResolvedContentRotation::None,
    )
}

pub(super) fn icon_label_view_with_rotation<'a, M>(
    module: &'a M,
    state: &super::ModuleState,
    layout: IconLabelLayout,
    default_style: &crate::config::Style,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message>
where
    M: IconLabel + ?Sized,
{
    if !module.accepts_state(state) {
        return iced::widget::Space::new().into();
    }
    let mut applied_rotation = rotation;
    let content =
        if let Some(segments) = module.styled_segments_for_layout(state, layout, default_style) {
            let size = module.formatted_size(layout);
            let color = module.formatted_color(state, layout);
            match layout {
                IconLabelLayout::Collapsed => {
                    collapsed_formatted_segments(segments, size, color, rotation)
                }
                IconLabelLayout::Expanded => {
                    expanded_formatted_segments(segments, size, color, rotation)
                }
                IconLabelLayout::Horizontal => {
                    horizontal_formatted_segments(segments, size, color, rotation)
                }
            }
        } else {
            applied_rotation = crate::config::ResolvedContentRotation::None;
            module.fallback_view(state, layout, default_style)
        };
    module.decorate(state, layout, applied_rotation, content)
}

pub(super) fn default_icon_label_view<'a, M: IconLabel + ?Sized>(
    module: &'a M,
    state: &super::ModuleState,
    layout: IconLabelLayout,
    style: &crate::config::Style,
) -> Element<'a, Message> {
    match layout {
        IconLabelLayout::Collapsed => {
            collapsed_icon_with_style(module.icon(state), module.color(state), style)
        }
        IconLabelLayout::Expanded => expanded_icon_label_with_style(
            module.icon(state),
            module.color(state),
            module.label_for_layout(state, layout),
            style,
        ),
        IconLabelLayout::Horizontal => horizontal_icon_label_with_style(
            module.icon(state),
            module.color(state),
            module.label_for_layout(state, layout),
            style,
        ),
    }
}

pub(super) fn stacked_icon_label<'a>(
    icon: String,
    label: String,
    color: iced::Color,
    style: &crate::config::Style,
) -> Element<'a, Message> {
    iced::widget::column![
        styled_segment_text(icon, ICON_SIZE, color, fallback_resolved_style(style)),
        styled_segment_text(
            label,
            crate::theme::label_size() as u32,
            crate::theme::palette().text,
            fallback_resolved_style(style)
        ),
    ]
    .align_x(Alignment::Center)
    .width(Length::Fill)
    .into()
}

pub(super) fn spaced_icon_label<'a>(
    icon: String,
    label: String,
    style: &crate::config::Style,
) -> Element<'a, Message> {
    row![
        styled_segment_text(
            icon,
            16,
            crate::theme::palette().text,
            fallback_resolved_style(style)
        ),
        styled_segment_text(
            label,
            13,
            crate::theme::palette().text,
            fallback_resolved_style(style)
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// Build a centred, 4px-spaced row of styled segments. Container wrapping
/// (width/height/padding) is the caller's responsibility — this helper exists
/// only to eliminate the per-module map+spacing+align boilerplate.
pub(super) fn styled_segments_row<'a>(
    segments: Vec<(String, crate::config::ResolvedStyle)>,
    size: u32,
    color: iced::Color,
) -> iced::widget::Row<'a, Message> {
    row(segments
        .into_iter()
        .map(|(segment, style)| styled_segment_text(segment, size, color, style))
        .collect::<Vec<_>>())
    .spacing(4)
    .align_y(Alignment::Center)
}

pub(super) fn formatted_segments_content<'a>(
    segments: Vec<(String, crate::config::ResolvedStyle)>,
    fallback_size: u32,
    fallback_color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    let segments = segments
        .into_iter()
        .map(|(text, style)| FormattedSegmentVisual::Text { text, style })
        .collect();
    formatted_segment_visuals_content(segments, fallback_size, fallback_color, rotation)
}

pub(super) fn formatted_segment_visuals_content<'a>(
    segments: Vec<FormattedSegmentVisual>,
    fallback_size: u32,
    fallback_color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    match rotation {
        crate::config::ResolvedContentRotation::None => {
            visual_segments_row(segments, fallback_size, fallback_color).into()
        }
        crate::config::ResolvedContentRotation::Clockwise
        | crate::config::ResolvedContentRotation::CounterClockwise => {
            rotated_visual_segments_canvas(segments, fallback_size, fallback_color, rotation)
        }
    }
}

fn visual_segments_row<'a>(
    segments: Vec<FormattedSegmentVisual>,
    fallback_size: u32,
    fallback_color: iced::Color,
) -> iced::widget::Row<'a, Message> {
    row(segments
        .into_iter()
        .map(|segment| match segment {
            FormattedSegmentVisual::Text { text, style } => {
                styled_segment_text(text, fallback_size, fallback_color, style)
            }
            FormattedSegmentVisual::Image {
                path,
                fallback_text,
                style,
            } => image_segment_element(path, fallback_text, style, fallback_size, fallback_color),
        })
        .collect::<Vec<_>>())
    .spacing(4)
    .align_y(Alignment::Center)
}

fn image_segment_element<'a>(
    path: PathBuf,
    fallback_text: String,
    style: crate::config::ResolvedStyle,
    fallback_size: u32,
    fallback_color: iced::Color,
) -> Element<'a, Message> {
    let size = visual_segment_size(style, fallback_size).round().max(1.0) as u32;
    if !path.exists() {
        return styled_segment_text(fallback_text, fallback_size, fallback_color, style);
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("svg") {
        svg(svg::Handle::from_path(path))
            .width(size)
            .height(size)
            .into()
    } else {
        image(image::Handle::from_path(path))
            .width(size)
            .height(size)
            .into()
    }
}

pub(super) fn styled_segment_text<'a>(
    segment: String,
    fallback_size: u32,
    fallback_color: iced::Color,
    style: crate::config::ResolvedStyle,
) -> Element<'a, Message> {
    // Embedded, monochrome shell marks use the same configured size/color as
    // glyph icons. No filesystem lookup or extra module kind is needed.
    let size = style.size.unwrap_or(fallback_size as f32);
    let color = style.color.unwrap_or(fallback_color);
    if let Some(bytes) = embedded_icon(&segment) {
        return crate::theme::icon(bytes, size, color);
    }
    // A template such as "{icon} {value}%" keeps the mark beside its text.
    if let Some((token, rest)) = segment.split_once(' ')
        && let Some(bytes) = embedded_icon(token)
    {
        let rest = rest.trim_start().to_owned();
        return row![
            crate::theme::icon(bytes, size, color),
            crate::theme::text(rest.clone())
                .size(size)
                .color(color)
                .font(segment_font(&rest, style)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into();
    }
    let font = segment_font(&segment, style);
    crate::theme::text(segment)
        .size(style.size.unwrap_or(fallback_size as f32))
        .color(style.color.unwrap_or(fallback_color))
        .font(font)
        .into()
}

/// Shell-owned monochrome marks, addressed as `canopa:NAME` in icon values.
pub(crate) fn embedded_icon(token: &str) -> Option<&'static [u8]> {
    Some(match token {
        "canopa:mark" => include_bytes!("../../assets/canopa-mark.svg").as_slice(),
        "canopa:search" => include_bytes!("../../assets/search.svg").as_slice(),
        "canopa:overview" => include_bytes!("../../assets/overview.svg").as_slice(),
        "canopa:controls" => include_bytes!("../../assets/controls.svg").as_slice(),
        "canopa:night-light" => include_bytes!("../../assets/night-light.svg").as_slice(),
        "canopa:bluetooth" => include_bytes!("../../assets/bluetooth.svg").as_slice(),
        "canopa:brightness" => include_bytes!("../../assets/brightness.svg").as_slice(),
        "canopa:power-mode" => include_bytes!("../../assets/power-mode.svg").as_slice(),
        "canopa:lock" => include_bytes!("../../assets/lock.svg").as_slice(),
        "canopa:logout" => include_bytes!("../../assets/logout.svg").as_slice(),
        "canopa:reboot" => include_bytes!("../../assets/reboot.svg").as_slice(),
        "canopa:poweroff" | "canopa:power-menu" => {
            include_bytes!("../../assets/poweroff.svg").as_slice()
        }
        "canopa:suspend" => include_bytes!("../../assets/suspend.svg").as_slice(),
        "canopa:hibernate" => include_bytes!("../../assets/hibernate.svg").as_slice(),
        "canopa:screen" => include_bytes!("../../assets/screen.svg").as_slice(),
        "canopa:camera" => include_bytes!("../../assets/camera.svg").as_slice(),
        "canopa:microphone" => include_bytes!("../../assets/microphone.svg").as_slice(),
        "canopa:bell" => include_bytes!("../../assets/bell.svg").as_slice(),
        "canopa:bell-off" => include_bytes!("../../assets/bell-off.svg").as_slice(),
        "canopa:sound" => include_bytes!("../../assets/sound.svg").as_slice(),
        "canopa:sound-low" => include_bytes!("../../assets/sound-low.svg").as_slice(),
        "canopa:sound-muted" => include_bytes!("../../assets/sound-muted.svg").as_slice(),
        "canopa:wifi" => include_bytes!("../../assets/wifi.svg").as_slice(),
        "canopa:wifi-limited" => include_bytes!("../../assets/wifi-limited.svg").as_slice(),
        "canopa:wifi-off" => include_bytes!("../../assets/wifi-off.svg").as_slice(),
        "canopa:ethernet" => include_bytes!("../../assets/ethernet.svg").as_slice(),
        "canopa:battery-0" => include_bytes!("../../assets/battery-0.svg").as_slice(),
        "canopa:battery-1" => include_bytes!("../../assets/battery-1.svg").as_slice(),
        "canopa:battery-2" => include_bytes!("../../assets/battery-2.svg").as_slice(),
        "canopa:battery-3" => include_bytes!("../../assets/battery-3.svg").as_slice(),
        "canopa:battery-4" => include_bytes!("../../assets/battery-4.svg").as_slice(),
        "canopa:battery-charging" => include_bytes!("../../assets/battery-charging.svg").as_slice(),
        _ => return super::network::icon_source(token),
    })
}

/// Give standalone Nerd Font icons a full icon cell instead of a code font's
/// narrower character cell. Ordinary text keeps the toolkit's font selection;
/// systems without the symbols font retain normal glyph fallback.
pub(super) fn segment_font(segment: &str, style: crate::config::ResolvedStyle) -> iced::Font {
    let mut chars = segment.chars();
    let is_icon = matches!(
        chars.next(),
        Some('\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}')
    ) && chars.next().is_none();
    iced::Font {
        family: if is_icon {
            iced::font::Family::Name("Symbols Nerd Font Mono")
        } else {
            crate::theme::font().family
        },
        weight: match style.weight.unwrap_or(crate::config::Weight::Normal) {
            crate::config::Weight::Light => iced::font::Weight::Light,
            crate::config::Weight::Normal => iced::font::Weight::Normal,
            crate::config::Weight::Bold => iced::font::Weight::Bold,
        },
        ..crate::theme::font()
    }
}

pub(super) fn fallback_resolved_style(
    default_style: &crate::config::Style,
) -> crate::config::ResolvedStyle {
    default_style.resolve()
}

pub(super) fn render_format_segments<'a>(
    format: &crate::config::FormatConfig,
    mode: crate::config::FormatMode,
    values: &[crate::config::FormatValue<'a>],
    state: Option<&str>,
    default_style: &crate::config::Style,
) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
    render_format_segments_with_text_size(
        format,
        mode,
        values,
        state,
        default_style,
        crate::theme::label_size() as u32,
    )
}

pub(super) fn render_format_segments_with_text_size<'a>(
    format: &crate::config::FormatConfig,
    mode: crate::config::FormatMode,
    values: &[crate::config::FormatValue<'a>],
    state: Option<&str>,
    default_style: &crate::config::Style,
    text_size: u32,
) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
    format.template_for(mode).map(|template| {
        let mut segments =
            template.render_styled_cow_segments_with_default(values, state, default_style);
        if mode != FormatMode::Expanded {
            for (index, (_, style)) in segments.iter_mut().enumerate() {
                // Keep explicit bar/segment sizes authoritative. A mixed segment
                // such as "{icon} {value}" remains one run at the text size.
                style
                    .size
                    .get_or_insert(if template.segment_is_exact_placeholder(index, "icon") {
                        ICON_SIZE as f32
                    } else {
                        text_size as f32
                    });
            }
        }
        segments
    })
}

fn collapsed_formatted_segments<'a>(
    segments: Vec<(String, crate::config::ResolvedStyle)>,
    size: u32,
    color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    container(formatted_segments_content(segments, size, color, rotation))
        .width(Length::Fill)
        .height(
            if rotation == crate::config::ResolvedContentRotation::None {
                Length::Fixed(20.0)
            } else {
                Length::Shrink
            },
        )
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
}

fn expanded_formatted_segments<'a>(
    segments: Vec<(String, crate::config::ResolvedStyle)>,
    size: u32,
    color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    container(formatted_segments_content(segments, size, color, rotation))
        .width(Length::Fill)
        .height(
            if rotation == crate::config::ResolvedContentRotation::None {
                Length::Fixed(20.0)
            } else {
                Length::Shrink
            },
        )
        .align_y(Alignment::Center)
        .padding([0, 6])
        .into()
}

fn horizontal_formatted_segments<'a>(
    segments: Vec<(String, crate::config::ResolvedStyle)>,
    size: u32,
    color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    container(formatted_segments_content(segments, size, color, rotation))
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .padding([0, 6])
        .into()
}

fn rotated_visual_segments_canvas<'a>(
    segments: Vec<FormattedSegmentVisual>,
    fallback_size: u32,
    fallback_color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
) -> Element<'a, Message> {
    let (content_width, content_height) = visual_segments_canvas_size(&segments, fallback_size);
    let text = rotated_text::Program::new(
        &segments,
        fallback_size,
        fallback_color,
        Size::new(content_width, content_height),
        rotation,
    );

    let icons = canvas::Canvas::new(RotatedVisualSegments {
        segments,
        fallback_size,
        fallback_color,
        rotation,
        content_width,
        content_height,
    })
    .width(Length::Fixed(content_height))
    .height(Length::Fixed(content_width));
    iced::widget::stack![
        icons,
        iced::widget::shader::Shader::new(text)
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .into()
}

#[derive(Debug, Clone)]
struct RotatedVisualSegments {
    segments: Vec<FormattedSegmentVisual>,
    fallback_size: u32,
    fallback_color: iced::Color,
    rotation: crate::config::ResolvedContentRotation,
    content_width: f32,
    content_height: f32,
}

impl<Message> canvas::Program<Message> for RotatedVisualSegments {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), iced::Color::TRANSPARENT);

        let radians = match self.rotation {
            crate::config::ResolvedContentRotation::Clockwise => std::f32::consts::FRAC_PI_2,
            crate::config::ResolvedContentRotation::CounterClockwise => {
                -std::f32::consts::FRAC_PI_2
            }
            crate::config::ResolvedContentRotation::None => 0.0,
        };

        frame.with_save(|frame| {
            frame.translate(Vector::new(bounds.width / 2.0, bounds.height / 2.0));
            frame.rotate(iced::Radians(radians));

            let origin = Point::new(-self.content_width / 2.0, -self.content_height / 2.0);
            let mut x = origin.x;
            let text_alignment = if self.segments.len() == 1 {
                CanvasTextAlignment::Center
            } else {
                CanvasTextAlignment::Start
            };

            for segment in &self.segments {
                let (segment_width, segment_height) =
                    visual_segment_canvas_metrics(segment, self.fallback_size);
                // tiny-skia fills glyph outlines smoothly, and skips shader widgets.
                // wgpu tessellates them, so its text comes from the glyph layer above.
                let is_image =
                    matches!(segment, FormattedSegmentVisual::Image { path, .. } if path.exists());
                if is_image || iced::advanced::renderer::Headless::name(renderer) != "wgpu" {
                    draw_canvas_visual_segment(
                        frame,
                        segment,
                        Point::new(x, origin.y + (self.content_height - segment_height) / 2.0),
                        Size::new(segment_width, segment_height),
                        self.fallback_size,
                        self.fallback_color,
                        text_alignment,
                    );
                }
                x += segment_width + CANVAS_SEGMENT_SPACING;
            }
        });

        vec![frame.into_geometry()]
    }
}

fn draw_canvas_visual_segment(
    frame: &mut canvas::Frame,
    segment: &FormattedSegmentVisual,
    origin: Point,
    size: Size,
    fallback_size: u32,
    fallback_color: iced::Color,
    text_alignment: CanvasTextAlignment,
) {
    let Size { width, height } = size;
    match segment {
        FormattedSegmentVisual::Image { path, style, .. } if path.exists() => {
            let size = visual_segment_size(*style, fallback_size).ceil().max(1.0);
            let bounds = Rectangle::new(
                Point::new(origin.x, origin.y + (height - size) / 2.0),
                Size::new(size, size),
            );
            let extension = path.extension().and_then(|extension| extension.to_str());

            if extension.is_some_and(|extension| extension.eq_ignore_ascii_case("svg")) {
                frame.draw_svg(
                    bounds,
                    iced::advanced::svg::Svg::new(iced::advanced::svg::Handle::from_path(
                        path.clone(),
                    )),
                );
            } else {
                frame.draw_image(
                    bounds,
                    iced::advanced::image::Image::new(iced::advanced::image::Handle::from_path(
                        path.clone(),
                    )),
                );
            }
        }
        FormattedSegmentVisual::Text { text, style }
        | FormattedSegmentVisual::Image {
            fallback_text: text,
            style,
            ..
        } => {
            let size = visual_segment_size(*style, fallback_size);
            let font = segment_font(text, *style);
            let layout = visual_segment_canvas_text_layout(origin, width, height, text_alignment);

            frame.fill_text(canvas::Text {
                content: text.clone(),
                position: layout.position,
                max_width: layout.max_width,
                color: style.color.unwrap_or(fallback_color),
                size: Pixels(size),
                font,
                shaping: iced::advanced::text::Shaping::Advanced,
                align_x: layout.align_x.into(),
                align_y: layout.align_y,
                ..Default::default()
            });
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct CanvasTextLayout {
    position: Point,
    max_width: f32,
    align_x: iced::alignment::Horizontal,
    align_y: iced::alignment::Vertical,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum CanvasTextAlignment {
    Start,
    Center,
}

fn visual_segment_canvas_text_layout(
    origin: Point,
    width: f32,
    height: f32,
    alignment: CanvasTextAlignment,
) -> CanvasTextLayout {
    match alignment {
        CanvasTextAlignment::Start => CanvasTextLayout {
            position: Point::new(origin.x, origin.y + height / 2.0),
            max_width: width,
            align_x: iced::alignment::Horizontal::Left,
            align_y: iced::alignment::Vertical::Center,
        },
        CanvasTextAlignment::Center => CanvasTextLayout {
            position: Point::new(origin.x + width / 2.0, origin.y + height / 2.0),
            max_width: width,
            align_x: iced::alignment::Horizontal::Center,
            align_y: iced::alignment::Vertical::Center,
        },
    }
}

fn visual_segments_canvas_size(
    segments: &[FormattedSegmentVisual],
    fallback_size: u32,
) -> (f32, f32) {
    let metrics = segments
        .iter()
        .map(|segment| visual_segment_canvas_metrics(segment, fallback_size))
        .collect::<Vec<_>>();

    let width = (metrics.iter().map(|metrics| metrics.0).sum::<f32>()
        + CANVAS_SEGMENT_SPACING * segments.len().saturating_sub(1) as f32)
        .ceil()
        .max(1.0);
    let height = metrics
        .iter()
        .map(|metrics| metrics.1)
        .fold(fallback_size as f32, f32::max)
        .ceil()
        .max(1.0);

    (width, height)
}

fn visual_segment_canvas_metrics(
    segment: &FormattedSegmentVisual,
    fallback_size: u32,
) -> (f32, f32) {
    match segment {
        FormattedSegmentVisual::Image { path, style, .. } if path.exists() => {
            let size = visual_segment_size(*style, fallback_size).ceil().max(1.0);
            (size, size)
        }
        FormattedSegmentVisual::Text { text, style }
        | FormattedSegmentVisual::Image {
            fallback_text: text,
            style,
            ..
        } => {
            let size = visual_segment_size(*style, fallback_size);
            let measured = rotated_text::measure(text, *style, size);
            (
                measured.width.ceil(),
                measured.height.ceil().max(size * 1.2),
            )
        }
    }
}

const CANVAS_SEGMENT_SPACING: f32 = 4.0;

fn visual_segment_size(style: crate::config::ResolvedStyle, fallback_size: u32) -> f32 {
    style.size.unwrap_or(fallback_size as f32).max(1.0)
}

/// A compact, full-width control within the host's Bar Panel card frame.
#[derive(Clone)]
pub(crate) enum PanelControlEnd {
    Navigate,
    /// Opens a panel for something that is currently on or connected.
    NavigateActive,
    /// Opens a panel and carries a switch for its radio (Wi-Fi, Bluetooth).
    NavigateSwitch {
        on: bool,
        /// Boxed: a message is far larger than the other endings.
        toggle: Option<Box<Message>>,
    },
    Toggle(bool),
    /// A switch alone, its state said by the switch (Airplane mode).
    Switch(bool),
    /// A switch that is on, with a description of when it turns off.
    SwitchUntil,
    Status(String),
}

/// The round "details" mark every row that opens a panel ends with.
pub(super) fn circled_chevron<'a>() -> Element<'a, Message> {
    let color = crate::theme::palette().text;
    container(
        crate::theme::text(canopa_ui::direction::forward_chevron())
            .size(18)
            .color(color),
    )
    .center(30)
    .style(move |_| {
        container::Style::default()
            .background(color.scale_alpha(0.08))
            .border(iced::Border::default().rounded(15))
    })
    .into()
}

pub(crate) fn panel_control<'a>(
    icon: &'static [u8],
    title: impl Into<String>,
    description: impl Into<String>,
    end: PanelControlEnd,
    context: super::render::PanelModuleContext,
) -> iced::Element<'a, crate::app::Message> {
    use canopa_ui::accessibility::{Node, semantic};
    use iced::widget::column;
    let (title, description): (String, String) = (title.into(), description.into());
    // A switch for toggles, otherwise a button; focus is the panel's own selection.
    let node = match &end {
        PanelControlEnd::Toggle(on) | PanelControlEnd::Switch(on) => {
            Node::switch(title.clone(), *on)
        }
        PanelControlEnd::SwitchUntil => Node::switch(title.clone(), true),
        PanelControlEnd::Navigate
        | PanelControlEnd::NavigateActive
        | PanelControlEnd::NavigateSwitch { .. }
        | PanelControlEnd::Status(_) => Node::button(title.clone()),
    };
    let node = node
        .key(context.key.clone())
        .description(match &end {
            PanelControlEnd::Status(status) => {
                fl!(
                    "shell-control-description-status",
                    description = description.clone(),
                    status = status.clone()
                )
            }
            _ => description.clone(),
        })
        .disabled(context.primary.is_none())
        .focused(context.focused)
        .on_click(context.primary.clone());
    if context.paired_toggle
        && let PanelControlEnd::NavigateSwitch { on, toggle } = &end
    {
        let toggle = toggle.as_deref().cloned();
        // A radio tile: the tile switches it, the chevron opens its panel.
        let status = if *on {
            description.clone()
        } else {
            fl!("shell-switch-off")
        };
        let node = Node::switch(title.clone(), *on)
            .key(context.key.clone())
            .description(description.clone())
            .disabled(toggle.is_none())
            .focused(context.focused)
            .on_click(toggle.clone());
        return panel_tile_with_details(
            icon,
            title,
            Some(status),
            *on,
            node,
            toggle.clone(),
            context
                .primary
                .clone()
                .map(|open| (open, context.key.clone())),
            false,
            context.focused,
        );
    }
    if context.paired_toggle {
        let (status, active) = match &end {
            PanelControlEnd::Toggle(on) | PanelControlEnd::Switch(on) => (
                Some(if *on {
                    fl!("shell-switch-on")
                } else {
                    fl!("shell-switch-off")
                }),
                *on,
            ),
            PanelControlEnd::SwitchUntil => (Some(description.clone()), true),
            PanelControlEnd::Status(status) => (Some(status.clone()), false),
            PanelControlEnd::Navigate => (None, false),
            PanelControlEnd::NavigateActive => (None, true),
            PanelControlEnd::NavigateSwitch { on, .. } => (None, *on),
        };
        return panel_tile(
            icon,
            title,
            status,
            active,
            matches!(
                end,
                PanelControlEnd::Navigate
                    | PanelControlEnd::NavigateActive
                    | PanelControlEnd::NavigateSwitch { .. }
            ),
            node,
            context.primary,
            context.focused,
        );
    }
    let palette = crate::theme::palette();
    let toggle = matches!(
        end,
        PanelControlEnd::Toggle(_) | PanelControlEnd::Switch(_) | PanelControlEnd::SwitchUntil
    );
    // One meaning for an icon disc everywhere: accent-filled while its
    // feature is on or connected, neutral otherwise.
    let active = matches!(
        end,
        PanelControlEnd::Toggle(true)
            | PanelControlEnd::Switch(true)
            | PanelControlEnd::NavigateActive
            | PanelControlEnd::NavigateSwitch { on: true, .. }
    );
    let (icon_color, icon_fill) = if active {
        (palette.on_accent, palette.accent)
    } else {
        (palette.text, palette.text.scale_alpha(0.09))
    };
    let trailing: Element<'_, Message> = match end {
        PanelControlEnd::NavigateSwitch { on, toggle } => {
            let toggle = toggle.map(|toggle| *toggle);
            let chevron = circled_chevron();
            canopa_ui::direction::row([
                canopa_ui::accessibility::semantic(
                    Node::switch(title.clone(), on)
                        .key(format!("{}/switch", context.key))
                        .disabled(toggle.is_none())
                        .on_click(toggle.clone()),
                    iced::widget::button(switch_track(on))
                        .padding([6, 4])
                        .on_press_maybe(toggle)
                        .style(|_, _| iced::widget::button::Style::default()),
                ),
                chevron,
            ])
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        }
        PanelControlEnd::Navigate | PanelControlEnd::NavigateActive => circled_chevron(),
        PanelControlEnd::Switch(on) => switch_track(on),
        PanelControlEnd::SwitchUntil => switch_track(true),
        PanelControlEnd::Status(label) => crate::theme::text(label)
            .size(crate::theme::label_size())
            .style(canopa_ui::muted)
            .into(),
        PanelControlEnd::Toggle(active) => {
            let knob =
                container(iced::widget::Space::new().width(12).height(12)).style(move |_| {
                    container::Style::default()
                        .background(if active {
                            palette.on_accent
                        } else {
                            palette.text
                        })
                        .border(iced::Border::default().rounded(6))
                });
            canopa_ui::direction::row([
                crate::theme::strong_text(if active {
                    fl!("shell-switch-on")
                } else {
                    fl!("shell-switch-off")
                })
                .size(crate::theme::label_size())
                .style(canopa_ui::muted)
                .into(),
                container(knob)
                    .width(34)
                    .height(20)
                    .padding(4)
                    // The knob sits at the trailing edge when on.
                    .align_x(if active {
                        canopa_ui::direction::end()
                    } else {
                        canopa_ui::direction::start()
                    })
                    .align_y(Alignment::Center)
                    .style(move |_| {
                        container::Style::default()
                            .background(if active {
                                palette.accent
                            } else {
                                palette.muted.scale_alpha(0.4)
                            })
                            .border(iced::Border::default().rounded(10))
                    })
                    .into(),
            ])
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
    };
    let icon = container(crate::theme::icon(icon, 19.0, icon_color))
        .center(34)
        .style(move |_| {
            container::Style::default()
                .background(icon_fill)
                .border(iced::Border::default().rounded(17))
        });
    let title = crate::theme::strong_text(title);
    let description_empty = description.is_empty();
    let description = crate::theme::text(description)
        .size(crate::theme::label_size() + 1.0)
        .style(canopa_ui::muted);
    let content: Element<'_, Message> = if context.paired_toggle {
        let status: Element<'_, Message> = if toggle {
            trailing
        } else {
            canopa_ui::direction::row([description.width(Length::Fill).into(), trailing])
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
        };
        column![
            canopa_ui::direction::row([icon.into(), title.into()])
                .spacing(8)
                .align_y(Alignment::Center),
            status,
        ]
        .spacing(5)
        .width(Length::Fill)
        .into()
    } else {
        let mut text = column![title.align_x(canopa_ui::direction::text_start())]
            .spacing(3)
            .width(Length::Fill);
        if !description_empty {
            text = text.push(description.align_x(canopa_ui::direction::text_start()));
        }
        canopa_ui::direction::row([icon.into(), text.into(), trailing])
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
    };
    semantic(
        node,
        crate::theme::action(
            content,
            context.primary,
            canopa_ui::Action::Quiet,
            // A full row sits in a frame that shows focus itself: one outline.
            context.focused && context.paired_toggle,
        )
        .padding(if context.paired_toggle {
            [2, 3]
        } else {
            [8, 6]
        })
        .width(iced::Length::Fill),
    )
}

/// The switch drawn for Quick settings radios: a pill track with a knob at
/// the trailing edge while on.
fn switch_track<'a>(active: bool) -> Element<'a, Message> {
    let palette = crate::theme::palette();
    let knob = container(iced::widget::Space::new().width(14).height(14)).style(move |_| {
        container::Style::default()
            .background(if active {
                palette.on_accent
            } else {
                palette.text
            })
            .border(iced::Border::default().rounded(7))
    });
    container(knob)
        .width(38)
        .height(22)
        .padding(4)
        .align_x(if active {
            canopa_ui::direction::end()
        } else {
            canopa_ui::direction::start()
        })
        .align_y(Alignment::Center)
        .style(move |_| {
            container::Style::default()
                .background(if active {
                    palette.accent
                } else {
                    palette.muted.scale_alpha(0.4)
                })
                .border(iced::Border::default().rounded(11))
        })
        .into()
}

fn mix(a: iced::Color, b: iced::Color, t: f32) -> iced::Color {
    iced::Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// A Quick settings tile: the whole surface is the control. Toggles fill with
/// the accent surface while on; links to a provider end with a chevron.
#[allow(clippy::too_many_arguments)]
pub(super) fn panel_tile<'a>(
    icon: &'static [u8],
    title: String,
    status: Option<String>,
    active: bool,
    navigate: bool,
    node: canopa_ui::accessibility::Node<Message>,
    primary: Option<Message>,
    focused: bool,
) -> Element<'a, Message> {
    panel_tile_with_details(
        icon, title, status, active, node, primary, None, navigate, focused,
    )
}

/// The shared tile body. `details` adds a chevron that opens the control's
/// panel; it carries the message and the tile's accessibility key.
#[allow(clippy::too_many_arguments)]
fn panel_tile_with_details<'a>(
    icon: &'static [u8],
    title: String,
    status: Option<String>,
    active: bool,
    node: canopa_ui::accessibility::Node<Message>,
    primary: Option<Message>,
    details: Option<(Message, String)>,
    chevron: bool,
    focused: bool,
) -> Element<'a, Message> {
    use iced::widget::{button, column};
    let palette = crate::theme::palette();
    let disabled = primary.is_none();
    // "On" fills the tile with a deep accent and dark text, unmistakable at a
    // glance; "Off" keeps the raised card.
    let ink = if active {
        palette.on_accent
    } else {
        palette.text
    };
    let soft = if active {
        palette.on_accent.scale_alpha(0.78)
    } else {
        palette.muted
    };
    // On, the disc is dark with an accent glyph: the brightest mark on the tile.
    let badge = container(crate::theme::icon(
        icon,
        18.0,
        if active { palette.accent } else { ink },
    ))
    .center(30)
    .style(move |_| {
        container::Style::default()
            .background(if active {
                palette.on_accent.scale_alpha(0.82)
            } else {
                palette.text.scale_alpha(0.09)
            })
            .border(iced::Border::default().rounded(15))
    });
    let title_label = title.clone();
    // A long device name ends in an ellipsis within the space the tile gives
    // its text, instead of running into the divider and chevron.
    let status_size = crate::theme::label_size();
    let body_size = crate::theme::body_size();
    let text = iced::widget::responsive(move |space| {
        let room = space.width.max(24.0);
        let mut text = column![
            crate::theme::strong_text(crate::theme::ellipsize(&title, room, body_size))
                .color(ink)
                .wrapping(iced::widget::text::Wrapping::None)
                .align_x(canopa_ui::direction::text_start())
        ]
        .spacing(1)
        .width(Length::Fill);
        if let Some(status) = &status {
            text = text.push(
                crate::theme::text(crate::theme::ellipsize(status, room, status_size))
                    .size(status_size)
                    .color(soft)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .align_x(canopa_ui::direction::text_start()),
            );
        }
        container(text)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .into()
    });
    let split = details.is_some();
    let mut cells: Vec<Element<'a, Message>> = vec![badge.into(), text.into()];
    if details.is_none() && chevron {
        cells.push(
            crate::theme::text(canopa_ui::direction::forward_chevron())
                .size(18)
                .color(soft)
                .into(),
        );
    }
    let card = crate::theme::ui(canopa_theme::UiKind::Card);
    let radius = card.radius[0].px();
    if let Some((open, key)) = details {
        // One tile, clearly divided: its body switches the radio, and a
        // full-height area past a divider, with its own hover, opens settings.
        cells.push(
            container(iced::widget::Space::new().width(1).height(Length::Fill))
                .padding([10, 0])
                .style(move |_| container::Style::default().background(ink.scale_alpha(0.3)))
                .into(),
        );
        cells.push(canopa_ui::accessibility::semantic(
            canopa_ui::accessibility::Node::button(fl!(
                "shell-tile-details",
                name = title_label.clone()
            ))
            .key(format!("{key}/details"))
            .on_click(Some(open.clone())),
            button(
                container(
                    crate::theme::text(canopa_ui::direction::forward_chevron())
                        .size(18)
                        .color(ink),
                )
                .center(Length::Fill),
            )
            .padding(0)
            .width(40)
            .height(Length::Fill)
            .on_press(open)
            .style(move |_, status| {
                let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: engaged.then(|| ink.scale_alpha(0.14).into()),
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                }
            }),
        ));
    }
    let content = canopa_ui::direction::row(cells)
        .spacing(if split { 7 } else { 8 })
        .height(Length::Fill)
        .align_y(Alignment::Center);
    canopa_ui::accessibility::semantic(
        node,
        button(
            container(content)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding(if split {
            // The details area reaches the tile's trailing edge.
            let (left, right) = if canopa_ui::direction::is_rtl() {
                (0.0, 7.0)
            } else {
                (7.0, 0.0)
            };
            iced::Padding {
                top: 0.0,
                bottom: 0.0,
                left,
                right,
            }
        } else {
            iced::Padding {
                top: 8.0,
                bottom: 8.0,
                left: 10.0,
                right: 10.0,
            }
        })
        .width(Length::Fill)
        .height(64)
        .on_press_maybe(primary)
        .style(move |theme, status| {
            let colors = canopa_ui::colors(theme);
            let resting = if active {
                mix(colors.raised, colors.accent, 0.82)
            } else {
                colors.raised
            };
            let engaged = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if engaged {
                        mix(resting, colors.text, 0.08)
                    } else {
                        resting
                    }
                    .into(),
                ),
                text_color: if disabled { colors.disabled } else { ink },
                border: iced::Border {
                    color: colors.focus,
                    width: if focused { 2.0 } else { 0.0 },
                    radius: radius.into(),
                },
                ..Default::default()
            }
        }),
    )
}

/// The name in front of a Quick settings level slider ("Volume", "Brightness"),
/// in a column as wide as the longest of them, so every track starts and ends
/// at the same place.
pub(crate) fn level_label<'a>(label: String) -> Element<'a, Message> {
    let size = crate::theme::label_size();
    let width = [fl!("shell-osd-volume"), fl!("shell-osd-brightness")]
        .iter()
        .map(|name| crate::theme::text_width(name, size))
        .fold(0.0_f32, f32::max)
        .ceil()
        + 2.0;
    container(
        crate::theme::text(label)
            .size(size)
            .style(canopa_ui::muted)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(width)
    .into()
}

#[cfg(test)]
mod tests {
    use crate::config::{ColorValue, Style, ThemeToken, Weight};

    #[test]
    fn configured_nerd_icons_use_symbol_metrics_without_changing_text_fonts() {
        let style = crate::config::ResolvedStyle {
            weight: Some(Weight::Bold),
            ..Default::default()
        };
        for icon in ["", "󰁾", "󱐋"] {
            let font = super::segment_font(icon, style);
            assert_eq!(
                font.family,
                iced::font::Family::Name("Symbols Nerd Font Mono")
            );
            assert_eq!(font.weight, iced::font::Weight::Bold);
        }
        for text in ["Quarterly planning", "42%", "◆", " Wi-Fi", "", "󰁾󱐋"] {
            let font = super::segment_font(text, style);
            assert_eq!(font.family, crate::theme::font().family);
            assert_eq!(font.weight, iced::font::Weight::Bold);
        }
    }

    #[test]
    fn bar_formats_keep_icon_and_text_sizes_across_layouts_and_fallbacks() {
        use crate::config::{FormatConfig, FormatMode, FormatTemplate, SegmentStyles};
        let mut template = FormatTemplate::parse(
            &["{icon}", "{value}", "{icon} {value}"],
            &["icon", "value"],
            "test.format",
        )
        .unwrap();
        let values = [("icon", "⚡".into()), ("value", "75%".into())];
        for mode in [FormatMode::Collapsed, FormatMode::Horizontal] {
            let format = FormatConfig {
                collapsed: Some(template.clone()),
                ..Default::default()
            };
            let segments =
                super::render_format_segments(&format, mode, &values, None, &Style::default())
                    .unwrap();
            assert_eq!(
                segments
                    .iter()
                    .map(|(_, style)| style.size)
                    .collect::<Vec<_>>(),
                vec![Some(20.0), Some(12.0), Some(12.0)]
            );
            assert_eq!(segments[2].0, "⚡ 75%");

            let segments = super::render_format_segments(
                &format,
                mode,
                &values,
                None,
                &Style {
                    size: Some(19.0),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(segments.iter().all(|(_, style)| style.size == Some(19.0)));
        }
        template.set_segment_styles(
            0,
            SegmentStyles::Stateful {
                default: Some(Style {
                    size: Some(18.0),
                    ..Default::default()
                }),
                by_state: vec![(
                    "critical".into(),
                    Style {
                        size: Some(22.0),
                        ..Default::default()
                    },
                )],
            },
        );
        let format = FormatConfig {
            collapsed: Some(template),
            ..Default::default()
        };
        for (state, expected) in [(None, 18.0), (Some("critical"), 22.0)] {
            let segments = super::render_format_segments(
                &format,
                FormatMode::Horizontal,
                &values,
                state,
                &Style {
                    size: Some(14.0),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(segments[0].1.size, Some(expected));
            assert_eq!(segments[1].1.size, Some(14.0));
        }
        let panel = super::render_format_segments(
            &format,
            FormatMode::Expanded,
            &values,
            None,
            &Style::default(),
        )
        .unwrap();
        assert_eq!(
            panel[1].1.size, None,
            "expanded content keeps its existing fallback"
        );
    }

    #[test]
    fn bar_style_resolves_as_fallback_text_style() {
        let bar_style = Style {
            color: Some(ColorValue::Token(ThemeToken::Accent)),
            size: Some(14.0),
            weight: Some(Weight::Bold),
        };

        let resolved = super::fallback_resolved_style(&bar_style);

        assert_eq!(resolved.color, Some(crate::theme::palette().accent));
        assert_eq!(resolved.size, Some(14.0));
        assert_eq!(resolved.weight, Some(Weight::Bold));
    }

    #[test]
    fn formatted_segments_helper_constructs_unrotated_and_rotated_content() {
        let segments = vec![("Hello".to_string(), crate::config::ResolvedStyle::default())];

        let _ = super::formatted_segments_content(
            segments.clone(),
            12,
            crate::theme::palette().text,
            crate::config::ResolvedContentRotation::None,
        );
        let _ = super::formatted_segments_content(
            segments.clone(),
            12,
            crate::theme::palette().text,
            crate::config::ResolvedContentRotation::Clockwise,
        );
        let _ = super::formatted_segments_content(
            segments,
            12,
            crate::theme::palette().text,
            crate::config::ResolvedContentRotation::CounterClockwise,
        );
    }

    #[test]
    fn rotated_canvas_metrics_do_not_force_extra_lines_in_styled_titles() {
        use iced::advanced::text::{self, Paragraph};
        for title in [
            "AAAAAAAAAAAAAAAAAAAAAA",
            "Bold focused-window title",
            "Àgjpq — Résumé\nSecond line",
        ] {
            let style = crate::config::ResolvedStyle {
                size: Some(16.0),
                weight: Some(Weight::Bold),
                ..Default::default()
            };
            let segments = vec![super::FormattedSegmentVisual::Text {
                text: title.into(),
                style,
            }];
            let (width, height) = super::visual_segments_canvas_size(&segments, 12);
            let rendered = iced::advanced::graphics::text::Paragraph::with_text(text::Text {
                content: title,
                bounds: iced::Size::new(width, f32::INFINITY),
                size: iced::Pixels(16.0),
                line_height: text::LineHeight::Relative(1.2),
                font: super::segment_font(title, style),
                align_x: text::Alignment::Left,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::default(),
            });
            assert_eq!(
                rendered.buffer().layout_runs().count(),
                title.lines().count()
            );
            assert!(rendered.min_height() <= height);
        }
    }

    #[test]
    fn rotated_canvas_text_metrics_are_not_full_em_per_character() {
        let title = "Quarterly planning";
        let segments = vec![super::FormattedSegmentVisual::Text {
            text: title.to_string(),
            style: crate::config::ResolvedStyle {
                size: Some(12.0),
                ..Default::default()
            },
        }];

        let (width, _) = super::visual_segments_canvas_size(&segments, 12);

        assert!(width < title.chars().count() as f32 * 12.0 * 0.75);
    }

    #[test]
    fn rotated_canvas_centers_text_within_reserved_segment_space() {
        let layout = super::visual_segment_canvas_text_layout(
            iced::Point::new(-120.0, -10.0),
            240.0,
            20.0,
            super::CanvasTextAlignment::Center,
        );

        assert_eq!(layout.position.x, 0.0);
        assert_eq!(layout.align_x, iced::alignment::Horizontal::Center);
    }

    #[test]
    fn rotated_canvas_anchors_multi_segment_text_at_segment_start() {
        let layout = super::visual_segment_canvas_text_layout(
            iced::Point::new(20.0, -10.0),
            240.0,
            20.0,
            super::CanvasTextAlignment::Start,
        );

        assert_eq!(layout.position.x, 20.0);
        assert_eq!(layout.align_x, iced::alignment::Horizontal::Left);
    }

    #[test]
    fn formatted_visual_segments_helper_constructs_image_content() {
        let path = std::env::temp_dir().join(format!(
            "canopa-shell-focused-window-icon-{}.svg",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"></svg>"#,
        )
        .unwrap();
        let segments = vec![super::FormattedSegmentVisual::Image {
            path: path.clone(),
            fallback_text: "□".to_string(),
            style: crate::config::ResolvedStyle {
                size: Some(14.0),
                ..Default::default()
            },
        }];

        let _ = super::formatted_segment_visuals_content(
            segments.clone(),
            12,
            crate::theme::palette().text,
            crate::config::ResolvedContentRotation::None,
        );
        let _ = super::formatted_segment_visuals_content(
            segments,
            12,
            crate::theme::palette().text,
            crate::config::ResolvedContentRotation::Clockwise,
        );

        let _ = std::fs::remove_file(path);
    }
}
