//! The capture client: outputs, then one frame of each through either protocol.
use std::{
    collections::BTreeMap,
    fs::File,
    io,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::atomic::AtomicBool,
    time::Instant,
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop,
    protocol::{wl_buffer, wl_callback, wl_output, wl_registry, wl_shm, wl_shm_pool},
};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::client::{
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_frame_v1 as ext_frame,
            ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
            ext_image_copy_capture_session_v1 as ext_session,
        },
    },
    xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1},
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1 as wlr_frame, zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

use super::{
    LogicalRect, MAX_BYTES, MAX_OUTPUTS, MAX_PIXELS, MAX_SIDE, OutputFrame,
    pixels::{Layout, check, upright},
};

/// Formats taken from an ext session, best first: screen contents are opaque.
const FORMATS: [wl_shm::Format; 4] = [
    wl_shm::Format::Xrgb8888,
    wl_shm::Format::Xbgr8888,
    wl_shm::Format::Argb8888,
    wl_shm::Format::Abgr8888,
];

struct Output {
    object: wl_output::WlOutput,
    name: String,
    position: Option<(i32, i32)>,
    logical_size: Option<(i32, i32)>,
    mode: Option<(i32, i32)>,
    transform: Option<wl_output::Transform>,
}

#[derive(Default)]
struct State {
    outputs: BTreeMap<u32, Output>,
    shm: Option<wl_shm::WlShm>,
    xdg: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1>,
    sources: Option<ExtOutputImageCaptureSourceManagerV1>,
    sessions: Option<ExtImageCopyCaptureManagerV1>,
    screencopy: Option<ZwlrScreencopyManagerV1>,
    synced: bool,
    capturing: bool,
    error: Option<&'static str>,
    frame: Pending,
    globals: usize,
    used_bytes: usize,
    used_pixels: usize,
}

/// The frame being captured, filled by the events of either protocol.
#[derive(Default)]
struct Pending {
    /// The ext session's offer, complete at its `done` event.
    size: Option<(u32, u32)>,
    /// Index into [`FORMATS`].
    format: Option<usize>,
    layout: Option<Layout>,
    /// The compositor finished describing `layout`; a buffer can be attached.
    described: bool,
    inverted: bool,
    /// How the buffer is transformed, when it differs from the output.
    transform: Option<wl_output::Transform>,
    ready: bool,
}

enum Backend {
    Ext(
        ExtOutputImageCaptureSourceManagerV1,
        ExtImageCopyCaptureManagerV1,
    ),
    Wlr(ZwlrScreencopyManagerV1),
}

impl State {
    fn backend(&self) -> anyhow::Result<Backend> {
        if let (Some(sources), Some(sessions)) = (&self.sources, &self.sessions) {
            return Ok(Backend::Ext(sources.clone(), sessions.clone()));
        }
        self.screencopy.clone().map(Backend::Wlr).ok_or_else(|| {
            anyhow::anyhow!(
                "Screenshot unsupported: the compositor offers neither \
                 ext-image-copy-capture-v1 nor wlr-screencopy v3"
            )
        })
    }

    /// Accept a buffer description if it fits what is left of the capture's budget.
    fn describe(&mut self, format: WEnum<wl_shm::Format>, width: u32, height: u32, stride: u32) {
        match Layout::checked(format, width, height, stride) {
            Ok(layout)
                if layout.bytes() <= MAX_BYTES - self.used_bytes
                    && width as usize * height as usize <= MAX_PIXELS - self.used_pixels =>
            {
                self.used_bytes += layout.bytes();
                self.used_pixels += width as usize * height as usize;
                self.frame.layout = Some(layout);
            }
            _ => self.error = Some("Screenshot buffer unsupported or exceeds limits"),
        }
    }
}

/// Dispatch events until `done`, the first error, cancellation or the deadline.
fn wait(
    queue: &mut EventQueue<State>,
    state: &mut State,
    stop: &AtomicBool,
    end: Instant,
    done: impl Fn(&State) -> bool,
) -> anyhow::Result<()> {
    loop {
        check(stop, end)?;
        queue.dispatch_pending(state)?;
        if let Some(error) = state.error {
            anyhow::bail!(error);
        }
        if done(state) {
            return Ok(());
        }
        read(queue, end)?;
    }
}

/// Read events, for at most 50 ms so that cancellation is noticed.
fn read(queue: &mut EventQueue<State>, end: Instant) -> anyhow::Result<()> {
    let Some(guard) = queue.prepare_read() else {
        return Ok(());
    };
    let mut flags = PollFlags::IN;
    if let Err(error) = queue.flush() {
        match error {
            wayland_client::backend::WaylandError::Io(error)
                if error.kind() == io::ErrorKind::WouldBlock =>
            {
                flags |= PollFlags::OUT
            }
            error => return Err(error.into()),
        }
    }
    let descriptor = guard.connection_fd();
    let mut descriptors = [PollFd::new(&descriptor, flags)];
    let remaining = end
        .saturating_duration_since(Instant::now())
        .min(std::time::Duration::from_millis(50));
    let timeout = Timespec {
        tv_sec: remaining.as_secs() as _,
        tv_nsec: remaining.subsec_nanos() as _,
    };
    match poll(&mut descriptors, Some(&timeout)) {
        Ok(_)
            if descriptors[0]
                .revents()
                .intersects(PollFlags::IN | PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) =>
        {
            if let Err(error) = guard.read() {
                match error {
                    wayland_client::backend::WaylandError::Io(error)
                        if error.kind() == io::ErrorKind::WouldBlock => {}
                    error => return Err(error.into()),
                }
            }
        }
        Ok(_) => {}
        Err(rustix::io::Errno::INTR) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn sync(
    connection: &Connection,
    queue: &mut EventQueue<State>,
    state: &mut State,
    stop: &AtomicBool,
    end: Instant,
) -> anyhow::Result<()> {
    state.synced = false;
    connection.display().sync(&queue.handle(), ());
    wait(queue, state, stop, end, |state| state.synced)
}

pub(super) fn capture(
    stream: UnixStream,
    stop: &AtomicBool,
    end: Instant,
) -> anyhow::Result<Vec<OutputFrame>> {
    let connection = Connection::from_socket(stream)?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    let mut state = State::default();
    connection.display().get_registry(&qh, ());
    sync(&connection, &mut queue, &mut state, stop, end)?;
    let backend = state.backend()?;
    let (Some(shm), Some(xdg)) = (state.shm.clone(), state.xdg.clone()) else {
        anyhow::bail!("Screenshot unsupported: the compositor lacks wl_shm or xdg-output v2");
    };
    anyhow::ensure!(!state.outputs.is_empty(), "Screenshot has no output");
    for (&id, output) in &state.outputs {
        xdg.get_xdg_output(&output.object, &qh, id);
    }
    sync(&connection, &mut queue, &mut state, stop, end)?;
    state.capturing = true;
    let mut frames = Vec::new();
    let ids: Vec<_> = state.outputs.keys().copied().collect();
    for id in ids {
        let output = &state.outputs[&id];
        let object = output.object.clone();
        let name = output.name.clone();
        let (x, y) = output
            .position
            .ok_or_else(|| anyhow::anyhow!("Screenshot output geometry unavailable"))?;
        let (w, h) = output
            .logical_size
            .ok_or_else(|| anyhow::anyhow!("Screenshot output geometry unavailable"))?;
        anyhow::ensure!(
            x.unsigned_abs() <= 131_072
                && y.unsigned_abs() <= 131_072
                && w > 0
                && h > 0
                && w <= MAX_SIDE as i32
                && h <= MAX_SIDE as i32,
            "Screenshot output geometry exceeds limits"
        );
        let mode = output
            .mode
            .ok_or_else(|| anyhow::anyhow!("Screenshot output mode unavailable"))?;
        let transform = output
            .transform
            .ok_or_else(|| anyhow::anyhow!("Screenshot output transform unavailable"))?;

        state.frame = Pending::default();
        let (layout, file) = match &backend {
            Backend::Ext(sources, sessions) => {
                let source = sources.create_source(&object, &qh, ());
                let session = sessions.create_session(&source, Options::empty(), &qh, ());
                wait(&mut queue, &mut state, stop, end, |state| {
                    state.frame.described
                })?;
                let (layout, file, buffer) = allocate(&state, &shm, &qh)?;
                let frame = session.create_frame(&qh, ());
                frame.attach_buffer(&buffer);
                frame.damage_buffer(0, 0, layout.width as i32, layout.height as i32);
                frame.capture();
                wait(&mut queue, &mut state, stop, end, |state| state.frame.ready)?;
                frame.destroy();
                session.destroy();
                source.destroy();
                buffer.destroy();
                (layout, file)
            }
            Backend::Wlr(manager) => {
                let frame = manager.capture_output(0, &object, &qh, ());
                wait(&mut queue, &mut state, stop, end, |state| {
                    state.frame.described
                })?;
                let (layout, file, buffer) = allocate(&state, &shm, &qh)?;
                frame.copy(&buffer);
                wait(&mut queue, &mut state, stop, end, |state| state.frame.ready)?;
                frame.destroy();
                buffer.destroy();
                (layout, file)
            }
        };
        let buffer_transform = state.frame.transform.unwrap_or(transform);
        anyhow::ensure!(
            upright(
                (layout.width as i32, layout.height as i32),
                buffer_transform
            ) == upright(mode, transform),
            "Screenshot output changed"
        );
        frames.push(OutputFrame {
            name,
            logical: LogicalRect {
                x,
                y,
                width: w as u32,
                height: h as u32,
            },
            pixels: layout.pixels(&file, state.frame.inverted, buffer_transform, stop, end)?,
        });
    }
    Ok(frames)
}

/// Create the shared-memory buffer the pending frame asked for.
fn allocate(
    state: &State,
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
) -> anyhow::Result<(Layout, File, wl_buffer::WlBuffer)> {
    let layout = state
        .frame
        .layout
        .ok_or_else(|| anyhow::anyhow!("Screenshot shared memory unavailable"))?;
    let file = File::from(rustix::fs::memfd_create(
        c"canopa-capture",
        rustix::fs::MemfdFlags::CLOEXEC | rustix::fs::MemfdFlags::ALLOW_SEALING,
    )?);
    file.set_len(layout.bytes() as u64)?;
    rustix::fs::fcntl_add_seals(
        &file,
        rustix::fs::SealFlags::GROW | rustix::fs::SealFlags::SHRINK | rustix::fs::SealFlags::SEAL,
    )?;
    let pool = shm.create_pool(file.as_fd(), layout.bytes() as i32, qh, ());
    let buffer = pool.create_buffer(
        0,
        layout.width as i32,
        layout.height as i32,
        layout.stride as i32,
        layout.format,
        qh,
        (),
    );
    pool.destroy();
    Ok((layout, file, buffer))
}

fn known_transform(transform: WEnum<wl_output::Transform>) -> Option<wl_output::Transform> {
    match transform {
        WEnum::Value(value) if u32::from(value) <= 7 => Some(value),
        _ => None,
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if state.error.is_some() {
            return;
        }
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                state.globals += 1;
                if state.globals > 512 {
                    state.error = Some("Screenshot registry exceeds limits");
                    return;
                }
                match interface.as_str() {
                    "wl_output" if version >= 2 => {
                        if state.capturing || state.outputs.len() >= MAX_OUTPUTS {
                            state.error =
                                Some("Screenshot output layout changed or exceeds limits");
                            return;
                        }
                        let object = registry.bind(name, version.min(4), qh, name);
                        state.outputs.insert(
                            name,
                            Output {
                                object,
                                name: String::new(),
                                position: None,
                                logical_size: None,
                                mode: None,
                                transform: None,
                            },
                        );
                    }
                    "wl_shm" if state.shm.is_none() => {
                        state.shm = Some(registry.bind(name, 1, qh, ()))
                    }
                    "zxdg_output_manager_v1" if version >= 2 && state.xdg.is_none() => {
                        state.xdg = Some(registry.bind(name, version.min(3), qh, ()))
                    }
                    "ext_output_image_capture_source_manager_v1" if state.sources.is_none() => {
                        state.sources = Some(registry.bind(name, 1, qh, ()))
                    }
                    "ext_image_copy_capture_manager_v1" if state.sessions.is_none() => {
                        state.sessions = Some(registry.bind(name, 1, qh, ()))
                    }
                    "zwlr_screencopy_manager_v1" if version >= 3 && state.screencopy.is_none() => {
                        state.screencopy = Some(registry.bind(name, 3, qh, ()))
                    }
                    _ => {}
                }
            }
            wl_registry::Event::GlobalRemove { name } if state.outputs.contains_key(&name) => {
                state.error = Some("Screenshot output removed")
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.synced = true;
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(id) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { transform, .. } => {
                if state.capturing {
                    state.error = Some("Screenshot output changed");
                }
                output.transform = known_transform(transform);
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => {
                if state.capturing {
                    state.error = Some("Screenshot output changed");
                }
                output.mode = Some((width, height));
            }
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(id) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                if state.capturing {
                    state.error = Some("Screenshot output changed");
                }
                output.position = Some((x, y));
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                if state.capturing {
                    state.error = Some("Screenshot output changed");
                }
                output.logical_size = Some((width, height));
            }
            zxdg_output_v1::Event::Name { name }
                if name.len() <= 256 && !name.chars().any(char::is_control) =>
            {
                output.name = name
            }
            zxdg_output_v1::Event::Name { .. } => {
                state.error = Some("Screenshot output name exceeds limits")
            }
            _ => {}
        }
    }
}

impl Dispatch<ext_session::ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ext_session::ExtImageCopyCaptureSessionV1,
        event: ext_session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.error.is_some() {
            return;
        }
        match event {
            ext_session::Event::BufferSize { width, height } => {
                state.frame.size = Some((width, height))
            }
            ext_session::Event::ShmFormat {
                format: WEnum::Value(format),
            } => {
                let offered = FORMATS.iter().position(|known| *known == format);
                state.frame.format = state.frame.format.into_iter().chain(offered).min();
            }
            ext_session::Event::Done => {
                let (Some((width, height)), Some(format)) =
                    (state.frame.size.take(), state.frame.format.take())
                else {
                    state.error = Some("Screenshot shared memory unavailable");
                    return;
                };
                if let Some(layout) = state.frame.layout {
                    // The buffer already follows the first description.
                    if (layout.width, layout.height, layout.format)
                        != (width, height, FORMATS[format])
                    {
                        state.error = Some("Screenshot output changed");
                    }
                    return;
                }
                state.describe(
                    WEnum::Value(FORMATS[format]),
                    width,
                    height,
                    width.saturating_mul(4),
                );
                state.frame.described = true;
            }
            ext_session::Event::Stopped => state.error = Some("Screenshot output changed"),
            _ => {}
        }
    }
}

impl Dispatch<ext_frame::ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ext_frame::ExtImageCopyCaptureFrameV1,
        event: ext_frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.error.is_some() {
            return;
        }
        match event {
            ext_frame::Event::Transform { transform } => match known_transform(transform) {
                Some(transform) => state.frame.transform = Some(transform),
                None => state.error = Some("Screenshot output transform unavailable"),
            },
            ext_frame::Event::Ready => state.frame.ready = true,
            ext_frame::Event::Failed {
                reason:
                    WEnum::Value(
                        ext_frame::FailureReason::BufferConstraints
                        | ext_frame::FailureReason::Stopped,
                    ),
            } => state.error = Some("Screenshot output changed"),
            ext_frame::Event::Failed { .. } => {
                state.error = Some("Screenshot compositor capture failed")
            }
            _ => {}
        }
    }
}

impl Dispatch<wlr_frame::ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &wlr_frame::ZwlrScreencopyFrameV1,
        event: wlr_frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.error.is_some() {
            return;
        }
        match event {
            wlr_frame::Event::Buffer { .. } if state.frame.layout.is_some() => {
                state.error = Some("Screenshot repeated buffer")
            }
            wlr_frame::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => state.describe(format, width, height, stride),
            wlr_frame::Event::BufferDone if state.frame.described => {
                state.error = Some("Screenshot repeated buffer")
            }
            wlr_frame::Event::BufferDone => state.frame.described = true,
            wlr_frame::Event::Flags {
                flags: WEnum::Value(flags),
            } if flags.bits() & !wlr_frame::Flags::YInvert.bits() == 0 => {
                state.frame.inverted = flags.contains(wlr_frame::Flags::YInvert)
            }
            wlr_frame::Event::Flags { .. } => {
                state.error = Some("Screenshot buffer flags unsupported")
            }
            wlr_frame::Event::Ready { .. } if state.frame.described => state.frame.ready = true,
            wlr_frame::Event::Ready { .. } | wlr_frame::Event::Failed => {
                state.error = Some("Screenshot compositor capture failed")
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore ZwlrScreencopyManagerV1);
delegate_noop!(State: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore ExtImageCopyCaptureManagerV1);
delegate_noop!(State: ignore zxdg_output_manager_v1::ZxdgOutputManagerV1);

#[cfg(test)]
#[test]
fn outputs_share_one_pixel_budget() {
    let mut state = State::default();
    let format = WEnum::Value(wl_shm::Format::Xrgb8888);
    // Either output fits alone; together they are over the limit.
    state.describe(format, 8192, 4097, 8192 * 4);
    assert_eq!(state.error, None);
    state.describe(format, 8192, 4097, 8192 * 4);
    assert!(state.error.is_some());
}
