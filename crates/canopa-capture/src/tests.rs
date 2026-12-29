//! Both protocols against a small compositor that offers what each test asks for.
use std::{
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use wayland_protocols::{
    ext::{
        image_capture_source::v1::server::{
            ext_image_capture_source_v1::{self as source, ExtImageCaptureSourceV1},
            ext_output_image_capture_source_manager_v1::{
                self as sources, ExtOutputImageCaptureSourceManagerV1,
            },
        },
        image_copy_capture::v1::server::{
            ext_image_copy_capture_frame_v1::{
                self as ext_frame, ExtImageCopyCaptureFrameV1, FailureReason,
            },
            ext_image_copy_capture_manager_v1::{self as sessions, ExtImageCopyCaptureManagerV1},
            ext_image_copy_capture_session_v1::{self as session, ExtImageCopyCaptureSessionV1},
        },
    },
    xdg::xdg_output::zv1::server::{
        zxdg_output_manager_v1::{self, ZxdgOutputManagerV1},
        zxdg_output_v1::{self, ZxdgOutputV1},
    },
};
use wayland_protocols_wlr::screencopy::v1::server::{
    zwlr_screencopy_frame_v1::{self as wlr_frame, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
    backend::ClientData,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_output::{self, Transform, WlOutput},
        wl_shm::{self, Format, WlShm},
        wl_shm_pool::{self, WlShmPool},
    },
};

use super::*;

/// Blue channel of the pixels each protocol writes, to tell them apart.
const EXT: u8 = 0xee;
const WLR: u8 = 0x11;

#[derive(Clone)]
struct Compositor {
    ext: bool,
    /// Advertised version of `zwlr_screencopy_manager_v1`; 0 leaves it out.
    wlr: u32,
    outputs: usize,
    mode: (i32, i32),
    transform: Transform,
    /// What both protocols ask the client to allocate.
    buffer: (u32, u32),
    formats: Vec<Format>,
    /// Change the output between describing and filling the buffer.
    resize: bool,
    failure: Option<FailureReason>,
    /// Never complete a frame.
    stall: bool,
    output: Option<WlOutput>,
}

impl Default for Compositor {
    fn default() -> Self {
        Self {
            ext: true,
            wlr: 3,
            outputs: 1,
            mode: (3, 2),
            transform: Transform::Normal,
            buffer: (3, 2),
            formats: vec![Format::Rgb565, Format::Argb8888, Format::Xrgb8888],
            resize: false,
            failure: None,
            stall: false,
            output: None,
        }
    }
}

impl Compositor {
    /// This compositor with only the `ext` or only the `wlr` protocol.
    fn only(self, ext: bool) -> Self {
        let wlr = if ext { 0 } else { 3 };
        Self { ext, wlr, ..self }
    }

    fn capture(self) -> anyhow::Result<Vec<OutputFrame>> {
        self.capture_for(Duration::from_secs(5))
    }

    fn capture_for(mut self, limit: Duration) -> anyhow::Result<Vec<OutputFrame>> {
        let (client, server) = UnixStream::pair().unwrap();
        let mut display = Display::<Self>::new().unwrap();
        let mut handle = display.handle();
        for _ in 0..self.outputs {
            handle.create_global::<Self, WlOutput, _>(4, ());
        }
        handle.create_global::<Self, WlShm, _>(1, ());
        handle.create_global::<Self, ZxdgOutputManagerV1, _>(3, ());
        if self.ext {
            handle.create_global::<Self, ExtOutputImageCaptureSourceManagerV1, _>(1, ());
            handle.create_global::<Self, ExtImageCopyCaptureManagerV1, _>(1, ());
        }
        if self.wlr > 0 {
            handle.create_global::<Self, ZwlrScreencopyManagerV1, _>(self.wlr, ());
        }
        handle.insert_client(server, Arc::new(Peer)).unwrap();
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    display.dispatch_clients(&mut self).unwrap();
                    display.flush_clients().unwrap();
                    thread::sleep(Duration::from_millis(1));
                }
            });
            let result = capture_outputs(client, &AtomicBool::new(false), Instant::now() + limit);
            stop.store(true, Ordering::Relaxed);
            result
        })
    }

    fn fill(&self, buffer: &WlBuffer, blue: u8) {
        let shared = buffer.data::<Shared>().unwrap();
        let file = std::fs::File::from(shared.file.try_clone().unwrap());
        // Red numbers the pixels of the buffer, so tests see where each one went.
        for index in 0..self.buffer.0 * self.buffer.1 {
            let word = 0xff00_0000 | (index + 1) << 16 | u32::from(blue);
            file.write_all_at(&word.to_ne_bytes(), u64::from(index) * 4)
                .unwrap();
        }
    }

    fn change_output(&self) {
        let output = self.output.as_ref().unwrap();
        output.mode(wl_output::Mode::Current, 6, 4, 60_000);
        output.done();
    }
}

fn red(frame: &OutputFrame) -> Vec<u8> {
    frame.pixels.pixels().map(|pixel| pixel[0]).collect()
}

fn blue(frame: &OutputFrame) -> u8 {
    frame.pixels.get_pixel(0, 0)[2]
}

fn error(result: anyhow::Result<Vec<OutputFrame>>) -> String {
    result.err().expect("capture must fail").to_string()
}

#[test]
fn the_standard_protocol_is_preferred_and_screencopy_is_the_fallback() {
    let both = Compositor {
        outputs: 2,
        ..Default::default()
    };
    let frames = both.clone().capture().unwrap();
    assert_eq!(frames.len(), 2);
    for frame in &frames {
        assert_eq!(frame.name, "TEST-1");
        assert_eq!(
            frame.logical,
            LogicalRect {
                x: -5,
                y: 7,
                width: 3,
                height: 2
            }
        );
        assert_eq!(red(frame), [1, 2, 3, 4, 5, 6]);
        assert_eq!(blue(frame), EXT);
    }
    let frames = both.only(false).capture().unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(blue(&frames[0]), WLR);
}

#[test]
fn a_compositor_without_a_usable_protocol_is_reported_as_unsupported() {
    for wlr in [0, 2] {
        let compositor = Compositor {
            ext: false,
            wlr,
            ..Default::default()
        };
        assert!(error(compositor.capture()).starts_with("Screenshot unsupported"));
    }
}

#[test]
fn rotated_outputs_are_upright_with_either_protocol() {
    for ext in [true, false] {
        let frames = Compositor {
            transform: Transform::_90,
            ..Default::default()
        }
        .only(ext)
        .capture()
        .unwrap();
        assert_eq!(frames[0].pixels.dimensions(), (2, 3));
        assert_eq!(red(&frames[0]), [4, 1, 5, 2, 6, 3]);
    }
}

#[test]
fn limits_apply_to_both_protocols() {
    let limit = "Screenshot buffer unsupported or exceeds limits";
    for ext in [true, false] {
        let base = Compositor::default().only(ext);
        let side = Compositor {
            buffer: (MAX_SIDE + 1, 1),
            ..base.clone()
        };
        assert_eq!(error(side.capture()), limit);
        let outputs = Compositor {
            outputs: MAX_OUTPUTS + 1,
            ..base.clone()
        };
        assert!(error(outputs.capture()).contains("exceeds limits"));
        let format = Compositor {
            formats: vec![Format::Rgb565],
            ..base.clone()
        };
        assert!(format.capture().is_err());
        let stalled = Compositor {
            stall: true,
            ..base
        };
        assert_eq!(
            error(stalled.capture_for(Duration::from_millis(300))),
            "Screenshot timed out"
        );
    }
}

#[test]
fn an_output_changing_during_capture_fails_both_protocols() {
    for ext in [true, false] {
        let base = Compositor::default().only(ext);
        let resized = Compositor {
            resize: true,
            ..base.clone()
        };
        assert_eq!(error(resized.capture()), "Screenshot output changed");
        let mismatched = Compositor {
            mode: (2, 3),
            ..base
        };
        assert_eq!(error(mismatched.capture()), "Screenshot output changed");
    }
    for (reason, message) in [
        (
            FailureReason::BufferConstraints,
            "Screenshot output changed",
        ),
        (
            FailureReason::Unknown,
            "Screenshot compositor capture failed",
        ),
    ] {
        let failed = Compositor {
            failure: Some(reason),
            ..Default::default()
        };
        assert_eq!(error(failed.capture()), message);
    }
}

struct Peer;
impl ClientData for Peer {}

/// A client buffer. Every buffer here starts at the beginning of its pool.
struct Shared {
    file: OwnedFd,
}

type Init<'a> = DataInit<'a, Compositor>;

impl GlobalDispatch<WlOutput, ()> for Compositor {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        output: New<WlOutput>,
        _: &(),
        init: &mut Init<'_>,
    ) {
        let output = init.init(output, ());
        output.geometry(
            0,
            0,
            0,
            0,
            wl_output::Subpixel::Unknown,
            String::new(),
            String::new(),
            state.transform,
        );
        output.mode(wl_output::Mode::Current, state.mode.0, state.mode.1, 60_000);
        output.done();
        state.output = Some(output);
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgOutputManagerV1,
        request: zxdg_output_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let zxdg_output_manager_v1::Request::GetXdgOutput { id, .. } = request {
            let output = init.init(id, ());
            output.logical_position(-5, 7);
            output.logical_size(3, 2);
            output.name("TEST-1".into());
        }
    }
}

impl Dispatch<WlShmPool, Arc<OwnedFd>> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShmPool,
        request: wl_shm_pool::Request,
        file: &Arc<OwnedFd>,
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let wl_shm_pool::Request::CreateBuffer { id, .. } = request {
            init.init(
                id,
                Shared {
                    file: file.try_clone().unwrap(),
                },
            );
        }
    }
}

impl Dispatch<WlShm, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShm,
        request: wl_shm::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, .. } = request {
            init.init(id, Arc::new(fd));
        }
    }
}

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtOutputImageCaptureSourceManagerV1,
        request: sources::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let sources::Request::CreateSource { source, .. } = request {
            init.init(source, ());
        }
    }
}

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureManagerV1,
        request: sessions::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let sessions::Request::CreateSession {
            session, options, ..
        } = request
        {
            assert_eq!(u32::from(options), 0, "the cursor must stay hidden");
            let session = init.init(session, ());
            session.buffer_size(state.buffer.0, state.buffer.1);
            for format in &state.formats {
                session.shm_format(*format);
            }
            session.done();
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtImageCopyCaptureSessionV1,
        request: session::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let session::Request::CreateFrame { frame } = request {
            init.init(frame, Mutex::new(None));
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Mutex<Option<WlBuffer>>> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ExtImageCopyCaptureFrameV1,
        request: ext_frame::Request,
        attached: &Mutex<Option<WlBuffer>>,
        _: &DisplayHandle,
        _: &mut Init<'_>,
    ) {
        match request {
            ext_frame::Request::AttachBuffer { buffer } => *attached.lock().unwrap() = Some(buffer),
            ext_frame::Request::Capture if !state.stall => {
                if state.resize {
                    state.change_output();
                }
                if let Some(reason) = state.failure {
                    frame.failed(reason);
                    return;
                }
                state.fill(attached.lock().unwrap().as_ref().unwrap(), EXT);
                frame.transform(state.transform);
                frame.ready();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut Init<'_>,
    ) {
        if let zwlr_screencopy_manager_v1::Request::CaptureOutput {
            frame,
            overlay_cursor,
            ..
        } = request
        {
            assert_eq!(overlay_cursor, 0, "the cursor must stay hidden");
            let frame = init.init(frame, ());
            let format = *state.formats.last().unwrap();
            frame.buffer(format, state.buffer.0, state.buffer.1, state.buffer.0 * 4);
            frame.buffer_done();
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: wlr_frame::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut Init<'_>,
    ) {
        if let wlr_frame::Request::Copy { buffer } = request
            && !state.stall
        {
            if state.resize {
                state.change_output();
            }
            state.fill(&buffer, WLR);
            frame.flags(wlr_frame::Flags::empty());
            frame.ready(0, 0, 0);
        }
    }
}

/// Globals that only wait for requests, and objects whose requests are ignored.
macro_rules! passive {
    (globals: $($global:ty),*; objects: $($object:ty: $request:ty, $data:ty);*) => {
        $(impl GlobalDispatch<$global, ()> for Compositor {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                object: New<$global>,
                _: &(),
                init: &mut Init<'_>,
            ) {
                init.init(object, ());
            }
        })*
        $(impl Dispatch<$object, $data> for Compositor {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$object,
                _: $request,
                _: &$data,
                _: &DisplayHandle,
                _: &mut Init<'_>,
            ) {
            }
        })*
    };
}
passive!(
    globals: WlShm, ZxdgOutputManagerV1, ExtOutputImageCaptureSourceManagerV1,
        ExtImageCopyCaptureManagerV1, ZwlrScreencopyManagerV1;
    objects: WlOutput: wl_output::Request, ();
        ZxdgOutputV1: zxdg_output_v1::Request, ();
        WlBuffer: wl_buffer::Request, Shared;
        ExtImageCaptureSourceV1: source::Request, ()
);
