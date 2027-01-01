//! The displays' colors, through `wlr-gamma-control-unstable-v1`.
//!
//! The compositor restores a display's own colors when its control goes away,
//! so nothing stays warm after this program ends. One program at a time can
//! hold a display.
use crate::event_queue::Client;
use anyhow::Result;
use rustix::fs::{MemfdFlags, memfd_create};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Seek, Write},
    os::fd::{AsFd, OwnedFd},
};
use tokio::io::unix::AsyncFd;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{wl_output::WlOutput, wl_registry},
};
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

/// The temperature that leaves the colors as they are.
pub const NEUTRAL: u16 = 6500;
/// Larger ramps than any display has are refused.
const MAX_RAMP: u32 = 65_536;

struct Output {
    object: WlOutput,
    control: Option<ZwlrGammaControlV1>,
    /// The ramp's size, once the compositor grants `control`.
    size: Option<u32>,
    /// The display has no color ramp, or another program holds it.
    refused: bool,
}

#[derive(Default)]
struct State {
    manager: Option<ZwlrGammaControlManagerV1>,
    outputs: BTreeMap<u32, Output>,
    /// `None` while the displays keep their own colors.
    kelvin: Option<u16>,
}

pub struct Displays(Client<State>);

impl Displays {
    /// Connect to `WAYLAND_DISPLAY` and learn its displays, then which of them
    /// can change their colors.
    pub fn connect() -> Result<Self> {
        Client::connect(State::default()).map(Self)
    }

    /// Readable when [`Self::dispatch`] has something to do.
    pub fn socket(&self) -> io::Result<AsyncFd<OwnedFd>> {
        self.0.socket()
    }

    /// Handle everything the compositor sent.
    pub fn dispatch(&mut self) -> Result<()> {
        self.0.dispatch()
    }

    /// Whether a display lets this program change its colors.
    pub fn supported(&self) -> bool {
        let State {
            manager, outputs, ..
        } = &self.0.state;
        manager.is_some() && (outputs.is_empty() || outputs.values().any(|output| !output.refused))
    }

    /// Ask again for the displays that refused.
    pub fn retry(&mut self) -> Result<()> {
        let handle = self.0.handle();
        let State {
            manager, outputs, ..
        } = &mut self.0.state;
        for (id, output) in outputs {
            if output.refused
                && let Some(manager) = manager
            {
                output.ask(*id, manager, &handle);
            }
        }
        self.0.flush()
    }

    /// Show a temperature on every display, also on those connected later;
    /// `None` gives them their own colors back.
    pub fn set(&mut self, kelvin: Option<u16>) -> Result<()> {
        let handle = self.0.handle();
        let state = &mut self.0.state;
        if state.kelvin == kelvin {
            return Ok(());
        }
        state.kelvin = kelvin;
        for id in state.outputs.keys().copied().collect::<Vec<_>>() {
            state.apply(id, &handle);
        }
        self.0.flush()
    }
}

impl Output {
    fn ask(&mut self, id: u32, manager: &ZwlrGammaControlManagerV1, handle: &QueueHandle<State>) {
        if self.control.is_none() {
            self.size = None;
            self.control = Some(manager.get_gamma_control(&self.object, handle, id));
        }
    }
    fn release(&mut self) {
        if let Some(control) = self.control.take() {
            control.destroy();
        }
    }
}

impl State {
    fn apply(&mut self, id: u32, handle: &QueueHandle<Self>) {
        let (Some(manager), Some(output)) = (&self.manager, self.outputs.get_mut(&id)) else {
            return;
        };
        match (self.kelvin, &output.control, output.size) {
            // An unanswered question is released with its answer.
            (None, _, None) | (Some(_), Some(_), None) => {}
            (None, _, Some(_)) => output.release(),
            (Some(kelvin), Some(control), Some(size)) => match ramps(size, kelvin) {
                Ok(file) => control.set_gamma(file.as_fd()),
                Err(error) => eprintln!("canopa-night-light: no memory for a ramp: {error}"),
            },
            (Some(_), None, _) if output.refused => {}
            (Some(_), None, _) => output.ask(id, manager, handle),
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                if interface == ZwlrGammaControlManagerV1::interface().name {
                    let manager = registry.bind(name, 1, handle, ());
                    for (id, output) in &mut state.outputs {
                        output.ask(*id, &manager, handle);
                    }
                    state.manager = Some(manager);
                } else if interface == WlOutput::interface().name {
                    let object = registry.bind(name, version.min(3), handle, ());
                    let mut output = Output {
                        object,
                        control: None,
                        size: None,
                        refused: false,
                    };
                    if let Some(manager) = &state.manager {
                        output.ask(name, manager, handle);
                    }
                    state.outputs.insert(name, output);
                }
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(mut output) = state.outputs.remove(&name) {
                    output.release();
                    if output.object.version() >= 3 {
                        output.object.release();
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrGammaControlV1, u32> for State {
    fn event(
        state: &mut Self,
        control: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        id: &u32,
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        // Events of a control that is already gone say nothing about the
        // display's next one.
        let Some(output) = state
            .outputs
            .get_mut(id)
            .filter(|output| output.control.as_ref() == Some(control))
        else {
            return;
        };
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } if (2..=MAX_RAMP).contains(&size) => {
                output.size = Some(size);
                output.refused = false;
                state.apply(*id, handle);
            }
            _ => {
                output.release();
                output.refused = true;
            }
        }
    }
}

delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ZwlrGammaControlManagerV1);

/// How much of red, green and blue a temperature keeps: Tanner Helland's fit
/// of the black-body colors, relative to [`NEUTRAL`].
fn channels(kelvin: u16) -> [f64; 3] {
    let fit = |kelvin: u16| {
        let hundreds = f64::from(kelvin) / 100.0;
        [
            255.0,
            99.470_802_586_1 * hundreds.ln() - 161.119_568_166_1,
            if hundreds <= 19.0 {
                0.0
            } else {
                138.517_731_223_1 * (hundreds - 10.0).ln() - 305.044_792_730_7
            },
        ]
    };
    let neutral = fit(NEUTRAL);
    let mut channels = fit(kelvin.min(NEUTRAL));
    for (channel, neutral) in channels.iter_mut().zip(neutral) {
        *channel = (*channel / neutral).clamp(0.0, 1.0);
    }
    channels
}

/// The red, green and blue ramps of `size` steps, as the protocol wants them.
fn ramps(size: u32, kelvin: u16) -> io::Result<File> {
    let top = f64::from(size - 1);
    let bytes: Vec<u8> = channels(kelvin)
        .into_iter()
        .flat_map(|channel| {
            (0..size).map(move |step| {
                (f64::from(step) / top * channel * f64::from(u16::MAX)).round() as u16
            })
        })
        .flat_map(u16::to_ne_bytes)
        .collect();
    let mut file = File::from(memfd_create("canopa-night-light", MemfdFlags::CLOEXEC)?);
    file.write_all(&bytes)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn ramps_get_warmer_and_neutral_changes_nothing() {
        let read = |kelvin| {
            let mut bytes = Vec::new();
            ramps(256, kelvin).unwrap().read_to_end(&mut bytes).unwrap();
            let values: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
                .collect();
            assert_eq!(values.len(), 3 * 256);
            [255, 511, 767].map(|last| values[last])
        };
        assert_eq!(read(NEUTRAL), [u16::MAX; 3]);
        assert_eq!(channels(NEUTRAL), [1.0; 3]);
        let [red, green, blue] = read(3500);
        assert_eq!(red, u16::MAX);
        assert!((0.72..0.78).contains(&(f64::from(green) / 65_535.0)));
        assert!((0.50..0.60).contains(&(f64::from(blue) / 65_535.0)));
        let [_, dimmer_green, dimmer_blue] = read(1000);
        assert!(dimmer_green < green && dimmer_blue == 0);
    }
}
