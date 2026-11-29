//! Network glyphs shared by the Shell and Settings, so a network looks the same
//! in the bar, the Wi-Fi panel and the Network page.
//!
//! Each glyph is an SVG source on a 24-unit grid, drawn in white with one
//! stroke weight; callers tint it with their SVG widget's colour. Signal bars
//! keep their unlit arcs at a lower opacity, which survives the tint, so
//! strength reads at a glance. Providers name glyphs with freedesktop symbolic
//! icon names ([`Glyph::from_symbol`]); hosts draw them with [`Glyph::source`].
//!
//! ```
//! use canopa_ui::network_glyphs::Glyph;
//! // Bars come from `canopa_services::network::signal_bars`.
//! let glyph = Glyph::Signal(4);
//! assert_eq!(Glyph::from_symbol(glyph.symbol()), Some(glyph));
//! let _svg = glyph.source();
//! ```

/// A network glyph, or a control drawn beside network rows (add, reveal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    /// Wi-Fi signal with 0 to 4 lit bars (`canopa_services::network::signal_bars`).
    Signal(u8),
    /// Wi-Fi switched off.
    WifiOff,
    Ethernet,
    Vpn,
    Hotspot,
    Airplane,
    /// A secured network.
    Lock,
    /// More actions.
    More,
    /// Add something new, such as another network.
    Add,
    /// Show a hidden password.
    Reveal,
    /// Hide a shown password.
    Conceal,
}

const SIGNAL_SYMBOLS: [&str; 5] = [
    "network-wireless-signal-none-symbolic",
    "network-wireless-signal-weak-symbolic",
    "network-wireless-signal-ok-symbolic",
    "network-wireless-signal-good-symbolic",
    "network-wireless-signal-excellent-symbolic",
];

impl Glyph {
    /// The freedesktop symbolic icon name a provider sends for this glyph.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Signal(bars) => SIGNAL_SYMBOLS[usize::from(bars.min(4))],
            Self::WifiOff => "network-wireless-disabled-symbolic",
            Self::Ethernet => "network-wired-symbolic",
            Self::Vpn => "network-vpn-symbolic",
            Self::Hotspot => "network-wireless-hotspot-symbolic",
            Self::Airplane => "airplane-mode-symbolic",
            Self::Lock => "network-wireless-encrypted-symbolic",
            Self::More => "view-more-symbolic",
            Self::Add => "list-add-symbolic",
            Self::Reveal => "view-reveal-symbolic",
            Self::Conceal => "view-conceal-symbolic",
        }
    }

    /// The glyph for a symbolic icon name, when it is one of these.
    pub fn from_symbol(name: &str) -> Option<Self> {
        if let Some(bars) = SIGNAL_SYMBOLS.iter().position(|symbol| *symbol == name) {
            return Some(Self::Signal(bars as u8));
        }
        Some(match name {
            "network-wireless-disabled-symbolic" | "network-wireless-offline-symbolic" => {
                Self::WifiOff
            }
            "network-wired-symbolic" => Self::Ethernet,
            "network-vpn-symbolic" => Self::Vpn,
            "network-wireless-hotspot-symbolic" => Self::Hotspot,
            "airplane-mode-symbolic" => Self::Airplane,
            "network-wireless-encrypted-symbolic" | "changes-prevent-symbolic" => Self::Lock,
            "view-more-symbolic" | "view-more-horizontal-symbolic" => Self::More,
            "list-add-symbolic" => Self::Add,
            "view-reveal-symbolic" => Self::Reveal,
            "view-conceal-symbolic" => Self::Conceal,
            _ => return None,
        })
    }

    /// The glyph as an SVG document.
    pub fn source(self) -> String {
        let body = match self {
            Self::Signal(bars) => signal(bars),
            Self::WifiOff => format!(
                "{}<path d=\"M3.5 3.5l17 17\"/>",
                signal_arcs(|_| true)
            ),
            Self::Ethernet => {
                r#"<rect x="4" y="3.5" width="16" height="12" rx="2"/><path d="M8 7.5v3M12 7.5v3M16 7.5v3M12 15.5v5M7.5 20.5h9"/>"#.into()
            }
            Self::Vpn => {
                r#"<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.3-7.5 9.5-4.3-1.2-7.5-4.9-7.5-9.5V6z"/><rect x="9" y="11" width="6" height="5" rx="1"/><path d="M10.2 11V9.6a1.8 1.8 0 0 1 3.6 0V11"/>"#.into()
            }
            Self::Hotspot => {
                r#"<circle cx="12" cy="12" r="1.6" fill="white" stroke="none"/><path d="M8.6 15.4a4.8 4.8 0 0 1 0-6.8M15.4 8.6a4.8 4.8 0 0 1 0 6.8M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8"/>"#.into()
            }
            Self::Airplane => {
                r#"<path d="M12 2.8c.9 0 1.5 1 1.5 2.2v4.6l7 4.2v1.9l-7-2.1v4.2l2 1.6v1.6L12 20l-3.5 1v-1.6l2-1.6v-4.2l-7 2.1v-1.9l7-4.2V5c0-1.2.6-2.2 1.5-2.2z"/>"#.into()
            }
            Self::Lock => {
                r#"<rect x="4" y="10" width="16" height="11.5" rx="2.5"/><path d="M7.5 10V7a4.5 4.5 0 0 1 9 0v3"/>"#.into()
            }
            Self::More => {
                r#"<g fill="white" stroke="none"><circle cx="5.5" cy="12" r="1.6"/><circle cx="12" cy="12" r="1.6"/><circle cx="18.5" cy="12" r="1.6"/></g>"#.into()
            }
            Self::Add => r#"<path d="M12 5v14M5 12h14"/>"#.into(),
            Self::Reveal => {
                r#"<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="3"/>"#.into()
            }
            Self::Conceal => {
                r#"<path d="M2.5 12S6 5.5 12 5.5c1.6 0 3 .5 4.2 1.2M21.5 12s-1.2 2.2-3.5 4M9.9 18.2c.7.2 1.4.3 2.1.3 6 0 9.5-6.5 9.5-6.5"/><path d="M9.9 14.1a3 3 0 0 1 4.2-4.2M3.5 20.5l17-17"/>"#.into()
            }
        };
        // The glyphs that sit in every row get a heavier stroke, so strength
        // and security read at small sizes.
        let width = match self {
            Self::Signal(_) | Self::WifiOff => 2.4,
            Self::Lock => 2.2,
            _ => 2.0,
        };
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
        )
    }
}

/// The opacity of an unlit signal arc.
const UNLIT: f32 = 0.18;

/// The dot and three arcs of a fan; `opacity(n)` for arc `n`, 0 being the dot.
fn signal_arcs(lit: impl Fn(u8) -> bool) -> String {
    const ARCS: [&str; 3] = [
        "M8.6 15.6a4.8 4.8 0 0 1 6.8 0",
        "M5.4 12.3a9.4 9.4 0 0 1 13.2 0",
        "M2.3 9a14 14 0 0 1 19.4 0",
    ];
    let dot = if lit(0) { 1.0 } else { UNLIT };
    let mut body =
        format!(r#"<circle cx="12" cy="19" r="2" fill="white" stroke="none" opacity="{dot}"/>"#);
    for (index, arc) in (1..).zip(ARCS) {
        // Unlit arcs are thinner as well as dimmer, so the lit ones keep a
        // clear silhouette at row size.
        body.push_str(&if lit(index) {
            format!(r#"<path d="{arc}"/>"#)
        } else {
            format!(r#"<path d="{arc}" opacity="{UNLIT}" stroke-width="{UNLIT_WIDTH}"/>"#)
        });
    }
    body
}

/// The stroke width of an unlit signal arc.
const UNLIT_WIDTH: f32 = 1.4;

fn signal(bars: u8) -> String {
    signal_arcs(|arc| arc < bars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_round_trips_through_its_symbol() {
        let glyphs = (0..=4).map(Glyph::Signal).chain([
            Glyph::WifiOff,
            Glyph::Ethernet,
            Glyph::Vpn,
            Glyph::Hotspot,
            Glyph::Airplane,
            Glyph::Lock,
            Glyph::More,
            Glyph::Add,
            Glyph::Reveal,
            Glyph::Conceal,
        ]);
        for glyph in glyphs {
            assert_eq!(Glyph::from_symbol(glyph.symbol()), Some(glyph));
            assert!(glyph.source().starts_with("<svg"));
        }
        assert_eq!(Glyph::from_symbol("preferences-system-symbolic"), None);
    }

    #[test]
    fn unlit_arcs_stay_visible_but_dimmer_and_thinner() {
        // Two bars: the dot and the first arc lit, the two outer arcs not.
        let two = Glyph::Signal(2).source();
        assert_eq!(two.matches(r#"opacity="1""#).count(), 1, "the dot");
        let unlit = format!(r#"opacity="{UNLIT}" stroke-width="{UNLIT_WIDTH}""#);
        assert_eq!(two.matches(&unlit).count(), 2);
    }
}
