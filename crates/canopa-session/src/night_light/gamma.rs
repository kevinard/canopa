//! The displays' colors, through `wlr-gamma-control-unstable-v1`.
//!
//! The compositor restores a display's own colors when its control goes away,
//! so nothing stays warm after this program ends. One program at a time can
//! hold a display.
use anyhow::{Context, Result};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Seek, Write},
    os::fd::{AsFd, OwnedFd},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::WaylandError,
    delegate_noop,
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

pub struct Displays {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
}

impl Displays {
    /// Connect to `WAYLAND_DISPLAY` and learn its displays.
    pub fn connect() -> Result<Self> {
        let connection = Connection::connect_to_env().context("no Wayland compositor")?;
        let mut queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut state = State::default();
        // The displays, then which of them can change their colors.
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        Ok(Self {
            connection,
            queue,
            state,
        })
    }

    /// Whether a display lets this program change its colors.
    pub fn supported(&self) -> bool {
        let outputs = &self.state.outputs;
        self.state.manager.is_some()
            && (outputs.is_empty() || outputs.values().any(|output| !output.refused))
    }

    /// Ask again for the displays that refused.
    pub fn retry(&mut self) -> Result<()> {
        let handle = self.queue.handle();
        for (id, output) in &mut self.state.outputs {
            if output.refused
                && let Some(manager) = &self.state.manager
            {
                output.ask(*id, manager, &handle);
            }
        }
        self.flush()
    }

    /// The descriptor to wait on before [`Self::dispatch`].
    pub fn descriptor(&self) -> io::Result<OwnedFd> {
        self.connection.as_fd().try_clone_to_owned()
    }

    /// Show a temperature on every display, also on those connected later;
    /// `None` gives them their own colors back.
    pub fn set(&mut self, kelvin: Option<u16>) -> Result<()> {
        if self.state.kelvin == kelvin {
            return Ok(());
        }
        self.state.kelvin = kelvin;
        let handle = self.queue.handle();
        for id in self.state.outputs.keys().copied().collect::<Vec<_>>() {
            self.state.apply(id, &handle);
        }
        self.flush()
    }

    /// Handle everything the compositor sent.
    pub fn dispatch(&mut self) -> Result<()> {
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            // A read with nothing to read may count as success.
            let descriptor = guard.connection_fd();
            let mut ready = [PollFd::new(&descriptor, PollFlags::IN)];
            if poll(&mut ready, Some(&Timespec::default()))? == 0 {
                break;
            }
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error).context("the compositor went away"),
            }
        }
        self.flush()
    }

    fn flush(&self) -> Result<()> {
        match self.connection.flush() {
            // The rest goes out with the next request or event.
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            result => result.context("the compositor went away"),
        }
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
