//! Keyboard layouts and options from the XKB registry, so the Keyboard page can
//! show "French (AZERTY)" for `fr` with variant `azerty`. The codes stay the
//! stored value; names are only shown, in the registry's English.
use std::path::PathBuf;
use std::sync::OnceLock;

/// A layout and its variant, as XKB names them; most layouts have none chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub code: String,
    pub variant: String,
}

/// What the registry describes.
#[derive(Default)]
struct Registry {
    /// Layouts and variants with their descriptions, by description.
    layouts: Vec<(Layout, String)>,
    /// Option codes with their descriptions.
    options: Vec<(String, String)>,
}

/// Read once; empty when XKB's rules are not installed.
fn known() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        registry()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|text| parse(&text))
            .unwrap_or_default()
    })
}

/// Every layout and variant with its description, sorted by description.
pub fn all() -> &'static [(Layout, String)] {
    &known().layouts
}

/// Layouts whose description has every word of `query`, or whose code is
/// `query`: those first, then descriptions that begin with it.
pub fn search(query: &str) -> Vec<&'static (Layout, String)> {
    find(all(), query)
}

fn find<'a>(layouts: &'a [(Layout, String)], query: &str) -> Vec<&'a (Layout, String)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let rank = |(layout, name): &(Layout, String)| {
        let name = name.to_lowercase();
        if layout.code == query && layout.variant.is_empty() {
            Some(0)
        } else if name.starts_with(&query) {
            Some(1)
        } else {
            query
                .split_whitespace()
                .all(|word| name.contains(word))
                .then_some(2)
        }
    };
    let mut found: Vec<_> = layouts
        .iter()
        .filter_map(|entry| Some((rank(entry)?, entry)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, entry)| entry).collect()
}

impl Layout {
    /// Its description, or its codes when the registry doesn't know them.
    pub fn name(&self) -> String {
        match all().iter().find(|(layout, _)| layout == self) {
            Some((_, name)) => name.clone(),
            None if self.variant.is_empty() => self.code.clone(),
            None => format!("{} ({})", self.code, self.variant),
        }
    }
}

/// The layouts in XKB's two parallel lists; empty codes are dropped.
pub fn list(layouts: &str, variants: &str) -> Vec<Layout> {
    let mut variants = variants.split(',').map(str::trim);
    layouts
        .split(',')
        .map(|code| Layout {
            code: code.trim().into(),
            variant: variants.next().unwrap_or_default().into(),
        })
        .filter(|layout| !layout.code.is_empty())
        .collect()
}

/// The names of the layouts in XKB's two lists, as one line of text.
pub fn names(layouts: &str, variants: &str) -> String {
    list(layouts, variants)
        .iter()
        .map(Layout::name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// XKB's layout and variant lists for `list`. The variants are empty when no
/// layout has one.
pub fn codes(list: &[Layout]) -> (String, String) {
    let join = |part: fn(&Layout) -> &str| list.iter().map(part).collect::<Vec<_>>().join(",");
    let variants = if list.iter().any(|layout| !layout.variant.is_empty()) {
        join(|layout| &layout.variant)
    } else {
        String::new()
    };
    (join(|layout| &layout.code), variants)
}

/// A part of the keyboard that XKB options change, with the codes Settings
/// offers for it. Other codes are shown and kept until another is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The keys that switch between layouts.
    Switch,
    Compose,
    CapsLock,
}

impl Choice {
    pub fn codes(self) -> &'static [&'static str] {
        match self {
            Self::Switch => &[
                "grp:alt_shift_toggle",
                "grp:ctrl_shift_toggle",
                "grp:shifts_toggle",
                "grp:toggle",
                "grp:caps_toggle",
                "grp:menu_toggle",
            ],
            Self::Compose => &[
                "compose:ralt",
                "compose:rctrl",
                "compose:rwin",
                "compose:menu",
                "compose:caps",
            ],
            Self::CapsLock => &[
                "caps:escape_shifted_capslock",
                "caps:escape",
                "ctrl:nocaps",
                "caps:backspace",
                "caps:swapescape",
                "caps:none",
            ],
        }
    }

    fn covers(self, option: &str) -> bool {
        match self {
            Self::Switch => option.starts_with("grp:"),
            Self::Compose => option.starts_with("compose:"),
            Self::CapsLock => {
                option.starts_with("caps:") || ["ctrl:nocaps", "ctrl:swapcaps"].contains(&option)
            }
        }
    }

    /// The code in `options` for this choice.
    pub fn chosen(self, options: &str) -> Option<&str> {
        options
            .split(',')
            .map(str::trim)
            .find(|option| self.covers(option))
    }

    /// `options` with `code` in place of what was chosen; `None` chooses nothing.
    pub fn with(self, options: &str, code: Option<&str>) -> String {
        options
            .split(',')
            .map(str::trim)
            .filter(|option| !option.is_empty() && !self.covers(option))
            .chain(code)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// What the registry says `option` does, or the code itself.
pub fn option_name(option: &str) -> String {
    known()
        .options
        .iter()
        .find(|(code, _)| code == option)
        .map_or_else(|| option.to_owned(), |(_, name)| name.clone())
}

fn registry() -> Option<PathBuf> {
    let roots = std::env::var_os("XKB_CONFIG_ROOT")
        .map(PathBuf::from)
        .into_iter()
        .chain([PathBuf::from("/usr/share/X11/xkb")]);
    for root in roots {
        for rules in ["evdev.xml", "base.xml"] {
            let path = root.join("rules").join(rules);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn parse(text: &str) -> Registry {
    // The registry declares its DTD, which the parser refuses by default.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let Ok(document) = roxmltree::Document::parse_with_options(text, options) else {
        return Registry::default();
    };
    // An entry's code and description.
    let item = |node: roxmltree::Node<'_, '_>| -> Option<(String, String)> {
        let item = node
            .children()
            .find(|node| node.has_tag_name("configItem"))?;
        let field = |tag: &str| {
            item.children()
                .find(|node| node.has_tag_name(tag))
                .and_then(|node| node.text())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        Some((field("name")?, field("description")?))
    };
    let named = |tag: &'static str| {
        document
            .descendants()
            .filter(move |node| node.has_tag_name(tag))
    };
    let mut layouts: Vec<(Layout, String)> = Vec::new();
    for layout in named("layout") {
        let Some((code, name)) = item(layout) else {
            continue;
        };
        let variants = layout
            .descendants()
            .filter(|node| node.has_tag_name("variant"))
            .filter_map(item);
        for (variant, name) in std::iter::once((String::new(), name)).chain(variants) {
            let code = code.clone();
            layouts.push((Layout { code, variant }, name));
        }
    }
    layouts.sort_by_key(|(_, name)| name.to_lowercase());
    layouts.dedup_by(|a, b| a.0 == b.0);
    Registry {
        layouts,
        options: named("option").filter_map(item).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(code: &str, variant: &str) -> Layout {
        Layout {
            code: code.into(),
            variant: variant.into(),
        }
    }

    #[test]
    fn layouts_variants_and_options_are_read_with_their_descriptions() {
        let text = r#"<?xml version="1.0"?><!DOCTYPE xkbConfigRegistry SYSTEM "xkb.dtd"><xkbConfigRegistry><layoutList>
            <layout><configItem><name>us</name><description>English (US)</description></configItem></layout>
            <layout><configItem><name>fr</name><description>French</description></configItem>
              <variantList><variant><configItem><name>azerty</name><description>French (AZERTY)</description></configItem></variant></variantList></layout>
            </layoutList><optionList><group><configItem><name>grp</name><description>Switching to another layout</description></configItem>
              <option><configItem><name>grp:alt_shift_toggle</name><description>Alt+Shift</description></configItem></option></group>
            </optionList></xkbConfigRegistry>"#;
        let registry = parse(text);
        assert_eq!(
            registry.layouts,
            [
                (layout("us", ""), "English (US)".into()),
                (layout("fr", ""), "French".into()),
                (layout("fr", "azerty"), "French (AZERTY)".into()),
            ]
        );
        assert_eq!(
            registry.options,
            [("grp:alt_shift_toggle".into(), "Alt+Shift".into())]
        );
    }

    #[test]
    fn layouts_keep_their_variants_when_the_list_changes() {
        let mut layouts = list(" us , fr,,de", ",azerty");
        assert_eq!(
            layouts,
            [layout("us", ""), layout("fr", "azerty"), layout("de", "")]
        );
        layouts.remove(0);
        assert_eq!(codes(&layouts), ("fr,de".into(), "azerty,".into()));
        layouts.remove(0);
        assert_eq!(codes(&layouts), ("de".into(), String::new()));
    }

    #[test]
    fn layouts_are_found_by_words_or_code() {
        let layouts = [
            ("ca", "", "French (Canada)"),
            ("fr", "", "French"),
            ("fr", "azerty", "French (AZERTY)"),
            ("ch", "fr", "French (Switzerland)"),
            ("us", "", "English (US)"),
        ]
        .map(|(code, variant, name)| (layout(code, variant), name.to_owned()));
        let names = |query| {
            find(&layouts, query)
                .into_iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("azerty fr"), ["French (AZERTY)"]);
        assert_eq!(names("fr")[0], "French");
        assert_eq!(names("fr").len(), 4);
        assert!(names(" ").is_empty());
    }

    #[test]
    fn a_choice_replaces_its_own_options_only() {
        let options = "grp:toggle, compose:ralt,grp_led:scroll,ctrl:nocaps";
        assert_eq!(Choice::Switch.chosen(options), Some("grp:toggle"));
        assert_eq!(Choice::CapsLock.chosen(options), Some("ctrl:nocaps"));
        assert_eq!(
            Choice::CapsLock.with(options, Some("caps:escape")),
            "grp:toggle,compose:ralt,grp_led:scroll,caps:escape"
        );
        assert_eq!(
            Choice::Switch.with(options, None),
            "compose:ralt,grp_led:scroll,ctrl:nocaps"
        );
        assert_eq!(Choice::Compose.chosen(""), None);
    }

    /// Codes that XKB drops would make the page's choices do nothing.
    #[test]
    fn every_offered_option_is_in_the_registry() {
        if known().options.is_empty() {
            return;
        }
        for choice in [Choice::Switch, Choice::Compose, Choice::CapsLock] {
            for code in choice.codes() {
                assert_ne!(option_name(code), *code, "unknown option");
                assert!(choice.covers(code));
            }
        }
    }
}
