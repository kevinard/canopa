//! The `night-light` block: when the displays turn warmer, and how warm.
//! `canopa-night-light` follows it and Settings writes it.
//!
//! ```kdl
//! night-light {
//!     schedule "times"      // "off" (default), "sunset" or "times"
//!     from "21:00"
//!     to "07:00"
//!     temperature 3500      // kelvin
//! }
//! ```
use crate::{Code, Diagnostic};
use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};
use std::{fmt, ops::RangeInclusive, str::FromStr};

/// The color temperatures the block accepts. The upper end is no change.
pub const TEMPERATURES: RangeInclusive<u16> = 1000..=6500;

/// A time of day in minutes after midnight, written `HH:MM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time(u16);

impl Time {
    pub fn new(hour: u16, minute: u16) -> Option<Self> {
        (hour < 24 && minute < 60).then_some(Self(hour * 60 + minute))
    }
    pub fn hour(self) -> u16 {
        self.0 / 60
    }
    pub fn minute(self) -> u16 {
        self.0 % 60
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour(), self.minute())
    }
}

impl FromStr for Time {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let (hour, minute) = text.split_once(':').ok_or(())?;
        let number = |digits: &str| -> Result<u16, ()> {
            if digits.len() != 2 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(());
            }
            digits.parse().map_err(|_| ())
        };
        Self::new(number(hour)?, number(minute)?).ok_or(())
    }
}

/// When Night light turns on by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Schedule {
    /// Only by hand.
    #[default]
    Off,
    Sunset,
    /// From [`NightLight::from`] to [`NightLight::to`].
    Times,
}

impl Schedule {
    pub const ALL: [Self; 3] = [Self::Off, Self::Sunset, Self::Times];

    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Sunset => "sunset",
            Self::Times => "times",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NightLight {
    pub schedule: Schedule,
    /// Kept while another schedule is chosen.
    pub from: Time,
    pub to: Time,
    /// Kelvin, in [`TEMPERATURES`].
    pub temperature: u16,
}

impl Default for NightLight {
    fn default() -> Self {
        Self {
            schedule: Schedule::Off,
            from: Time(21 * 60),
            to: Time(7 * 60),
            temperature: 3500,
        }
    }
}

impl NightLight {
    /// The block's children, as [`crate::Document::selected`] returns them.
    pub fn parse(document: &KdlDocument) -> Result<Self, Diagnostic> {
        let mut value = Self::default();
        let mut seen = std::collections::HashSet::new();
        for node in document.nodes() {
            let fail = || Diagnostic::new(Code::Schema, Some(node.span().offset()));
            let [entry] = node.entries() else {
                return Err(fail());
            };
            if node.ty().is_some()
                || node.children().is_some()
                || entry.name().is_some()
                || entry.ty().is_some()
                || !seen.insert(node.name().value())
            {
                return Err(fail());
            }
            let time = || {
                let text = entry.value().as_string().ok_or_else(fail)?;
                text.parse::<Time>().map_err(|()| fail())
            };
            match node.name().value() {
                "schedule" => {
                    value.schedule = Schedule::ALL
                        .into_iter()
                        .find(|schedule| entry.value().as_string() == Some(schedule.name()))
                        .ok_or_else(fail)?;
                }
                "from" => value.from = time()?,
                "to" => value.to = time()?,
                "temperature" => {
                    value.temperature = entry
                        .value()
                        .as_integer()
                        .and_then(|kelvin| u16::try_from(kelvin).ok())
                        .filter(|kelvin| TEMPERATURES.contains(kelvin))
                        .ok_or_else(fail)?;
                }
                _ => return Err(fail()),
            }
        }
        if value.from == value.to {
            return Err(Diagnostic::new(Code::Schema, None));
        }
        Ok(value)
    }

    /// Set these values in the block's children, keeping its comments. A
    /// default is written only over another value.
    pub fn write(&self, document: &mut KdlDocument) {
        let default = Self::default();
        let mut put = |name: &str, value: KdlValue, default: bool| match document.get_mut(name) {
            Some(node) => {
                node.entries_mut().clear();
                node.push(KdlEntry::new(value));
            }
            None if default => {}
            None => {
                let mut node = KdlNode::new(name);
                node.push(KdlEntry::new(value));
                document.nodes_mut().push(node);
            }
        };
        put(
            "schedule",
            self.schedule.name().into(),
            self.schedule == default.schedule,
        );
        put(
            "from",
            self.from.to_string().into(),
            self.from == default.from,
        );
        put("to", self.to.to_string().into(), self.to == default.to);
        put(
            "temperature",
            i128::from(self.temperature).into(),
            self.temperature == default.temperature,
        );
    }
}
