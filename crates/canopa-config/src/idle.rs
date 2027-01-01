//! The `idle` block: what happens while nobody uses the computer, and when.
//! `canopa-idle` follows it and Settings writes it.
//!
//! ```kdl
//! idle {
//!     ac {
//!         lock 300          // seconds without use
//!         displays-off 60   // after the lock
//!         suspend 600       // after the displays turn off
//!     }
//!     battery { lock 120; displays-off 30; suspend 300; }
//! }
//! ```
use crate::{Code, Diagnostic};
use kdl::{KdlDocument, KdlEntry, KdlNode};
use std::{
    collections::HashSet,
    ops::{Index, IndexMut, RangeInclusive},
};

/// The delays the block accepts, in seconds.
pub const DELAYS: RangeInclusive<u32> = 5..=86_400;

/// What `canopa-idle` does, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Lock,
    DisplaysOff,
    Suspend,
}

impl Stage {
    pub const ALL: [Self; 3] = [Self::Lock, Self::DisplaysOff, Self::Suspend];

    fn name(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::DisplaysOff => "displays-off",
            Self::Suspend => "suspend",
        }
    }
}

/// Seconds before each [`Stage`], counted from the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delays([u32; 3]);

impl Index<Stage> for Delays {
    type Output = u32;
    fn index(&self, stage: Stage) -> &u32 {
        &self.0[stage as usize]
    }
}

impl IndexMut<Stage> for Delays {
    fn index_mut(&mut self, stage: Stage) -> &mut u32 {
        &mut self.0[stage as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle {
    /// Also for a computer without a battery.
    pub ac: Delays,
    pub battery: Delays,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            ac: Delays([300, 60, 600]),
            battery: Delays([120, 30, 300]),
        }
    }
}

fn fail(node: &KdlNode) -> Diagnostic {
    Diagnostic::new(Code::Schema, Some(node.span().offset()))
}

impl Delays {
    fn parse(mut self, document: &KdlDocument) -> Result<Self, Diagnostic> {
        let mut seen = HashSet::new();
        for node in document.nodes() {
            let fail = || fail(node);
            let stage = Stage::ALL
                .into_iter()
                .find(|stage| stage.name() == node.name().value())
                .ok_or_else(fail)?;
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
            self[stage] = entry
                .value()
                .as_integer()
                .and_then(|seconds| u32::try_from(seconds).ok())
                .filter(|seconds| DELAYS.contains(seconds))
                .ok_or_else(fail)?;
        }
        Ok(self)
    }
}

impl Idle {
    /// The block's children, as [`crate::Document::selected`] returns them.
    pub fn parse(document: &KdlDocument) -> Result<Self, Diagnostic> {
        let mut value = Self::default();
        let mut seen = HashSet::new();
        for node in document.nodes() {
            let (Some(children), [], None, true) = (
                node.children(),
                node.entries(),
                node.ty(),
                seen.insert(node.name().value()),
            ) else {
                return Err(fail(node));
            };
            let delays = match node.name().value() {
                "ac" => &mut value.ac,
                "battery" => &mut value.battery,
                _ => return Err(fail(node)),
            };
            *delays = delays.parse(children)?;
        }
        Ok(value)
    }

    /// Set these delays in the block's children, keeping its comments. A
    /// default is written only over another value.
    pub fn write(&self, document: &mut KdlDocument) {
        let default = Self::default();
        for (name, delays, default) in [
            ("ac", self.ac, default.ac),
            ("battery", self.battery, default.battery),
        ] {
            for stage in Stage::ALL {
                let entry = KdlEntry::new(i128::from(delays[stage]));
                let written = document
                    .get_mut(name)
                    .and_then(|plan| plan.children_mut().as_mut())
                    .and_then(|plan| plan.get_mut(stage.name()));
                if let Some(node) = written {
                    node.entries_mut().clear();
                    node.push(entry);
                } else if delays[stage] != default[stage] {
                    if document.get(name).is_none() {
                        document.nodes_mut().push(KdlNode::new(name));
                    }
                    let plan = document.get_mut(name).expect("the plan was added");
                    let mut node = KdlNode::new(stage.name());
                    node.push(entry);
                    plan.ensure_children().nodes_mut().push(node);
                }
            }
        }
    }
}
