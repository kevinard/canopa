//! Ordinary xdg-shell dialogs. The compositor retains focus and session-lock policy.
use crate::{
    controller::{Controller, FIRST_ACCOUNT, Phase, RETRY_DELAY},
    native::{self, Event as AuthEvent},
};
use anyhow::{Result, bail};
use calloop::{
    EventLoop, LoopHandle, RegistrationToken,
    channel::{self, Event},
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use canopa_session_ui::{
    presentation::{Cursor, Pointer},
    repeat::Repeat,
    settings::Settings,
    touch::Touch,
    view::{DIALOG_MIN_HEIGHT, DIALOG_WIDTH, FocusKey},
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
use std::{path::PathBuf, time::Duration};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
};

struct App {
    accessibility: Option<canopa_session_ui::accessibility::Accessibility>,
    identities: crate::identity::Worker,
    identity_key: Option<(u64, u32)>,
    identity_epoch: u64,
    packages: channel::Sender<(u64, String)>,
    input: canopa_session_ui::input::Keyboard,
    handle: LoopHandle<'static, App>,
    qh: QueueHandle<Self>,
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shell: XdgShell,
    shm: Shm,
    graphics: canopa_session_ui::presentation::Graphics,
    window: Option<Window>,
    configured: bool,
    focused: bool,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    pointers: Vec<(wl_seat::WlSeat, ThemedPointer)>,
    touch: Touch,
    repeat: Repeat,
    cursor_cache: canopa_session_ui::presentation::CursorCache,
    controller: Option<Controller>,
    settings: Settings,
    width: u32,
    height: u32,
    /// The logical height last asked of the compositor; it grows within a request.
    requested: u32,
    /// The height the compositor says a window may have.
    room: Option<u32>,
    scale: i32,
    dirty: bool,
    exit: bool,
    error: bool,
    ready: bool,
    watchdog: Option<RegistrationToken>,
    notify: Option<PathBuf>,
}
fn ready(path: &std::path::Path) -> std::io::Result<()> {
    use std::{
        os::unix::ffi::OsStrExt,
        os::{
            linux::net::SocketAddrExt,
            unix::net::{SocketAddr, UnixDatagram},
        },
    };
    let bytes = path.as_os_str().as_bytes();
    let address = if bytes.first() == Some(&b'@') {
        SocketAddr::from_abstract_name(&bytes[1..])?
    } else {
        SocketAddr::from_pathname(path)?
    };
    UnixDatagram::unbound()?.send_to_addr(b"READY=1", &address)?;
    Ok(())
}
pub fn run(settings: Settings, session: &str, notify: Option<PathBuf>) -> Result<()> {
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
    let (sender, receiver) = channel::channel();
    let _native = native::Runtime::start(session, settings.auth_timeout as u32, sender)?;
    let (identity_sender, identity_receiver) = channel::channel();
    let identities = crate::identity::Worker::start(move |epoch, identity| {
        let _ = identity_sender.send((epoch, identity));
    });
    let (packages, package_receiver) = channel::channel();
    let mut app = App {
        packages,
        identities,
        identity_key: None,
        identity_epoch: 0,
        accessibility: None,
        input: Default::default(),
        handle: loop_.handle(),
        qh: qh.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        compositor,
        shell,
        shm,
        graphics,
        window: None,
        configured: false,
        focused: false,
        keyboards: Vec::new(),
        pointers: Vec::new(),

        touch: Touch::default(),
        repeat: Repeat::default(),
        cursor_cache: Default::default(),
        controller: None,
        settings,
        // Every request sizes its own window.
        width: DIALOG_WIDTH,
        height: DIALOG_MIN_HEIGHT,
        requested: 0,
        room: None,
        scale: 1,
        dirty: false,
        exit: false,
        error: false,
        ready: false,
        watchdog: None,
        notify,
    };
    loop_
        .handle()
        .insert_source(identity_receiver, |event, _, app: &mut App| {
            if let Event::Msg((epoch, identity)) = event
                && epoch == app.identity_epoch
                && let Some((generation, uid)) = app.identity_key
                && let Some(c) = &mut app.controller
                && c.generation == generation
            {
                // An account without metadata is not looked up again.
                c.identity(uid, identity);
                app.redraw();
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    loop_
        .handle()
        .insert_source(package_receiver, |event, _, app: &mut App| {
            if let Event::Msg((generation, package)) = event
                && let Some(c) = &mut app.controller
            {
                c.package(generation, package);
                app.redraw();
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let (a11y_sender, a11y_receiver) = channel::channel();
    app.accessibility = Some(canopa_session_ui::accessibility::Accessibility::new(
        &fl!("polkit-title"),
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

    app.watchdog = Some(
        app.handle
            .insert_source(
                Timer::from_duration(Duration::from_secs(10)),
                |_, _, app| {
                    app.watchdog = None;
                    if !app.ready {
                        app.error = true;
                        app.exit = true;
                    }
                    TimeoutAction::Drop
                },
            )
            .map_err(|error| anyhow::anyhow!(error.to_string()))?,
    );
    loop_
        .handle()
        .insert_source(receiver, |event, _, app| {
            if let Event::Msg(event) = event
                && let Err(error) = app.event(event)
            {
                eprintln!("canopa-polkit: {error:#}");
                app.error = true;
                app.exit = true;
            }
        })
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    WaylandSource::new(connection.clone(), queue)
        .insert(loop_.handle())
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    while !app.exit {
        loop_.dispatch(None, &mut app)?;
        if !app.exit {
            app.paint()?;
        }
        connection.flush()?;
    }
    if app.error {
        bail!("authentication agent stopped unexpectedly");
    }
    Ok(())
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
            a.update(&fl!("polkit-title"), &c.ui, &self.settings, self.focused);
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
        match request.operation {
            Operation::Control(id) => self.action(id),
            Operation::Submit => self.action(2),
            Operation::Cancel => self.action(3),
            Operation::Replace(secret) => {
                if let Some(c) = &mut self.controller
                    && c.accepts_input()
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
                    && c.accepts_input()
                {
                    select(&mut c.ui.secret, anchor, focus, echo);
                }
            }
        }
        self.redraw();
    }

    fn remove_watchdog(&mut self) {
        if let Some(token) = self.watchdog.take() {
            self.handle.remove(token);
        }
    }
    /// Cancel a request the native agent did not end in time.
    fn arm_watchdog(&mut self) -> Result<()> {
        self.remove_watchdog();
        let generation = self.controller.as_ref().map_or(0, |c| c.generation);
        let timeout = Duration::from_secs(self.settings.auth_timeout + 3);
        self.watchdog = Some(
            self.handle
                .insert_source(Timer::from_duration(timeout), move |_, _, app| {
                    app.watchdog = None;
                    if let Some(c) = &mut app.controller
                        && c.active()
                        && c.generation == generation
                    {
                        c.cancel();
                        app.redraw();
                        if app.arm_cancel_watchdog().is_err() {
                            app.error = true;
                            app.exit = true;
                        }
                    }
                    TimeoutAction::Drop
                })
                .map_err(|error| anyhow::anyhow!(error.to_string()))?,
        );
        Ok(())
    }
    /// Someone is at the request: its time starts again.
    fn attended(&mut self) {
        let Some(c) = self.controller.as_ref().filter(|c| c.waits_for_person()) else {
            return;
        };
        native::Runtime::command(c.generation, 0, 4, 0, None);
        // Without one the native agent's own deadline remains.
        let _ = self.arm_watchdog();
    }
    fn arm_cancel_watchdog(&mut self) -> Result<()> {
        self.remove_watchdog();
        let generation = self.controller.as_ref().map(|c| c.generation).unwrap_or(0);
        self.watchdog = Some(
            self.handle
                .insert_source(
                    Timer::from_duration(Duration::from_secs(3)),
                    move |_, _, app| {
                        app.watchdog = None;
                        if app
                            .controller
                            .as_ref()
                            .is_some_and(|c| c.active() && c.generation == generation)
                        {
                            app.error = true;
                            app.exit = true;
                        }
                        TimeoutAction::Drop
                    },
                )
                .map_err(|error| anyhow::anyhow!(error.to_string()))?,
        );
        Ok(())
    }
    fn event(&mut self, event: AuthEvent) -> Result<()> {
        match event {
            AuthEvent::Ready => {
                self.ready = true;
                self.remove_watchdog();
                if let Some(path) = self.notify.take() {
                    ready(&path)?;
                }
            }
            AuthEvent::Stopped(status) => {
                self.error = status != 0;
                self.exit = true;
            }
            AuthEvent::Stopping => self.exit = true,
            AuthEvent::Fatal => {
                self.error = true;
                self.exit = true;
            }
            event => {
                let begin = matches!(event, AuthEvent::Begin { .. });
                let failed = matches!(event, AuthEvent::Failed { .. });
                let subject = match &event {
                    AuthEvent::Begin {
                        generation,
                        subject_pid: Some(pid),
                        ..
                    } => Some((*generation, crate::controller::Subject::read(*pid))),
                    _ => None,
                };
                if begin {
                    self.remove_watchdog();
                    if self.controller.is_none() {
                        let controller = Controller::new(&self.settings)?;
                        controller.ui.motion().enable();
                        self.controller = Some(controller);
                    }
                    if self.window.is_none() {
                        let window = self.shell.create_window(
                            self.compositor.create_surface(&self.qh),
                            WindowDecorations::RequestServer,
                            &self.qh,
                        );
                        window.set_app_id("org.canopa.Polkit");
                        window.set_title(fl!("polkit-window-title"));
                        self.window = Some(window);
                        self.configured = false;
                        self.focused = false;
                        self.requested = 0;
                        self.scale = 1;
                    }
                }
                if let Some(c) = &mut self.controller {
                    c.event(event);
                    if failed {
                        // The next attempt starts by itself as soon as the agent allows it.
                        let (generation, serial) = (c.generation, c.serial);
                        self.handle
                            .insert_source(Timer::from_duration(RETRY_DELAY), move |_, _, app| {
                                if let Some(c) = &mut app.controller {
                                    c.retry(generation, serial);
                                }
                                app.redraw();
                                TimeoutAction::Drop
                            })
                            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
                    }
                    if let Some((generation, subject)) = subject {
                        if let Some(path) = subject.installed().map(ToOwned::to_owned) {
                            let packages = self.packages.clone();
                            // The package database can take a moment to read.
                            std::thread::spawn(move || {
                                if let Some(package) = canopa_session_ui::process::package(&path) {
                                    let _ = packages.send((generation, package));
                                }
                            });
                        }
                        c.subject(generation, subject);
                    }
                }
                if begin
                    && self.requested == 0
                    && let (Some(window), Some(c)) = (&self.window, &mut self.controller)
                {
                    // The new window fits the request; it grows if a later step needs room.
                    c.refresh();
                    let (width, height) = c.ui.dialog_size(&self.settings, self.room);
                    window.set_min_size(Some((width, height)));
                    window.set_max_size(Some((width, height)));
                    window.commit();
                    self.width = width;
                    self.height = height;
                    self.requested = height;
                }
                if begin {
                    self.arm_watchdog()?;
                }
                if self.controller.as_ref().is_some_and(|c| !c.active()) {
                    self.remove_watchdog();
                    if let Some(c) = &self.controller {
                        c.ui.retire_presentation("");
                    }
                    self.window = None;
                    self.configured = false;
                    self.focused = false;
                    // Retire frame storage with the dialog, including visible OTP frames.
                }
                self.redraw();
            }
        }
        Ok(())
    }
    fn action(&mut self, id: usize) {
        self.attended();
        if id == canopa_session_ui::input::LAYOUT_CONTROL {
            self.input.cycle();
            self.redraw();
            return;
        }
        if id == canopa_session_ui::input::REVEAL_CONTROL {
            if let Some(c) = &mut self.controller {
                c.ui.toggle_reveal();
            }
            self.redraw();
            return;
        }
        if let Some(c) = &mut self.controller
            // Keys act on the controls as they are, like the pointer.
            && c.ui.controls.iter().any(|control| control.id == id && control.enabled)
        {
            match id {
                2 => c.submit(),
                3 => c.cancel(),
                4 => c.details(),
                id if id >= FIRST_ACCOUNT => c.select(id - FIRST_ACCOUNT),
                _ => {}
            }
        }
        if self
            .controller
            .as_ref()
            .is_some_and(|c| c.phase == Phase::Cancelling)
            && self.arm_cancel_watchdog().is_err()
        {
            self.error = true;
            self.exit = true;
        }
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
        self.attended();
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
            Keysym::Return | Keysym::KP_Enter => self.action(2),
            Keysym::Escape if c.showing_details() => c.escape(),
            Keysym::Escape => self.action(3),
            Keysym::Page_Down => self.action(4),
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
        let key = self
            .controller
            .as_ref()
            .and_then(|c| c.unknown_uid().map(|uid| (c.generation, uid)));
        if key != self.identity_key {
            self.identity_key = key;
            self.identity_epoch = self.identities.request(key.map(|(_, uid)| uid));
        }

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
            a.update(&fl!("polkit-title"), &c.ui, &self.settings, self.focused);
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
            self.action(3);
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
        self.height = c
            .new_size
            .1
            .map_or(self.requested, |v| v.get())
            // Never below the content height asked for: that would clip the footer.
            .max(self.requested)
            .max(DIALOG_MIN_HEIGHT);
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
            self.attended();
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
