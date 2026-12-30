//! Ordinary xdg-shell dialogs. The compositor retains focus and session-lock policy.
use crate::{
    controller::{CANCEL, Controller, DETAILS},
    protocol::{Request, Response},
};
use anyhow::Result;
use calloop::{
    EventLoop, Interest, LoopHandle, Mode, PostAction,
    channel::{self, Event},
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use canopa_session_ui::{
    presentation::{Cursor, Pointer},
    repeat::Repeat,
    settings::Settings,
    touch::Touch,
    view::FocusKey,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers, RepeatInfo},
        pointer::{PointerEvent, PointerHandler, ThemeSpec, ThemedPointer},
    },
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler},
};
use std::{
    os::fd::AsFd,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
};

struct App {
    /// The dialog's own name, for screen readers.
    name: String,
    accessibility: Option<canopa_session_ui::accessibility::Accessibility>,
    input: canopa_session_ui::input::Keyboard,
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shm: Shm,
    graphics: canopa_session_ui::presentation::Graphics,
    window: Option<Window>,
    configured: bool,
    focused: bool,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    pointers: Vec<(wl_seat::WlSeat, ThemedPointer)>,
    touch: Touch,
    repeat: Repeat,
    handle: LoopHandle<'static, Self>,
    cursor_cache: canopa_session_ui::presentation::CursorCache,
    controller: Option<Controller>,
    settings: Settings,
    width: u32,
    height: u32,
    /// The logical height last asked of the compositor; it only grows.
    requested: u32,
    /// The height the compositor says a window may have.
    room: Option<u32>,
    scale: i32,
    dirty: bool,
    exit: bool,
    /// When the person last typed or chose something: the time limit counts
    /// from there.
    attended: Instant,
}
pub fn run_agent(
    settings: &Settings,
    request: &Request,
    agent: &mut dyn crate::agent::Agent,
) -> Result<Response> {
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let (answers, results) = channel::channel();
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stopped.clone();
        scope.spawn(move || {
            while let Ok(query) = receive.recv() {
                if flag.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                if answers.send(agent.inquire(query)).is_err() {
                    break;
                }
            }
        });
        let result = run_inner(settings, request, send, results, false);
        stopped.store(true, std::sync::atomic::Ordering::Release);
        result
    })
}
pub fn run_keyring(settings: &Settings, request: &Request) -> Result<Response> {
    // A keyring dialog has no GnuPG agent inquiries.
    let (inquiries, _requests) = std::sync::mpsc::sync_channel(1);
    let (_answers, results) = channel::channel();
    run_inner(settings, request, inquiries, results, true)
}

fn run_inner(
    settings: &Settings,
    request: &Request,
    inquiries: std::sync::mpsc::SyncSender<crate::agent::Query>,
    answers: channel::Channel<(u64, crate::agent::Answer)>,
    keyring: bool,
) -> Result<Response> {
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<App>(&connection)?;
    let qh = queue.handle();
    let mut loop_ = EventLoop::<App>::try_new()?;
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = XdgShell::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let graphics = canopa_session_ui::presentation::Graphics::new(
        &connection,
        &qh,
        &loop_.handle(),
        |app: &mut App| app.repaint(),
    )?;
    let (app_id, name) = if keyring {
        ("org.canopa.Keyring", fl!("pinentry-keyring-title"))
    } else {
        ("org.canopa.Pinentry", fl!("pinentry-title"))
    };
    // The keyring names itself under the heading; GnuPG's prompts name their requester.
    let heading = if keyring { name.clone() } else { String::new() };
    let mut request = request.clone();
    request.requester = request.owner.and_then(requester);
    let controller = Controller::new_named(settings, request.clone(), heading)?;
    controller.ui.motion().enable();
    let window = shell.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_app_id(app_id);
    let title: String = request
        .title
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    window.set_title(if title.is_empty() {
        name.clone()
    } else {
        fl!(
            "pinentry-window-title",
            name = name.as_str(),
            title = title.as_str()
        )
    });
    // The window fits the request; it grows if a later step needs more room.
    let (width, height) = controller.ui.dialog_size(settings, None);
    window.set_min_size(Some((width, height)));
    window.set_max_size(Some((width, height)));
    window.commit();
    let mut app = App {
        name: name.clone(),
        accessibility: None,
        input: Default::default(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor,
        shm,
        graphics,
        window: Some(window),
        configured: false,
        focused: false,
        keyboards: Vec::new(),
        pointers: Vec::new(),

        touch: Touch::default(),
        repeat: Repeat::default(),
        handle: loop_.handle(),
        cursor_cache: Default::default(),
        controller: Some(controller),
        settings: settings.clone(),
        width,
        height,
        requested: height,
        room: None,
        scale: 1,
        dirty: true,
        exit: false,
        attended: Instant::now(),
    };
    let (a11y_sender, a11y_receiver) = channel::channel();
    app.accessibility = Some(canopa_session_ui::accessibility::Accessibility::new(
        &name,
        move |request| {
            let _ = a11y_sender.send(request);
        },
    ));
    loop_
        .handle()
        .insert_source(a11y_receiver, |event, _, app| {
            if let Event::Msg(request) = event {
                app.accessible(request);
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

    loop_
        .handle()
        .insert_source(answers, |event, _, app: &mut App| {
            if let Event::Msg((revision, answer)) = event
                && let Some(c) = &mut app.controller
            {
                c.inquiry_result(revision, answer);
                app.exit = c.response.is_some();
                app.redraw();
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    if request.timeout > 0 {
        let limit = Duration::from_secs(request.timeout);
        loop_
            .handle()
            .insert_source(Timer::from_duration(limit), move |_, _, app| {
                let left = limit.saturating_sub(app.attended.elapsed());
                if !left.is_zero() {
                    return TimeoutAction::ToDuration(left);
                }
                app.controller.as_mut().unwrap().finish(Response::Timeout);
                app.exit = true;
                TimeoutAction::Drop
            })
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    }
    loop_
        .handle()
        .insert_source(
            Timer::from_duration(Duration::from_secs(10)),
            |_, _, app| {
                if !app.configured {
                    app.controller
                        .as_mut()
                        .unwrap()
                        .finish(Response::Unavailable);
                    app.exit = true;
                }
                TimeoutAction::Drop
            },
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    // Hangup/error notifications are delivered independently of read interest.
    // Leave queued protocol commands untouched, and never spin on their bytes.
    let input = std::io::stdin().as_fd().try_clone_to_owned()?;
    loop_
        .handle()
        .insert_source(
            Generic::new(input, Interest::EMPTY, Mode::Level),
            |_, _, app| {
                app.controller.as_mut().unwrap().finish(Response::Canceled);
                app.exit = true;
                Ok(PostAction::Remove)
            },
        )
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let wayland_source = WaylandSource::new(connection.clone(), queue)
        .insert(loop_.handle())
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let result = (|| -> Result<Response> {
        let mut revision = 0;
        let mut quality_at: Option<std::time::Instant> = None;
        while !app.exit {
            let wait = quality_at.map(|at| at.saturating_duration_since(std::time::Instant::now()));
            loop_.dispatch(wait, &mut app)?;
            let c = app.controller.as_mut().unwrap();
            if revision != c.revision {
                revision = c.revision;
                quality_at = c
                    .request
                    .quality
                    .as_ref()
                    .map(|_| std::time::Instant::now() + Duration::from_millis(150));
            }
            if quality_at.is_some_and(|at| at <= std::time::Instant::now()) {
                quality_at = None;
                c.quality_query();
            }
            if let Some(query) = c.pending.take() {
                match inquiries.try_send(query) {
                    Ok(()) => {}
                    Err(std::sync::mpsc::TrySendError::Full(query)) => c.pending = Some(query),
                    Err(_) => {
                        c.finish(Response::Unavailable);
                        app.exit = true;
                    }
                }
            }
            if !app.exit {
                app.paint()?;
            }
            connection.flush()?;
        }
        Ok(app
            .controller
            .as_mut()
            .unwrap()
            .response
            .take()
            .unwrap_or(Response::Canceled))
    })();
    // Retire the queue and window before acknowledging completion to the peer.
    // Flush destruction while a connection handle still exists.
    loop_.handle().remove(wayland_source);
    drop(app);
    let flushed = connection.flush();
    drop(inquiries);
    let response = result?;
    flushed?;
    Ok(response)
}
impl App {
    /// Renderer wakeups (animations, timed redraws, retries) repaint the
    /// retained widgets without invalidating the presentation model.
    fn repaint(&mut self) {
        self.dirty = true;
    }
    fn redraw(&mut self) {
        if let Some(c) = &self.controller {
            c.ui.changed();
        }
        self.dirty = true;
    }

    fn accessible(&mut self, request: canopa_session_ui::accessibility::Request) {
        if let (Some(a), Some(c)) = (&mut self.accessibility, &self.controller) {
            a.update(&self.name, &c.ui, &self.settings, self.focused);
        }
        use canopa_session_ui::accessibility::{Operation, select};
        if !self.focused
            || !self
                .accessibility
                .as_ref()
                .is_some_and(|a| a.accepts(&request))
        {
            return;
        }
        self.attended = Instant::now();
        match request.operation {
            Operation::Control(id) => self.action(id),
            Operation::Submit => self.activate(),
            Operation::Cancel => self.action(CANCEL),
            Operation::Replace(secret) => {
                if let Some(c) = &mut self.controller
                    && c.ui.prompt.is_some()
                    && !c.ui.hide_input
                {
                    c.clear_input();
                    c.input(secret.text());
                }
            }
            Operation::Select {
                anchor,
                focus,
                echo,
            } => {
                if let Some(c) = &mut self.controller
                    && c.ui.prompt.is_some()
                    && !c.ui.hide_input
                {
                    select(&mut c.ui.secret, anchor, focus, echo);
                }
            }
        }
        self.redraw();
    }

    fn action(&mut self, id: usize) {
        self.attended = Instant::now();
        if id == canopa_session_ui::input::LAYOUT_CONTROL {
            self.input.cycle();
            self.redraw();
            return;
        }
        if id == canopa_session_ui::input::REVEAL_CONTROL {
            if let Some(c) = &mut self.controller {
                c.reveal();
            }
            self.redraw();
            return;
        }
        let c = self.controller.as_mut().unwrap();
        c.action(id);
        self.exit = c.response.is_some();
        self.redraw();
    }
    fn activate(&mut self) {
        let c = self.controller.as_mut().unwrap();
        c.activate();
        self.exit = c.response.is_some();
        self.redraw();
    }
    fn key(&mut self, mut event: KeyEvent) {
        let (symbol, text) = self
            .input
            .translate(event.raw_code, event.keysym, event.utf8.take());
        event.keysym = symbol;
        if !self.focused {
            return;
        }
        self.attended = Instant::now();
        if text.as_str() == "\u{15}" {
            if let Some(c) = &mut self.controller {
                c.edit(canopa_session_ui::secret::Edit::Clear);
            }
            self.redraw();
            return;
        }
        if event.keysym == Keysym::F6 {
            // The layout is shown beside the field: without one, a change
            // would go unseen.
            if self.controller.as_ref().is_some_and(|c| c.ui.has_field()) {
                self.action(canopa_session_ui::input::LAYOUT_CONTROL);
            }
            return;
        }
        let Some(c) = &mut self.controller else {
            return;
        };
        if c.ui.scroll_key(&self.settings, event.keysym) {
            self.repaint();
            return;
        }
        match c.ui.focus_key(event.keysym) {
            FocusKey::Moved => {
                self.redraw();
                return;
            }
            FocusKey::Press(id) => {
                self.action(id);
                return;
            }
            FocusKey::Other => {}
        }
        if let Some(edit) = self.input.edit(event.keysym, c.ui.mirrored())
            && !c.ui.hide_input
            && c.ui.prompt.is_some()
        {
            c.edit(edit);
            self.redraw();
            return;
        }
        match event.keysym {
            Keysym::Return | Keysym::KP_Enter => self.activate(),
            Keysym::Escape => {
                c.escape();
                self.exit = c.response.is_some();
            }
            Keysym::Page_Down => self.action(DETAILS),
            Keysym::BackSpace => {
                if let Some(c) = &mut self.controller {
                    c.backspace();
                }
            }
            _ => {
                if let Some(c) = &mut self.controller {
                    c.input(&text);
                }
            }
        }
        self.redraw();
    }
    fn paint(&mut self) -> Result<()> {
        if !self.dirty || !self.configured || self.window.is_none() {
            return Ok(());
        }
        self.dirty = false;

        if let Some(c) = &mut self.controller {
            c.ui.layout = self.input.label();
            c.ui.can_select_layout = self.input.can_select();
        }

        let Some(c) = &mut self.controller else {
            return Ok(());
        };
        c.refresh();
        if let Some(a) = &mut self.accessibility {
            a.update(&self.name, &c.ui, &self.settings, self.focused);
        }
        let (wide, desired) = c.ui.dialog_size(&self.settings, self.room);
        // The first size is asked for before the compositor says what fits.
        let too_tall = self.room.is_some_and(|room| {
            self.requested > canopa_session_ui::view::dialog_limit(room) && desired < self.requested
        });
        if (desired > self.requested || too_tall)
            && let Some(window) = &self.window
        {
            // Resize with this frame: compositors need not configure a mapped
            // floating window again after its size limits change.
            self.height = if too_tall {
                desired
            } else {
                self.height.max(desired)
            };
            self.requested = desired;
            window.set_min_size(Some((wide, desired)));
            window.set_max_size(Some((wide, desired)));
        }
        let width = self.width.saturating_mul(self.scale as u32);
        let height = self.height.saturating_mul(self.scale as u32);
        let window = self.window.as_ref().unwrap();
        window.wl_surface().set_buffer_scale(self.scale);
        if let Err(error) = c.ui.present(
            &self.settings,
            &self.graphics,
            self.graphics.window(window),
            canopa_session_ui::presentation::Frame {
                key: "",
                output: "",
                width,
                height,
                scale: self.scale as f32,
                background: None,
            },
        ) {
            eprintln!("session presentation deferred: {error}");
            self.graphics.retry();
            self.dirty = true;
        }
        Ok(())
    }
}
impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window) {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.wl_surface() == window.wl_surface())
        {
            if let Some(c) = &mut self.controller {
                c.dismiss();
                self.exit = c.response.is_some();
            }
            self.redraw();
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        c: WindowConfigure,
        _: u32,
    ) {
        if self
            .window
            .as_ref()
            .is_none_or(|w| w.wl_surface() != window.wl_surface())
        {
            return;
        }
        if let Some(width) = c.new_size.0 {
            self.width = width.get();
        }
        // Never below the content height asked for: that would clip the footer.
        self.height = c
            .new_size
            .1
            .map_or(self.requested, |v| v.get())
            .max(self.requested);
        // Larger text may use the room the display has.
        self.room = c.suggested_bounds.map(|(_, height)| height).or(self.room);
        self.configured = true;
        self.redraw();
    }
}
impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.wl_surface() == surface)
        {
            self.scale = factor.clamp(1, 4);
            self.redraw();
        }
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        if let Some(c) = &self.controller {
            self.dirty |= c.ui.frame_ready("");
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}
impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}
impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        c: Capability,
    ) {
        if c == Capability::Keyboard
            && !self.keyboards.iter().any(|(s, _)| s == &seat)
            // Do not let the toolkit retain cloned cleartext key events for repeat.
            && let Ok(k) = self.seats.get_keyboard(qh, &seat, None)
        {
            self.keyboards.push((seat.clone(), k));
        }
        if c == Capability::Pointer
            && !self.pointers.iter().any(|(s, _)| s == &seat)
            && let Ok(p) = self.seats.get_pointer_with_theme(
                qh,
                &seat,
                self.shm.wl_shm(),
                self.compositor.create_surface(qh),
                ThemeSpec::default(),
            )
        {
            self.pointers.push((seat.clone(), p));
        }
        if c == Capability::Touch
            && !self.touch.has(&seat)
            && let Ok(touch) = self.seats.get_touch(qh, &seat)
        {
            self.touch.add(seat, touch);
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            self.keyboards.retain(|(s, k)| {
                if s == &seat {
                    k.release();
                    false
                } else {
                    true
                }
            });
        }
        if capability == Capability::Touch {
            self.touch.remove(&seat);
        }
        if capability == Capability::Pointer {
            self.redraw();
            if let Some(c) = &self.controller {
                c.ui.cancel_interactions();
            }
            self.pointers.retain(|(s, p)| {
                if s == &seat {
                    p.pointer().release();
                    false
                } else {
                    true
                }
            });
        }
    }
    fn remove_seat(&mut self, conn: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.remove_capability(conn, qh, seat.clone(), Capability::Keyboard);
        self.remove_capability(conn, qh, seat.clone(), Capability::Pointer);
        self.remove_capability(conn, qh, seat, Capability::Touch);
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.focused = self
            .window
            .as_ref()
            .is_some_and(|w| w.wl_surface() == surface);
        // Assistive technology hears that the dialog has the keyboard.
        self.redraw();
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.repeat.stop(&self.handle);
        // Whatever the person turned to, the response does not stay readable.
        // One being checked can come back, so it is masked too.
        if let Some(c) = &mut self.controller {
            c.ui.mask_response();
        }
        self.focused = false;
        self.redraw();
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.repeat.press(&self.handle, &event, Self::key);
        self.key(event);
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        // From a compositor that repeats keys itself.
        if canopa_session_ui::repeat::repeats(event.keysym) {
            self.key(event);
        } else {
            drop(event.utf8.map(zeroize::Zeroizing::new));
        }
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.repeat.release(&self.handle, &event);
    }
    fn update_repeat_info(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        info: RepeatInfo,
    ) {
        self.repeat.pace(info);
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        raw: RawModifiers,
        layout: u32,
    ) {
        self.input.modifiers(
            [raw.depressed, raw.latched, raw.locked],
            layout,
            modifiers.shift,
            modifiers.ctrl,
        );
        if let Some(c) = &mut self.controller {
            c.ui.caps = modifiers.caps_lock;
        }
        self.redraw();
    }
    fn update_keymap(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        keymap: smithay_client_toolkit::seat::keyboard::Keymap<'_>,
    ) {
        self.input.keymap(keymap.as_string());
        self.redraw();
    }
}
impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        use canopa_session_ui::presentation::native_pointer;
        for event in events {
            let cursor = self.pointed(&event.surface, |scale| native_pointer(event, scale));
            if let Some(cursor) = cursor
                && let Some((_, p)) = self.pointers.iter().find(|(_, p)| p.pointer() == pointer)
            {
                self.cursor_cache.set(conn, p, event, cursor);
            }
        }
    }
}
impl App {
    /// The pointer or a finger did something. Returns the cursor to show.
    fn pointed(
        &mut self,
        surface: &wl_surface::WlSurface,
        inputs: impl Fn(f32) -> Vec<Pointer>,
    ) -> Option<Cursor> {
        if self.window.as_ref()?.wl_surface() != surface {
            return None;
        }
        let mut shown = None;
        let inputs = inputs(self.scale as f32);
        if inputs.iter().any(Pointer::deliberate) {
            self.attended = Instant::now();
        }
        for input in inputs {
            let c = self.controller.as_mut()?;
            let interaction = c.ui.pointer(&self.settings, "", input);
            shown = Some(interaction.cursor);
            if let Some((anchor, cursor)) = interaction.selection {
                c.select_input(anchor, cursor);
                c.ui.set_focus(None);
            }
            for id in interaction.controls {
                self.action(id);
            }
            self.dirty |= interaction.redraw || interaction.selection.is_some();
        }
        shown
    }
}
canopa_session_ui::touch_as_pointer!(App);
impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState,];
}
impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
smithay_client_toolkit::delegate_compositor!(App);
smithay_client_toolkit::delegate_output!(App);
smithay_client_toolkit::delegate_seat!(App);
smithay_client_toolkit::delegate_keyboard!(App);
smithay_client_toolkit::delegate_pointer!(App);
smithay_client_toolkit::delegate_xdg_shell!(App);
smithay_client_toolkit::delegate_xdg_window!(App);
smithay_client_toolkit::delegate_shm!(App);
smithay_client_toolkit::delegate_registry!(App);
wayland_client::delegate_noop!(App:ignore wayland_client::protocol::wl_buffer::WlBuffer);

/// The program that asked gpg-agent: the client's name, or for GnuPG's own
/// tools the program that ran them (`git` rather than `gpg`).
fn requester(pid: u32) -> Option<String> {
    use canopa_session_ui::process::{parent, program_name};
    let name = program_name(pid)?;
    if matches!(
        name.as_str(),
        "gpg" | "gpg2" | "gpgsm" | "gpg-connect-agent"
    ) && let Some(caller) = parent(pid).and_then(program_name)
        && !matches!(caller.as_str(), "sh" | "bash" | "zsh" | "fish" | "dash")
    {
        return Some(caller);
    }
    Some(name)
}
