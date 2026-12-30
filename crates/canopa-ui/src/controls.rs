//! The controls Canopa's application windows share: how surfaces blend, and how
//! buttons, segments and selections look. Windows compose them; they carry no
//! messages of their own.
use crate::colors;
use iced::{
    Border, Color, Theme,
    widget::{button, container},
};

pub const CARD_RADIUS: f32 = 12.0;
pub const CONTROL_RADIUS: f32 = 8.0;

/// `from` moved `amount` of the way toward `to`, opaque.
pub fn blend(from: Color, to: Color, amount: f32) -> Color {
    Color {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: 1.0,
    }
}
/// Whether the theme is a dark appearance.
pub fn dark(theme: &Theme) -> bool {
    theme.extended_palette().is_dark
}
/// A divider quiet enough to separate rows inside a card.
pub fn hairline(theme: &Theme) -> Color {
    let p = colors(theme);
    blend(p.surface, p.border, if dark(theme) { 0.45 } else { 0.5 })
}
/// The accent washed into a surface: selected rows and segments.
pub fn selection(theme: &Theme) -> Color {
    let p = colors(theme);
    blend(p.surface, p.accent, if dark(theme) { 0.26 } else { 0.2 })
}
/// Foreground for text drawn on [`selection`]: the accent when it reads
/// there, the text colour otherwise.
pub fn on_selection(theme: &Theme) -> Color {
    let p = colors(theme);
    let rgb = |c: Color| {
        canopa_theme::Rgb(
            (c.r * 255.0).round() as u8,
            (c.g * 255.0).round() as u8,
            (c.b * 255.0).round() as u8,
        )
    };
    if rgb(p.accent).contrast(rgb(selection(theme))) >= 4.5 {
        p.accent
    } else {
        p.text
    }
}

/// How a push button presents itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treatment {
    /// The one action a section or page leads with.
    Primary,
    /// Every other action: a filled, outlined button.
    Secondary,
    /// The chosen segment of a segmented control.
    Selected,
    /// An action that removes or forgets something.
    Destructive,
    /// A borderless action inside dense rows.
    Flat,
}
impl From<crate::Action> for Treatment {
    fn from(action: crate::Action) -> Self {
        match action {
            crate::Action::Primary => Treatment::Primary,
            crate::Action::Normal => Treatment::Secondary,
            crate::Action::Quiet => Treatment::Secondary,
            crate::Action::Destructive => Treatment::Destructive,
        }
    }
}

pub fn button_style(theme: &Theme, status: button::Status, treatment: Treatment) -> button::Style {
    let p = colors(theme);
    let disabled = status == button::Status::Disabled;
    let hovered = status == button::Status::Hovered;
    let pressed = status == button::Status::Pressed;
    let lean = if pressed {
        0.14
    } else if hovered {
        0.08
    } else {
        0.0
    };
    let (background, foreground, border) = match treatment {
        // Unavailable actions lose their fill and most of their contrast.
        // A faint fill without a border: plainly not pressable.
        _ if disabled && treatment != Treatment::Selected => (
            blend(p.surface, p.text, 0.04),
            p.disabled,
            Color::TRANSPARENT,
        ),
        Treatment::Primary => (
            blend(p.accent, p.text, lean * if dark(theme) { 1.6 } else { 0.9 }),
            p.on_accent,
            Color::TRANSPARENT,
        ),
        Treatment::Selected => (
            selection(theme),
            on_selection(theme),
            blend(p.surface, p.accent, 0.5),
        ),
        Treatment::Secondary | Treatment::Destructive => (
            blend(p.raised, p.text, lean),
            if disabled {
                p.disabled
            } else if treatment == Treatment::Destructive {
                p.danger
            } else {
                p.text
            },
            if disabled {
                hairline(theme)
            } else {
                blend(p.raised, p.border, 0.45)
            },
        ),
        Treatment::Flat => (
            if lean > 0.0 {
                blend(p.surface, p.text, lean * 0.8)
            } else {
                Color::TRANSPARENT
            },
            if disabled { p.disabled } else { p.text },
            Color::TRANSPARENT,
        ),
    };
    button::Style {
        background: Some(background.into()),
        text_color: foreground,
        border: Border {
            color: border,
            width: if border == Color::TRANSPARENT {
                0.0
            } else {
                1.0
            },
            radius: CONTROL_RADIUS.into(),
        },
        ..Default::default()
    }
}

/// The surface of a text field and a closed pick list.
pub fn field_surface(theme: &Theme) -> Color {
    let p = colors(theme);
    if dark(theme) {
        blend(p.background, p.surface, 0.55)
    } else {
        p.surface
    }
}

/// The track behind the segments of mutually exclusive choices.
pub fn segment_track(theme: &Theme) -> container::Style {
    let p = colors(theme);
    container::Style {
        background: Some(field_surface(theme).into()),
        border: Border {
            color: blend(hairline(theme), p.border, 0.2),
            width: 1.0,
            radius: (CONTROL_RADIUS + 2.0).into(),
        },
        ..Default::default()
    }
}
