use canopa_theme::{Appearance, ColorValue, Insets, ResolvedStyle, UiKind};
use iced::{
    Color, Font, Padding,
    advanced::graphics::text::{cosmic_text, font_system},
    widget::{button, container},
};
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};

pub fn resolve_color(appearance: &Appearance, value: ColorValue) -> Color {
    match value {
        ColorValue::Role(role) => crate::color(appearance.role(role)),
        ColorValue::Rgba(rgb, alpha) => {
            let mut c = crate::color(rgb);
            c.a = f32::from(alpha) / 255.0;
            c
        }
    }
}
pub fn padding(insets: Insets) -> Padding {
    Padding {
        top: insets.top.px(),
        right: insets.right.px(),
        bottom: insets.bottom.px(),
        left: insets.left.px(),
    }
}
/// Custom borders reserve space between their inner edge and content.
pub fn content_padding(style: ResolvedStyle) -> Padding {
    let mut value = padding(style.padding);
    if style.custom_border {
        let border = style.border_width.px();
        value.top += border;
        value.right += border;
        value.bottom += border;
        value.left += border;
    }
    value
}
pub fn frame(appearance: &Appearance, style: ResolvedStyle) -> container::Style {
    container::Style {
        background: Some(resolve_color(appearance, style.background).into()),
        text_color: Some(resolve_color(appearance, style.foreground)),
        border: iced::Border {
            color: resolve_color(appearance, style.border_color),
            width: style.border_width.px(),
            radius: iced::border::Radius {
                top_left: style.radius[0].px(),
                top_right: style.radius[1].px(),
                bottom_right: style.radius[2].px(),
                bottom_left: style.radius[3].px(),
            },
        },
        ..Default::default()
    }
}

/// One face of an installed font family.
struct Face {
    id: cosmic_text::fontdb::ID,
    monospaced: bool,
}

/// Every name of the installed font families. They are read once and interned
/// for Iced's static font API; configuration strings are never leaked.
static FAMILIES: LazyLock<BTreeMap<&'static str, Face>> = LazyLock::new(|| {
    let mut system = font_system().write().expect("font system");
    let mut names = BTreeMap::<&'static str, Face>::new();
    for face in system.raw().db().faces() {
        for (name, _) in &face.families {
            if !names.contains_key(name.as_str()) {
                names.insert(
                    Box::leak(name.clone().into_boxed_str()),
                    Face {
                        id: face.id,
                        monospaced: face.monospaced,
                    },
                );
            }
        }
    }
    names
});

/// The installed families that draw Latin text, by name, with whether they
/// are fixed-width. This opens every family's file: call it on a worker.
pub fn text_families() -> Vec<(&'static str, bool)> {
    use cosmic_text::skrifa::{FontRef, MetadataProvider};
    FAMILIES
        .iter()
        .filter(|(name, face)| {
            let mut system = font_system().write().expect("font system");
            !name.starts_with('.')
                && system
                    .raw()
                    .db()
                    .with_face_data(face.id, |data, index| {
                        FontRef::from_index(data, index).is_ok_and(|font| {
                            let characters = font.charmap();
                            ['A', 'a', '1'].iter().all(|c| characters.map(*c).is_some())
                        })
                    })
                    .unwrap_or_default()
        })
        .map(|(name, face)| (*name, face.monospaced))
        .collect()
}

/// The installed family called `name`, ignoring case.
pub fn family(name: &str) -> Option<Font> {
    FAMILIES
        .keys()
        .find(|known| known.eq_ignore_ascii_case(name))
        .map(|known| Font::with_name(known))
}

/// Draw `Font::MONOSPACE` in the appearance's fixed-width family, or in
/// fontconfig's when it names none or one that is not installed.
fn use_monospace(name: Option<&str>) {
    /// The family fontconfig chose, and the one in use.
    static CURRENT: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);
    let mut current = CURRENT.lock().expect("monospace family");
    if current
        .as_ref()
        .map_or(name.is_none(), |(_, used)| used.as_deref() == name)
    {
        return;
    }
    let chosen = name.and_then(|name| {
        FAMILIES
            .keys()
            .find(|known| known.eq_ignore_ascii_case(name))
    });
    let mut system = font_system().write().expect("font system");
    let fonts = system.raw();
    let (original, used) = current.get_or_insert_with(|| {
        let original = fonts
            .db()
            .family_name(&cosmic_text::fontdb::Family::Monospace);
        (original.to_owned(), None)
    });
    fonts
        .db_mut()
        .set_monospace_family(chosen.map_or(original.as_str(), |name| name));
    *used = name.map(str::to_owned);
}

/// The first installed family of `appearance`. This also makes
/// `Font::MONOSPACE` follow the appearance.
pub fn font(appearance: &Appearance) -> Font {
    use iced::font::Family;
    use_monospace(appearance.typography().monospace.as_deref());
    for name in &appearance.typography().family {
        let family = match name.as_str() {
            "sans-serif" => Family::SansSerif,
            "serif" => Family::Serif,
            "monospace" => Family::Monospace,
            "cursive" => Family::Cursive,
            "fantasy" => Family::Fantasy,
            _ => match family(name) {
                Some(font) => return font,
                None => continue,
            },
        };
        return Font {
            family,
            ..Font::DEFAULT
        };
    }
    Font::DEFAULT
}

pub fn styled_action<'a, Message: Clone + 'a>(
    content: impl Into<iced::Element<'a, Message>>,
    on_press: Option<Message>,
    treatment: crate::Action,
    focused: bool,
    appearance: &Appearance,
) -> button::Button<'a, Message> {
    let appearance = appearance.clone();
    let style = appearance.style(UiKind::Button);
    button(content)
        .padding(content_padding(style))
        .on_press_maybe(on_press)
        .style(move |theme, status| {
            let mut base = crate::action_style(theme, status, treatment, focused);
            let selected = style.state(
                false,
                status == button::Status::Hovered,
                status == button::Status::Pressed,
                status == button::Status::Disabled,
                focused,
            );
            let overrides = appearance.customization.ui[UiKind::Button as usize];
            let frame = frame(&appearance, selected);
            if overrides.background.is_some() {
                base.background = frame.background;
            }
            if overrides.foreground.is_some() {
                base.text_color = frame.text_color.unwrap();
            }
            base.border.radius = frame.border.radius;
            if style.custom_border {
                base.border.width = frame.border.width;
                base.border.color = frame.border.color;
            }
            if focused && status != button::Status::Disabled {
                base.border.width = base.border.width.max(1.0);
                base.border.color = crate::color(appearance.role(canopa_theme::ColorRole::Focus));
            }
            for (enabled, s) in [
                false,
                status == button::Status::Hovered,
                status == button::Status::Pressed,
                status == button::Status::Disabled,
                focused && status != button::Status::Disabled,
            ]
            .into_iter()
            .zip(style.states)
            {
                if enabled {
                    if let Some(c) = s.background {
                        base.background = Some(resolve_color(&appearance, c).into());
                    }
                    if let Some(c) = s.foreground {
                        base.text_color = resolve_color(&appearance, c);
                    }
                    if let Some(c) = s.border_color {
                        base.border.color = resolve_color(&appearance, c);
                    }
                }
            }
            base
        })
}
