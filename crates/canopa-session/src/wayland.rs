use crate::{
    auth, background,
    fade::{self, Fade},
    ipc,
    lock_ui::LockUi,
    settings::{Background, Settings},
};
use anyhow::{Context, Result, ensure};
use calloop::{
    EventLoop, LoopHandle,
    channel::{self, Event},
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use canopa_config::{Component, Document, Request};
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
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
        SessionLockSurfaceConfigure,
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, raw::RawPool},
    subcompositor::SubcompositorState,
};
use std::{
    io::Write,
    os::fd::{FromRawFd, OwnedFd},
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
};

pub fn check_config(request: Request, component: Component, show_source: bool) -> Result<()> {
    let loaded = Settings::load(&request, component).map(|(_, document)| document);
    report_config(component, loaded, show_source)
}
/// Print the check's result as the JSON that `canopa config check` reads.
pub fn report_config(
    component: Component,
    loaded: Result<Document>,
    show_source: bool,
) -> Result<()> {
    match loaded {
        Ok(document) => {
            println!(
                "{}",
                serde_json::json!({"component":component,"source":document.info()})
            );
            Ok(())
        }
        Err(error) => {
            if show_source {
                eprintln!("{error:#}");
            }
            let diagnostic = if let Some(d) = error.downcast_ref::<canopa_config::Diagnostic>() {
                serde_json::to_value(d)?
            } else {
                serde_json::json!({"code":"session-schema","message":"invalid session configuration"})
            };
            println!(
                "{}",
                serde_json::json!({"component":component,"error":diagnostic})
            );
            anyhow::bail!("configuration check failed")
        }
    }
}
fn validate_images(settings: &Settings) -> Result<()> {
    for bg in std::iter::once(&settings.background).chain(settings.outputs.values()) {
        if let Some(path) = &bg.image {
            background::load(path)?;
        }
    }
    Ok(())
}
enum Role {
    Wallpaper(LayerSurface),
    Lock(SessionLockSurface),
}
impl Role {
    fn surface(&self) -> &wl_surface::WlSurface {
        match self {
            Self::Wallpaper(s) => s.wl_surface(),
            Self::Lock(s) => s.wl_surface(),
        }
    }
}
struct DisplaySurface {
    presentation_key: String,
    output: wl_output::WlOutput,
    role: Role,
    width: u32,
    height: u32,
    scale: i32,
    dirty: bool,
    /// Wallpaper mode: the prepared image for the next submission.
    background: Option<image::RgbImage>,
    /// Wallpaper mode: the physical size of the submitted image, if any.
    shown: Option<(u32, u32)>,
    /// Wallpaper mode: pictures fading in above the submitted one, newest last.
    fades: Vec<Fade>,
    /// Lock mode: the physical size the wallpaper was last prepared for, and
    /// the result. A failure is kept too, so an unreadable wallpaper is not
    /// decoded again on every repaint; it is retried when the size changes.
    lock_background: Option<(
        (u32, u32),
        Option<canopa_session_ui::presentation::Background>,
    )>,
}
struct Wallpaper {
    base: Settings,
    assignments: crate::wallpaper_state::Saved,
    persisted: crate::wallpaper_state::Saved,
    path: Option<std::path::PathBuf>,
    sources: Vec<std::path::PathBuf>,
    sources_baseline: crate::file_watch::Snapshot,
    observer: Option<crate::file_watch::Observer>,
    timer: Option<calloop::RegistrationToken>,
    slide_cursor: Option<usize>,
}
enum Update {
    WallpaperChanged,
    Accessibility(canopa_session_ui::accessibility::Request),
    Authentication {
        generation: u64,
        event: auth::Event,
    },
    Battery(canopa_widgets::battery::BatteryState),
    Media(Option<canopa_session_ui::view::NowPlaying>),
    Notifications(Option<String>),
    Custom {
        name: String,
        text: Option<String>,
    },
    /// The computer is about to sleep, and waits for the answer.
    Sleep(tokio::sync::oneshot::Sender<()>),
}
pub(crate) struct App {
    graphics: canopa_session_ui::presentation::Graphics,
    wallpaper: Option<Wallpaper>,
    accessibility: Option<canopa_session_ui::accessibility::Accessibility>,
    input: canopa_session_ui::input::Keyboard,
    conn: Connection,
    qh: QueueHandle<Self>,
    handle: LoopHandle<'static, Self>,
    registry: RegistryState,
    compositor: CompositorState,
    /// Cross-fades the wallpaper; without it changes are immediate.
    subcompositor: Option<SubcompositorState>,
    outputs: OutputState,
    seats: SeatState,
    shm: Shm,
    layer: Option<LayerShell>,
    session: Option<SessionLock>,
    surfaces: Vec<DisplaySurface>,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    pointers: Vec<(wl_seat::WlSeat, ThemedPointer)>,
    touch: Touch,
    repeat: Repeat,
    /// The surface last typed on or pressed, by its presentation key.
    active: Option<String>,
    cursor_cache: canopa_session_ui::presentation::CursorCache,
    layouts: Vec<(wl_keyboard::WlKeyboard, Vec<String>)>,
    settings: Settings,
    request: Request,
    ui: Option<LockUi>,
    confirmed: bool,
    exit: bool,
    error: Option<anyhow::Error>,
    ready: Option<OwnedFd>,
    updates: channel::Sender<Update>,
    authentication: Option<auth::Worker>,
    auth_generation: u64,
    auth_timeout: Option<calloop::RegistrationToken>,
    retry_after: Instant,
    /// PAM's last secret question, asked of the person before PAM asks again.
    question: String,
    /// The response was submitted before PAM asked; it answers the next prompt.
    submit_on_prompt: bool,
    /// A timer waits for the check to be a slow one.
    following: bool,
    /// The person answered something in this attempt.
    answered: bool,
    /// What PAM modules said in this attempt.
    said: canopa_session_ui::conversation::Said,
    last_input: Instant,
    /// Accepted: the surface is giving way and takes no more input.
    leaving: bool,
    logind: Option<crate::logind::Tracker>,
    widgets: Option<WidgetRuntime>,
    /// Returns an untouched lock screen to its glance view.
    rest_timer: Option<calloop::RegistrationToken>,
}

fn initialize(
    settings: Settings,
    request: Request,
    locker: bool,
    ui: Option<LockUi>,
    ready: Option<OwnedFd>,
) -> Result<(App, EventLoop<'static, App>)> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let event_loop = EventLoop::try_new()?;
    let (updates, receiver) = channel::channel();
    event_loop
        .handle()
        .insert_source(receiver, |event, _, app: &mut App| {
            if let Event::Msg(update) = event {
                match update {
                    Update::Sleep(ready) => {
                        app.prepare_for_sleep();
                        let _ = ready.send(());
                        return;
                    }
                    Update::WallpaperChanged => {
                        if let Err(error) = app.reload_wallpaper(false) {
                            eprintln!("wallpaper source update rejected: {error}");
                        }
                    }
                    Update::Accessibility(request) => app.accessible(request),
                    Update::Authentication { generation, event } => {
                        app.authentication_event(generation, event);
                    }
                    Update::Battery(battery) => {
                        if let Some(ui) = &mut app.ui {
                            if ui.battery.as_ref() == Some(&battery) {
                                return;
                            }
                            ui.battery = Some(battery);
                        }
                    }
                    Update::Media(label) => {
                        if let Some(ui) = &mut app.ui {
                            if ui.media == label {
                                return;
                            }
                            ui.media = label;
                        }
                    }
                    Update::Notifications(lines) => {
                        if let Some(ui) = &mut app.ui {
                            if ui.notifications == lines {
                                return;
                            }
                            ui.notifications = lines;
                        }
                    }
                    Update::Custom { name, text } => {
                        if let Some(ui) = &mut app.ui {
                            if ui.custom.get(&name) == text.as_ref() {
                                return;
                            }
                            if let Some(text) = text {
                                ui.custom.insert(name, text);
                            } else {
                                ui.custom.remove(&name);
                            }
                        }
                    }
                }
                app.redraw();
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let layer = if locker {
        None
    } else {
        Some(LayerShell::bind(&globals, &qh)?)
    };
    let session = if locker {
        Some(
            SessionLockState::new(&globals, &qh)
                .lock(&qh)
                .context("compositor does not support ext-session-lock-v1")?,
        )
    } else {
        None
    };
    let accessibility = ui.as_ref().map(|_| {
        let sender = updates.clone();
        let send = canopa_session_ui::accessibility::while_screen_reader_runs(move |request| {
            let _ = sender.send(Update::Accessibility(request));
        });
        canopa_session_ui::accessibility::Accessibility::new(&fl!("lock-title"), send)
    });
    let graphics = canopa_session_ui::presentation::Graphics::new(
        &conn,
        &qh,
        &event_loop.handle(),
        App::repaint,
    )?;
    let compositor = CompositorState::bind(&globals, &qh)?;
    let subcompositor = (!locker)
        .then(|| SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh).ok())
        .flatten();
    let mut app = App {
        graphics,
        wallpaper: None,
        accessibility,
        input: Default::default(),
        compositor,
        subcompositor,
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        registry: RegistryState::new(&globals),
        shm: Shm::bind(&globals, &qh)?,
        conn: conn.clone(),
        qh: qh.clone(),
        handle: event_loop.handle(),
        layer,
        session,
        surfaces: vec![],
        keyboards: vec![],
        pointers: vec![],

        touch: Touch::default(),
        repeat: Repeat::default(),
        active: None,
        cursor_cache: Default::default(),
        layouts: vec![],
        settings,
        request,
        ui,
        confirmed: false,
        exit: false,
        error: None,
        ready,
        updates,
        authentication: None,
        auth_generation: 0,
        auth_timeout: None,
        question: canopa_session_ui::password_prompt(),
        submit_on_prompt: false,
        following: false,
        answered: false,
        said: Default::default(),
        last_input: Instant::now(),
        leaving: false,
        retry_after: Instant::now(),
        logind: None,
        widgets: None,
        rest_timer: None,
    };
    for output in app.outputs.outputs() {
        app.add_output(output);
    }
    WaylandSource::new(conn, queue)
        .insert(event_loop.handle())
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    Ok((app, event_loop))
}
pub fn wallpaper(request: Request) -> Result<()> {
    let (base, document) = Settings::load(&request, Component::Wallpaper)?;
    let path = crate::wallpaper_state::Saved::path();
    let mut saved = path
        .as_ref()
        .and_then(|p| crate::wallpaper_state::Saved::load(p).ok())
        .unwrap_or_default();
    let mut settings = saved.apply(&base);
    if validate_images(&settings).is_err() {
        eprintln!("saved wallpaper unavailable; using configured assignments");
        saved = Default::default();
        settings = base.clone();
        validate_images(&settings)?;
    }
    let server = ipc::Server::bind()?;
    let (mut app, mut event_loop) = initialize(settings, request, false, None, None)?;
    let sources = app.wallpaper_sources(&document);
    app.wallpaper = Some(Wallpaper {
        base,
        assignments: saved.clone(),
        persisted: saved,
        path,
        sources_baseline: crate::file_watch::snapshot(
            &sources
                .iter()
                .cloned()
                .map(canopa_file::watch::Target::File)
                .collect::<Vec<_>>(),
        ),
        sources,
        observer: None,
        timer: None,
        slide_cursor: None,
    });
    let updates = app.updates.clone();
    let observer = crate::file_watch::Observer::start(app.wallpaper_targets(), move || {
        let _ = updates.send(Update::WallpaperChanged);
    });
    app.wallpaper.as_mut().unwrap().observer = Some(observer);
    app.schedule_slideshow()?;
    let (sender, receiver) = channel::sync_channel(1);
    // One socket reader, one outstanding command, no thread/task per client.
    let listener = server.listener.try_clone()?;
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut stream) = connection else {
                break;
            };
            match ipc::read_request(&mut stream) {
                Ok(request) => {
                    if sender.send((request, stream)).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = ipc::respond(&mut stream, &ipc::Response::error(error));
                }
            }
        }
    });
    event_loop
        .handle()
        .insert_source(receiver, |event, _, app: &mut App| {
            if let Event::Msg((request, mut stream)) = event {
                let response = match app.command(request) {
                    Ok(response) => response,
                    Err(error) => ipc::Response::error(error),
                };
                let _ = ipc::respond(&mut stream, &response);
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    run(&mut app, &mut event_loop)
}
pub fn lock(
    mut settings: Settings,
    ready_fd: Option<i32>,
    logind_session: Option<String>,
) -> Result<()> {
    let username = auth::preflight()?;
    // A lock-screen image chosen through the Wallpaper portal replaces the
    // desktop wallpaper copy; an image set in the lockscreen block wins.
    if settings.background.image.is_none()
        && let Some(image) = crate::portal_lock_image::store()
            .as_deref()
            .and_then(crate::portal_lock_image::lock_image_in)
    {
        settings.background.image = Some(image);
        settings.background.fit = Default::default();
    }
    if settings.use_wallpaper
        && let Ok(snapshot) =
            ipc::send_with_timeout(&ipc::Request::Status {}, Duration::from_millis(300))
    {
        for output in snapshot.outputs {
            if settings.background.image.is_none() && !settings.outputs.contains_key(&output.name) {
                if output.built_in {
                    settings.built_in_wallpaper.insert(output.name.clone());
                }
                settings.outputs.insert(output.name, output.background);
            }
        }
    }
    // The lock shows the person's full name; PAM uses the login name.
    let mut ui = LockUi::new(&settings, auth::display_name().unwrap_or(username.clone()))?;
    crate::lock_ui::configure(&mut ui);
    crate::lock_ui::identify(&mut ui, &username);
    // The lock opens on its glance view; a key or a click shows the form.
    ui.resting = settings.rests();
    ui.prompt = Some(provisional_prompt(canopa_session_ui::password_prompt()));
    ui.motion().enable();
    let ready = if let Some(fd) = ready_fd {
        ensure!(
            fd > 2,
            "ready-fd must be an inherited descriptor above stderr"
        );
        // Duplicate so the caller's ownership is untouched. A bad descriptor fails
        // before locking; the byte is sent only from the locked protocol callback.
        let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        ensure!(
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } >= 0,
            "cannot protect readiness descriptor"
        );
        ensure!(copy >= 0, "ready-fd is invalid");
        Some(unsafe { OwnedFd::from_raw_fd(copy) })
    } else {
        None
    };
    let (mut app, mut event_loop) = initialize(settings, Request::Defaults, true, Some(ui), ready)?;
    let updates = app.updates.clone();
    app.logind = Some(crate::logind::Tracker::start(
        logind_session,
        move |ready| {
            let _ = updates.send(Update::Sleep(ready));
        },
    ));
    app.handle
        .insert_source(Timer::immediate(), move |_, _, app: &mut App| {
            if app.ui.as_ref().is_some_and(|ui| ui.tick(&app.settings)) {
                for surface in &mut app.surfaces {
                    surface.dirty = true;
                }
            }
            TimeoutAction::ToDuration(Duration::from_secs(if app.settings.minute_resolution() {
                60 - chrono::Timelike::second(&chrono::Local::now()) as u64
            } else {
                1
            }))
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    run(&mut app, &mut event_loop)
}
fn run(app: &mut App, event_loop: &mut EventLoop<'static, App>) -> Result<()> {
    while !app.exit {
        event_loop.dispatch(None, app)?;
        // An authenticated unlock retires the lock surfaces immediately. GPU
        // presentation can wait for a frame that the compositor will never send
        // once unlocked, so never submit another frame after a terminal event.
        if !app.exit {
            app.paint();
        }
        app.conn.flush()?;
    }
    if let Some(error) = app.error.take() {
        return Err(error);
    }
    Ok(())
}
use crate::lock_ui::{CANCEL_CHANGE, CHANGE_PASSWORD, STEP_BACK, UNLOCK};
use canopa_session_ui::{
    presentation::{Cursor, Pointer},
    repeat::Repeat,
    touch::Touch,
    view::FocusKey,
};
/// How long a revealed password stays so without input on a lock screen that
/// never rests.
const REVEALED_FOR: Duration = Duration::from_secs(30);
/// A question the locker asks by itself, before PAM does.
const PROVISIONAL: u64 = u64::MAX;
fn provisional_prompt(text: String) -> crate::lock_ui::Prompt {
    crate::lock_ui::Prompt {
        id: PROVISIONAL,
        text,
        echo: false,
    }
}
impl App {
    fn accessible(&mut self, request: canopa_session_ui::accessibility::Request) {
        use canopa_session_ui::accessibility::{Operation, select};
        if let (Some(a), Some(ui)) = (&mut self.accessibility, &self.ui) {
            a.update(&fl!("lock-title"), ui, &self.settings, self.confirmed);
        }
        if !self.confirmed
            || self.leaving
            || !self
                .accessibility
                .as_ref()
                .is_some_and(|a| a.accepts(&request))
        {
            return;
        }
        // An assistive action names its target: unlike a key, it must not be
        // spent on waking a resting lock screen.
        self.wake();
        match request.operation {
            Operation::Submit => self.key(KeyEvent {
                time: 0,
                raw_code: 28,
                keysym: Keysym::Return,
                utf8: None,
            }),
            Operation::Cancel => self.key(KeyEvent {
                time: 0,
                raw_code: 1,
                keysym: Keysym::Escape,
                utf8: None,
            }),
            Operation::Control(id) => self.control(id),
            Operation::Replace(secret) => {
                if let Some(ui) = &mut self.ui
                    && ui.prompt.is_some()
                    && !ui.hide_input
                {
                    ui.secret.clear();
                    ui.secret.push(secret.text());
                    crate::lock_ui::forget_attempt(ui);
                    self.last_input = Instant::now();
                }
            }
            Operation::Select {
                anchor,
                focus,
                echo,
            } => {
                if let Some(ui) = &mut self.ui
                    && ui.prompt.is_some()
                    && !ui.hide_input
                {
                    select(&mut ui.secret, anchor, focus, echo);
                }
            }
        }
        self.redraw();
    }

    /// Renderer wakeups (animations, timed redraws, retries) repaint the
    /// retained widgets without invalidating the presentation model. Outputs
    /// whose retry is not yet due defer themselves in `present()`.
    fn repaint(&mut self) {
        for surface in &mut self.surfaces {
            surface.dirty = true;
        }
    }
    fn redraw(&mut self) {
        if let Some(ui) = &mut self.ui {
            let slow_at = ui.follow_check();
            crate::lock_ui::update_actions(ui, self.answered);
            ui.changed();
            // A check that takes long gets a Cancel button.
            if let Some(at) = slow_at
                && !self.following
            {
                self.following = self
                    .handle
                    .insert_source(Timer::from_deadline(at), |_, _, app: &mut App| {
                        app.following = false;
                        app.redraw();
                        TimeoutAction::Drop
                    })
                    .is_ok();
            }
        }
        for surface in &mut self.surfaces {
            surface.dirty = true;
        }
    }
    fn add_output(&mut self, output: wl_output::WlOutput) {
        if self.surfaces.iter().any(|s| s.output == output) {
            return;
        }
        let surface = self.compositor.create_surface(&self.qh);
        let role = if let Some(session) = &self.session {
            Role::Lock(session.create_lock_surface(surface, &output, &self.qh))
        } else {
            let layer = self.layer.as_ref().unwrap().create_layer_surface(
                &self.qh,
                surface,
                Layer::Background,
                Some("canopa-wallpaper"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            let region = smithay_client_toolkit::compositor::Region::new(&self.compositor)
                .expect("wl_compositor region");
            layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
            layer.commit();
            Role::Wallpaper(layer)
        };
        self.surfaces.push(DisplaySurface {
            presentation_key: format!("session-surface-{}", role.surface().id().protocol_id()),
            output,
            role,
            width: 0,
            height: 0,
            scale: 1,
            dirty: true,
            background: None,
            shown: None,
            fades: Vec::new(),
            lock_background: None,
        });
    }
    fn paint(&mut self) {
        if let (Some(a), Some(ui)) = (&mut self.accessibility, &self.ui) {
            a.update(&fl!("lock-title"), ui, &self.settings, self.confirmed);
        }

        let mut prepared = false;
        for record in &mut self.surfaces {
            if !record.dirty || record.width == 0 || record.height == 0 {
                continue;
            }
            record.dirty = false;
            prepared = true;
            let name = self
                .outputs
                .info(&record.output)
                .and_then(|i| i.name)
                .unwrap_or_default();
            let width = record.width.saturating_mul(record.scale as u32);
            let height = record.height.saturating_mul(record.scale as u32);
            if let Some(ui) = &self.ui {
                if record
                    .lock_background
                    .as_ref()
                    .is_none_or(|(size, _)| *size != (width, height))
                {
                    record.lock_background = Some((
                        (width, height),
                        lock_background(&self.settings, &name, width, height),
                    ));
                }
                let Role::Lock(role) = &record.role else {
                    continue;
                };
                let surface = role.wl_surface();
                surface.set_buffer_scale(record.scale);
                let result = ui.present(
                    &self.settings,
                    &self.graphics,
                    self.graphics
                        .lock_surface(role, self.session.as_ref().unwrap()),
                    canopa_session_ui::presentation::Frame {
                        key: &record.presentation_key,
                        output: &name,
                        width,
                        height,
                        scale: canopa_session_ui::view::screen_scale(width, height),
                        background: record
                            .lock_background
                            .as_ref()
                            .and_then(|(_, image)| image.clone()),
                    },
                );
                if let Err(error) = result {
                    eprintln!("lock presentation failed: {error}");
                    self.graphics.retry();
                    // A failed output must never take away every unlock prompt.
                    // Keep the compositor lock and retry on the next model/frame
                    // update; the presentation host downgrades persistent GPU
                    // failures independently for this surface.
                    record.dirty = true;
                }
                continue;
            }
            let chosen = record
                .background
                .take()
                .filter(|image| image.dimensions() == (width, height));
            // A new choice fades in over the picture already shown.
            let fades = chosen.is_some()
                && record.shown == Some((width, height))
                && !self.settings.appearance.reduced_motion();
            let image = match chosen.map_or_else(
                || {
                    let bg = self.settings.for_output(&name);
                    background::wallpaper_source(bg.image.as_deref(), &self.settings).and_then(
                        |source| {
                            background::render_source(
                                source.as_ref(),
                                bg.fit,
                                self.settings.color,
                                width,
                                height,
                            )
                        },
                    )
                },
                Ok,
            ) {
                Ok(image) => image,
                Err(error) => {
                    eprintln!("session surface preparation failed: {error}");
                    continue;
                }
            };
            if fades
                && let Some(subcompositor) = &self.subcompositor
                && let Ok(fade) = Fade::start(
                    image.clone(),
                    record.role.surface(),
                    record.scale,
                    subcompositor,
                    &self.shm,
                    &self.qh,
                )
            {
                record.fades.push(fade);
                record.role.surface().commit();
                // An output that shows nothing (asleep, hidden) sends no frames.
                let _ = self.handle.insert_source(
                    Timer::from_duration(fade::DURATION + Duration::from_millis(80)),
                    |_, _, app: &mut App| {
                        app.settle_fades();
                        TimeoutAction::Drop
                    },
                );
                continue;
            }
            match submit(&image, record, &self.shm, &self.qh) {
                Ok(()) => record.fades.clear(),
                Err(error) => eprintln!("session surface submission failed: {error}"),
            }
        }
        if prepared && self.ui.is_none() {
            trim();
        }
    }
    /// Draw the next step of the fade on `surface`.
    fn step_fade(&mut self, surface: &wl_surface::WlSurface) {
        let Some(fade) = self
            .surfaces
            .iter_mut()
            .flat_map(|record| &mut record.fades)
            .find(|fade| fade.surface() == surface)
        else {
            return;
        };
        if fade.finished() || fade.draw(&self.qh).is_err() {
            self.settle_fades();
        }
    }
    /// Make the newest finished fade of each output its wallpaper.
    fn settle_fades(&mut self) {
        for record in &mut self.surfaces {
            let Some(last) = record.fades.iter().rposition(Fade::finished) else {
                continue;
            };
            let image = record.fades[last].image().clone();
            match submit(&image, record, &self.shm, &self.qh) {
                // The submitted picture replaces the fade in the same moment.
                Ok(()) => drop(record.fades.drain(..=last)),
                Err(error) => eprintln!("wallpaper submission failed: {error}"),
            }
        }
        trim();
    }
    fn wallpaper_sources(&self, document: &canopa_config::Document) -> Vec<std::path::PathBuf> {
        let mut paths = document
            .info()
            .path
            .iter()
            .cloned()
            .chain(document.info().dependencies.iter().map(|d| d.path.clone()))
            .collect::<Vec<_>>();
        if self.request == Request::Discover
            && let Ok(home) = canopa_config::config_home()
        {
            paths.push(home.join("canopa/config.kdl"));
        }
        paths
    }
    fn wallpaper_targets(&self) -> Vec<canopa_file::watch::Target> {
        use canopa_file::watch::Target;
        let Some(wallpaper) = &self.wallpaper else {
            return Vec::new();
        };
        let mut targets = wallpaper
            .sources
            .iter()
            .cloned()
            .map(Target::File)
            .collect::<Vec<_>>();
        for settings in [&self.settings, &wallpaper.base] {
            targets.extend(
                std::iter::once(&settings.background)
                    .chain(settings.outputs.values())
                    .filter_map(|bg| bg.image.clone())
                    .map(Target::File),
            );
        }
        if let Some(slideshow) = &wallpaper.assignments.slideshow {
            targets.push(Target::Directory(slideshow.directory.clone()));
        }
        targets.truncate(256);
        targets
    }
    fn prepare_wallpaper(&self, candidate: &Settings) -> Result<Vec<Option<image::RgbImage>>> {
        type Targets = Vec<(usize, u32, u32, background::Fit)>;
        let mut groups = std::collections::BTreeMap::<Option<std::path::PathBuf>, Targets>::new();
        for bg in std::iter::once(&candidate.background).chain(candidate.outputs.values()) {
            groups.entry(bg.image.clone()).or_default();
        }
        let mut prepared: Vec<Option<image::RgbImage>> =
            (0..self.surfaces.len()).map(|_| None).collect();
        let mut total = 0usize;
        for (index, surface) in self.surfaces.iter().enumerate() {
            if surface.width == 0 || surface.height == 0 {
                continue;
            }
            let width = surface.width.saturating_mul(surface.scale as u32);
            let height = surface.height.saturating_mul(surface.scale as u32);
            total = total
                .checked_add(background::dimensions(width, height)?)
                .context("wallpaper surface budget overflow")?;
            ensure!(
                total <= 256 * 1024 * 1024,
                "combined wallpaper surfaces exceed the 256 MiB admission budget"
            );
            let name = self
                .outputs
                .info(&surface.output)
                .and_then(|i| i.name)
                .unwrap_or_default();
            let bg = candidate.for_output(&name);
            groups
                .entry(bg.image.clone())
                .or_default()
                .push((index, width, height, bg.fit));
        }
        // Decode each distinct file once. Only this source and the bounded set
        // of prepared output buffers are live together during admission.
        for (path, targets) in groups {
            // Decode the embedded wallpaper only when an output shows it.
            if path.is_none() && targets.is_empty() {
                continue;
            }
            let source = background::wallpaper_source(path.as_deref(), candidate)?;
            for (index, width, height, fit) in targets {
                prepared[index] = Some(background::render_source(
                    source.as_ref(),
                    fit,
                    candidate.color,
                    width,
                    height,
                )?);
            }
        }
        Ok(prepared)
    }
    fn commit_wallpaper(
        &mut self,
        base: Settings,
        assignments: crate::wallpaper_state::Saved,
        persisted: Option<crate::wallpaper_state::Saved>,
    ) -> Result<()> {
        let candidate = assignments.apply(&base);
        let mut targets = self.wallpaper_targets();
        for bg in std::iter::once(&candidate.background).chain(candidate.outputs.values()) {
            if let Some(path) = &bg.image {
                targets.push(canopa_file::watch::Target::File(path.clone()));
            }
        }
        let baseline = crate::file_watch::retain_snapshot(
            &self
                .wallpaper
                .as_ref()
                .context("wallpaper runtime unavailable")?
                .sources_baseline,
            &targets,
        );
        let prepared = self.prepare_wallpaper(&candidate)?;
        let wallpaper = self
            .wallpaper
            .as_mut()
            .context("wallpaper runtime unavailable")?;
        if let Some(saved) = persisted {
            saved.save(
                wallpaper
                    .path
                    .as_deref()
                    .context("no writable state location is configured")?,
            )?;
            wallpaper.persisted = saved;
        }
        wallpaper.base = base;
        wallpaper.assignments = assignments;
        self.settings = candidate;
        for (surface, image) in self.surfaces.iter_mut().zip(prepared) {
            surface.background = image;
            surface.dirty = true;
        }
        if let Some(observer) = &self.wallpaper.as_ref().unwrap().observer {
            let final_targets = self.wallpaper_targets();
            observer.admitted(
                final_targets.clone(),
                crate::file_watch::retain_snapshot(&baseline, &final_targets),
            );
        }
        self.paint();
        self.conn.flush()?;
        Ok(())
    }
    fn reload_wallpaper(&mut self, reset: bool) -> Result<()> {
        let targets = self.wallpaper_targets();
        let baseline = crate::file_watch::snapshot(&targets);
        let loaded = Settings::load(&self.request, Component::Wallpaper);
        if let Err(error) = loaded {
            if let Some(observer) = self.wallpaper.as_ref().and_then(|w| w.observer.as_ref()) {
                observer.admitted(targets, baseline);
            }
            return Err(error);
        }
        let (base, document) = loaded?;
        let assignments = if reset {
            Default::default()
        } else {
            self.wallpaper
                .as_ref()
                .context("wallpaper runtime unavailable")?
                .assignments
                .clone()
        };
        let sources = self.wallpaper_sources(&document);
        let source_targets = sources
            .iter()
            .cloned()
            .map(canopa_file::watch::Target::File)
            .collect::<Vec<_>>();
        let source_baseline = crate::file_watch::retain_snapshot(&baseline, &source_targets);
        let wallpaper = self
            .wallpaper
            .as_mut()
            .context("wallpaper runtime unavailable")?;
        let previous_sources = std::mem::replace(&mut wallpaper.sources, sources);
        let previous_baseline = std::mem::replace(&mut wallpaper.sources_baseline, source_baseline);
        if let Err(error) = self.commit_wallpaper(base, assignments, reset.then(Default::default)) {
            let wallpaper = self.wallpaper.as_mut().unwrap();
            wallpaper.sources = previous_sources;
            wallpaper.sources_baseline = previous_baseline;
            if let Some(observer) = self.wallpaper.as_ref().and_then(|w| w.observer.as_ref()) {
                observer.admitted(targets, baseline);
            }
            return Err(error);
        }
        if reset {
            self.schedule_slideshow()?;
        }
        Ok(())
    }
    fn schedule_slideshow(&mut self) -> Result<()> {
        let Some(wallpaper) = &mut self.wallpaper else {
            return Ok(());
        };
        if let Some(timer) = wallpaper.timer.take() {
            self.handle.remove(timer);
        }
        wallpaper.slide_cursor = None;
        if let Some(spec) = &wallpaper.assignments.slideshow {
            let timer = self
                .handle
                .insert_source(
                    Timer::from_duration(Duration::from_secs(spec.interval)),
                    |_, _, app: &mut App| {
                        let Some(interval) = app
                            .wallpaper
                            .as_ref()
                            .and_then(|w| w.assignments.slideshow.as_ref())
                            .map(|s| s.interval)
                        else {
                            if let Some(w) = &mut app.wallpaper {
                                w.timer = None;
                            }
                            return TimeoutAction::Drop;
                        };
                        if let Err(error) = app.advance_slideshow() {
                            eprintln!("slideshow image rejected: {error}");
                        }
                        TimeoutAction::ToDuration(Duration::from_secs(interval))
                    },
                )
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            wallpaper.timer = Some(timer);
        }
        Ok(())
    }
    fn advance_slideshow(&mut self) -> Result<()> {
        let wallpaper = self
            .wallpaper
            .as_ref()
            .context("wallpaper runtime unavailable")?;
        let mut assignments = wallpaper.assignments.clone();
        let spec = assignments
            .slideshow
            .clone()
            .context("no slideshow is active")?;
        let images = spec.images()?;
        let current = spec
            .output
            .as_deref()
            .map(|name| self.settings.for_output(name))
            .unwrap_or(&self.settings.background)
            .image
            .as_ref();
        let next = wallpaper.slide_cursor.unwrap_or_else(|| {
            current
                .and_then(|p| images.iter().position(|i| i == p))
                .map(|i| (i + 1) % images.len())
                .unwrap_or(0)
        }) % images.len();
        assignments.set(
            spec.output.as_deref(),
            Background {
                image: Some(images[next].clone()),
                fit: spec.fit,
            },
        )?;
        let base = wallpaper.base.clone();
        self.wallpaper.as_mut().unwrap().slide_cursor = Some((next + 1) % images.len());
        self.commit_wallpaper(base, assignments, None)
    }
    fn command(&mut self, request: ipc::Request) -> Result<ipc::Response> {
        match request {
            ipc::Request::Set {
                image,
                output,
                fit,
                persist,
            } => {
                let wallpaper = self
                    .wallpaper
                    .as_ref()
                    .context("wallpaper runtime unavailable")?;
                let bg = Background {
                    image: Some(image),
                    fit,
                };
                let mut assignments = wallpaper.assignments.clone();
                assignments.set(output.as_deref(), bg.clone())?;
                assignments.slideshow = None;
                let persisted = if persist {
                    let mut saved = wallpaper.persisted.clone();
                    saved.set(output.as_deref(), bg)?;
                    saved.slideshow = None;
                    Some(saved)
                } else {
                    None
                };
                self.commit_wallpaper(wallpaper.base.clone(), assignments, persisted)?;
                self.schedule_slideshow()?;
            }
            ipc::Request::Choose { choices } => {
                let base = self
                    .wallpaper
                    .as_ref()
                    .context("wallpaper runtime unavailable")?
                    .base
                    .clone();
                self.commit_wallpaper(base, choices.live, Some(choices.saved))?;
                self.schedule_slideshow()?;
            }
            ipc::Request::SlideshowStart {
                directory,
                interval,
                output,
                fit,
            } => {
                let spec = crate::wallpaper_state::Slideshow {
                    directory,
                    interval,
                    output,
                    fit,
                };
                ensure!(
                    (10..=86400).contains(&interval),
                    "slideshow interval must be 10..86400 seconds"
                );
                let first = spec.images()?.remove(0);
                let wallpaper = self
                    .wallpaper
                    .as_ref()
                    .context("wallpaper runtime unavailable")?;
                let bg = Background {
                    image: Some(first),
                    fit,
                };
                let mut assignments = wallpaper.assignments.clone();
                assignments.set(spec.output.as_deref(), bg.clone())?;
                assignments.slideshow = Some(spec.clone());
                let mut persisted = wallpaper.persisted.clone();
                persisted.set(spec.output.as_deref(), bg)?;
                persisted.slideshow = Some(spec);
                self.commit_wallpaper(wallpaper.base.clone(), assignments, Some(persisted))?;
                self.schedule_slideshow()?;
            }
            ipc::Request::SlideshowStop {} => {
                let wallpaper = self
                    .wallpaper
                    .as_ref()
                    .context("wallpaper runtime unavailable")?;
                if let Some(spec) = &wallpaper.assignments.slideshow {
                    let mut assignments = wallpaper.assignments.clone();
                    assignments.slideshow = None;
                    let mut persisted = wallpaper.persisted.clone();
                    persisted.set(
                        spec.output.as_deref(),
                        spec.output
                            .as_deref()
                            .map(|o| self.settings.for_output(o))
                            .unwrap_or(&self.settings.background)
                            .clone(),
                    )?;
                    persisted.slideshow = None;
                    self.commit_wallpaper(wallpaper.base.clone(), assignments, Some(persisted))?;
                    self.schedule_slideshow()?;
                }
            }
            ipc::Request::Next {} => self.advance_slideshow()?,
            ipc::Request::Reload {} => self.reload_wallpaper(false)?,
            ipc::Request::Reset {} => self.reload_wallpaper(true)?,
            ipc::Request::Stop {} => self.exit = true,
            ipc::Request::Status {} => {}
        }
        Ok(ipc::Response {
            error: None,
            color: Some([
                self.settings.color.0,
                self.settings.color.1,
                self.settings.color.2,
            ]),
            slideshow: self
                .wallpaper
                .as_ref()
                .and_then(|w| w.assignments.slideshow.clone()),
            choices: self
                .wallpaper
                .as_ref()
                .map(|w| crate::wallpaper_state::Choices {
                    saved: w.persisted.clone(),
                    live: w.assignments.clone(),
                }),
            outputs: self
                .surfaces
                .iter()
                .filter_map(|s| {
                    let info = self.outputs.info(&s.output)?;
                    let name = info.name?;
                    let (x, y) = info.logical_position.unwrap_or_default();
                    let background = self.settings.for_output(&name).clone();
                    Some(ipc::Output {
                        built_in: background.image.is_none()
                            && background::shows_built_in(
                                self.settings.solid_color,
                                &self.settings.appearance,
                            ),
                        name,
                        make: info.make,
                        model: info.model,
                        background,
                        x,
                        y,
                        width: s.width,
                        height: s.height,
                        scale: s.scale.max(1) as u32,
                    })
                })
                .collect(),
        })
    }
    /// Keep the password field in front of the person whatever PAM is doing:
    /// what they type there answers its next question.
    fn offer_field(&mut self) {
        if let Some(ui) = &mut self.ui {
            ui.busy = false;
            ui.hide_input = false;
            ui.controls.clear();
            ui.mask_response();
            let prompt = provisional_prompt(self.question.clone());
            crate::lock_ui::ask(ui, &prompt);
            ui.prompt = Some(prompt);
        }
    }
    /// Start a PAM attempt in the background, unless one is running. The field
    /// and any message stay as they are.
    fn begin_authentication(&mut self) {
        if !self.confirmed || self.leaving || self.authentication.is_some() {
            return;
        }
        if Instant::now() < self.retry_after {
            let _ = self.handle.insert_source(
                Timer::from_deadline(self.retry_after),
                |_, _, app: &mut App| {
                    app.begin_authentication();
                    TimeoutAction::Drop
                },
            );
            return;
        }
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.answered = false;
        if let Some(ui) = &mut self.ui {
            ui.accepts_empty = false;
        }
        self.said = Default::default();
        let generation = self.auth_generation;
        let updates = self.updates.clone();
        let worker = auth::Worker::start(move |event| {
            let _ = updates.send(Update::Authentication { generation, event });
        })
        .and_then(|worker| {
            self.last_input = Instant::now();
            self.limit_authentication()?;
            Ok(worker)
        });
        match worker {
            Ok(worker) => self.authentication = Some(worker),
            Err(error) => {
                eprintln!("authentication worker could not start: {error:#}");
                self.reject(fl!("lock-could-not-start"));
            }
        }
    }
    /// Expire what is on screen some time after the last answer or key: the
    /// attempt, and a response left in the field.
    fn limit_authentication(&mut self) -> Result<()> {
        if let Some(token) = self.auth_timeout.take() {
            self.handle.remove(token);
        }
        let limit = Duration::from_secs(self.settings.auth_timeout);
        let token = self
            .handle
            .insert_source(Timer::from_duration(limit), move |_, _, app: &mut App| {
                let left = limit.saturating_sub(app.last_input.elapsed());
                if !left.is_zero() {
                    return TimeoutAction::ToDuration(left);
                }
                app.auth_timeout = None;
                app.expire_authentication();
                TimeoutAction::Drop
            })
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        self.auth_timeout = Some(token);
        Ok(())
    }
    fn stop_authentication(&mut self) {
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.submit_on_prompt = false;
        self.answered = false;
        if let Some(ui) = &mut self.ui {
            ui.accepts_empty = false;
        }
        if let Some(token) = self.auth_timeout.take() {
            self.handle.remove(token);
        }
        if let Some(worker) = self.authentication.take() {
            // PAM's own delay after a wrong password ends with its worker.
            self.retry_after = worker.started + Duration::from_secs(2);
        }
    }
    /// An attempt outlived its limit. While PAM waits for the person this says
    /// nothing: a new attempt starts with their next key.
    fn expire_authentication(&mut self) {
        let busy = self.ui.as_ref().is_some_and(|ui| ui.busy);
        self.stop_authentication();
        if let Some(ui) = &mut self.ui {
            ui.secret.clear();
        }
        if busy {
            self.reject(fl!("lock-timed-out"));
        } else {
            self.offer_field();
            // Nor does PAM still wait for what it asked, such as a fingerprint.
            if let Some(ui) = self.ui.as_mut().filter(|ui| !ui.failed) {
                ui.message.clear();
            }
        }
        self.redraw();
    }
    /// Say why the response was not accepted, and offer the field again.
    fn reject(&mut self, message: String) {
        self.submit_on_prompt = false;
        self.offer_field();
        if let Some(ui) = &mut self.ui {
            ui.secret.clear();
            ui.failed = true;
            ui.message = message;
        }
    }
    /// Leave this attempt for a fresh one, without calling it a failure.
    fn restart_authentication(&mut self, message: String) {
        self.stop_authentication();
        self.offer_field();
        if let Some(ui) = &mut self.ui {
            ui.secret.clear();
            ui.failed = false;
            ui.message = message;
        }
        self.begin_authentication();
        self.redraw();
    }
    fn authentication_event(&mut self, generation: u64, event: auth::Event) {
        if generation != self.auth_generation || self.authentication.is_none() {
            return;
        }
        match event {
            auth::Event::Prompt { id, text, echo } => {
                let prompt = crate::lock_ui::Prompt { id, text, echo };
                // What was typed before PAM asked was for the question shown then.
                let expected = prompt.text == self.question
                    || prompt.is_password()
                        && provisional_prompt(self.question.clone()).is_password();
                let submit = std::mem::take(&mut self.submit_on_prompt) && !echo && expected;
                if let Some(ui) = &mut self.ui {
                    // The attempt's first question takes over the field and what
                    // was already typed there for it; another starts empty.
                    let offered = ui.prompt.as_ref().is_some_and(|p| p.id == PROVISIONAL);
                    let keep = submit || offered && expected && !echo;
                    ui.busy = false;
                    if keep && !submit {
                        ui.carry_reveal(prompt.id);
                    } else {
                        ui.mask_response();
                    }
                    if !keep {
                        ui.secret.clear();
                    }
                    ui.hide_input = false;
                    ui.controls.clear();
                    crate::lock_ui::ask(ui, &prompt);
                    ui.prompt = Some(prompt.clone());
                }
                if !echo && !self.answered {
                    self.question = prompt.text;
                }
                if submit {
                    self.submit_authentication();
                }
            }
            auth::Event::PasswordExpired { id } => {
                if let Some(ui) = &mut self.ui {
                    crate::lock_ui::password_expired(ui, id);
                }
            }
            auth::Event::Message { text, error } => {
                let text = self.said.say(text);
                // A fresh attempt's instructions do not hide why the last one failed.
                if let Some(ui) = &mut self.ui
                    && (self.answered || !ui.failed)
                {
                    ui.message = text;
                    ui.failed = error;
                }
            }
            auth::Event::Complete { accepted: false } => {
                let submitted = self.answered || self.submit_on_prompt;
                let refused = self.authentication.as_ref().unwrap().started.elapsed()
                    < Duration::from_secs(1);
                self.stop_authentication();
                if submitted {
                    let password = self
                        .ui
                        .as_ref()
                        .and_then(|ui| ui.authentication_panel.as_ref())
                        .is_none_or(|panel| panel.question.is_none());
                    let reason = self.said.refusal(password, crate::lock_ui::refused());
                    self.reject(reason);
                    self.begin_authentication();
                } else {
                    // Nobody tried: a fingerprint reader gave up waiting, for
                    // example. The next key starts over; only a module that
                    // refused at once (a locked account) has something to say.
                    self.offer_field();
                    // What was typed meanwhile stays, though not for ever.
                    if self.limit_authentication().is_err()
                        && let Some(ui) = &mut self.ui
                    {
                        ui.secret.clear();
                    }
                    if let Some(ui) = self.ui.as_mut().filter(|ui| !ui.failed && !refused) {
                        ui.message.clear();
                    }
                }
            }
            auth::Event::Complete { accepted: true } if self.confirmed => {
                self.stop_authentication();
                self.leaving = true;
                let delay = self.ui.as_mut().map_or(Duration::ZERO, |ui| {
                    // The default action shows the answer while the view gives way.
                    ui.busy = true;
                    ui.prompt = None;
                    ui.failed = false;
                    ui.message.clear();
                    ui.motion().leave()
                });
                let timer = (!delay.is_zero()).then(|| {
                    self.handle
                        .insert_source(Timer::from_duration(delay), |_, _, app: &mut App| {
                            app.unlock();
                            TimeoutAction::Drop
                        })
                });
                if !matches!(timer, Some(Ok(_))) {
                    self.unlock();
                }
            }
            auth::Event::Complete { .. } => {}
        }
        self.redraw();
    }
    /// Only an accepted PAM transaction reaches this.
    fn unlock(&mut self) {
        if let Some(session) = &self.session {
            session.unlock();
        }
        match self.conn.roundtrip() {
            Ok(_) => {
                if let Some(tracker) = &self.logind {
                    tracker.set_locked(false);
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
        self.exit = true;
    }
    fn control(&mut self, id: usize) {
        if self.leaving {
            return;
        }
        self.wake();
        if id == canopa_session_ui::input::LAYOUT_CONTROL {
            self.input.cycle();
            if let Some(ui) = &mut self.ui {
                ui.layout = self.input.label();
            }
        } else if id == canopa_session_ui::input::REVEAL_CONTROL {
            // The display in use may be gone, and the only other one is meant.
            let surface = match (&self.active, self.surfaces.as_slice()) {
                (None, [only]) => Some(&only.presentation_key),
                (active, _) => active.as_ref(),
            };
            if let (Some(ui), Some(surface)) = (&mut self.ui, surface) {
                ui.toggle_reveal_on(surface);
            }
        } else if self.confirmed
            && self
                .ui
                .as_ref()
                .is_some_and(|ui| ui.controls.iter().any(|control| control.id == id))
        {
            match id {
                UNLOCK | CHANGE_PASSWORD => self.submit_authentication(),
                STEP_BACK => self.restart_authentication(String::new()),
                CANCEL_CHANGE => self.restart_authentication(fl!("lock-cancelled")),
                _ => return,
            }
        }
        self.redraw();
    }
    fn submit_authentication(&mut self) {
        let ui = self.ui.as_mut().unwrap();
        // An empty field is not an attempt at the password. A later question
        // can expect Enter alone.
        let blank = !self.answered
            && !ui.hide_input
            && ui.secret.is_empty()
            && ui.prompt.as_ref().is_some_and(|prompt| !prompt.echo);
        if blank {
            self.begin_authentication();
            return;
        }
        let Some(prompt) = ui.prompt.take() else {
            return;
        };
        self.last_input = Instant::now();
        if prompt.id == PROVISIONAL {
            // PAM has not asked yet: the response answers its first question.
            // Until then what it says, such as to touch a reader, stays.
            ui.busy = true;
            crate::lock_ui::forget_attempt(ui);
            self.submit_on_prompt = true;
            self.begin_authentication();
            return;
        }
        if std::mem::take(&mut ui.hide_input)
            && let Some(panel) = &mut ui.authentication_panel
        {
            // What PAM works on now, rather than a password it checks.
            panel.question = Some(fl!("lock-password-change-required"));
        }
        ui.controls.clear();
        // Until PAM answers, the field shows that the response is being checked.
        ui.busy = true;
        ui.failed = false;
        ui.message.clear();
        let answer = std::mem::take(&mut ui.secret);
        // The field keeps as many meaningless masked characters while PAM
        // checks, so the response does not seem to vanish.
        ui.secret
            .push(&"x".repeat(answer.text().chars().count().min(64)));
        self.answered = true;
        ui.accepts_empty = true;
        self.said.answered();
        let sent = self
            .authentication
            .as_mut()
            .is_some_and(|worker| worker.respond(prompt.id, answer).is_ok());
        if !sent {
            self.stop_authentication();
            self.reject(fl!("lock-could-not-start"));
            self.begin_authentication();
        }
    }
    /// Escape empties the field, then steps back: from a later question or a
    /// slow check to the password, and from the password to the resting view.
    fn step_back(&mut self) {
        let ui = self.ui.as_mut().unwrap();
        if ui.hide_input {
            self.restart_authentication(fl!("lock-cancelled"));
        } else if ui.busy || self.answered {
            self.restart_authentication(String::new());
        } else if !ui.secret.is_empty() {
            ui.secret.clear();
        } else {
            ui.failed = false;
            ui.message.clear();
            if self.settings.rest_after > 0 {
                crate::lock_ui::rest(ui, self.settings.rests());
            }
        }
    }
    fn key(&mut self, mut event: KeyEvent) {
        let (symbol, text) = self
            .input
            .translate(event.raw_code, event.keysym, event.utf8.take());
        event.keysym = symbol;
        if !self.confirmed || self.leaving || self.ui.is_none() {
            return;
        }
        // Waking takes the key that woke it as typing, except one that would
        // act on the hidden form, and Space, which people press to wake.
        if self.wake()
            && matches!(
                event.keysym,
                Keysym::Return
                    | Keysym::KP_Enter
                    | Keysym::Escape
                    | Keysym::space
                    | Keysym::Tab
                    | Keysym::ISO_Left_Tab
                    | Keysym::F6
            )
        {
            return;
        }
        if event.keysym == Keysym::F6 {
            let ui = self.ui.as_mut().unwrap();
            if !ui.layout_ready() {
                return;
            }
            self.input.cycle();
            ui.layout = self.input.label();
            ui.can_select_layout = self.input.can_select();
            self.redraw();
            return;
        }
        match self.ui.as_mut().unwrap().focus_key(event.keysym) {
            FocusKey::Moved => {
                self.redraw();
                return;
            }
            FocusKey::Press(id) => {
                self.control(id);
                return;
            }
            FocusKey::Other => {}
        }
        if event.keysym == Keysym::Escape {
            self.step_back();
        } else if matches!(event.keysym, Keysym::Return | Keysym::KP_Enter) {
            self.submit_authentication();
        } else if self
            .ui
            .as_ref()
            .is_some_and(|ui| ui.prompt.is_some() && !ui.hide_input)
        {
            self.last_input = Instant::now();
            let ui = self.ui.as_mut().unwrap();
            if let Some(edit) = self.input.edit(event.keysym, ui.mirrored()) {
                ui.secret.edit(edit);
            } else {
                ui.secret.push(&text);
                if !text.is_empty() {
                    crate::lock_ui::forget_attempt(ui);
                }
            }
        }
        self.redraw();
    }
}
impl App {
    /// The display in use. A response shown on another one is masked, as it
    /// would otherwise be typed in view of a screen nobody looks at.
    fn activate(&mut self, surface: String) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| *active != surface)
            && let Some(ui) = self.ui.as_mut()
            && ui.revealed()
        {
            ui.mask_response();
            self.active = Some(surface);
            self.redraw();
            return;
        }
        self.active = Some(surface);
    }
    /// Leave nothing of what was typed while the computer sleeps: neither on
    /// screen, as the last frame is the first one shown when it wakes, nor in an
    /// attempt that could go on then.
    fn prepare_for_sleep(&mut self) {
        let pending = |ui: &LockUi| ui.busy || ui.hide_input;
        if !self.leaving && (self.answered || self.ui.as_ref().is_some_and(pending)) {
            // The first key after waking starts another.
            self.stop_authentication();
            self.offer_field();
            if let Some(ui) = &mut self.ui {
                ui.failed = false;
                ui.message.clear();
            }
        }
        let Some(ui) = self.ui.as_mut().filter(|_| !self.leaving) else {
            return;
        };
        ui.mask_response();
        ui.secret.clear();
        if self.settings.rest_after > 0 {
            crate::lock_ui::rest(ui, self.settings.rests());
            // There is one frame left to show it.
            ui.motion().settle_rest(ui.resting);
        }
        self.redraw();
        self.paint();
        let _ = self.conn.roundtrip();
    }
    /// Show the form of a resting lock screen. Returns whether it was resting.
    /// Any input also postpones the next rest, and starts PAM again when the
    /// last attempt ended while nobody was there.
    fn wake(&mut self) -> bool {
        self.begin_authentication();
        let Some(ui) = self.ui.as_mut() else {
            return false;
        };
        let was_resting = std::mem::replace(&mut ui.resting, false);
        if let Some(timer) = self.rest_timer.take() {
            self.handle.remove(timer);
        }
        // A lock screen that never rests still masks a forgotten password.
        let rests = self.settings.rest_after > 0;
        let rest_after = if rests {
            Duration::from_secs(self.settings.rest_after)
        } else {
            REVEALED_FOR
        };
        self.rest_timer = self
            .handle
            .insert_source(
                Timer::from_duration(rest_after),
                move |_, _, app: &mut App| {
                    let Some(ui) = app.ui.as_mut() else {
                        return TimeoutAction::Drop;
                    };
                    // Nobody is reading what they typed any more.
                    if ui.revealed() {
                        ui.mask_response();
                        app.redraw();
                        return TimeoutAction::ToDuration(rest_after);
                    }
                    if !rests {
                        app.rest_timer = None;
                        return TimeoutAction::Drop;
                    }
                    // Never rest over typing, a check in progress or a later question.
                    if !ui.secret.is_empty() || ui.busy || ui.hide_input || app.answered {
                        return TimeoutAction::ToDuration(rest_after);
                    }
                    crate::lock_ui::rest(ui, app.settings.rests());
                    app.rest_timer = None;
                    app.redraw();
                    TimeoutAction::Drop
                },
            )
            .ok();
        if was_resting {
            self.redraw();
        }
        was_resting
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
        if let Some(s) = self
            .surfaces
            .iter_mut()
            .find(|s| s.role.surface() == surface)
        {
            s.scale = factor.max(1);
            s.dirty = true;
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
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.wallpaper.is_some() {
            return self.step_fade(surface);
        }
        if let Some(record) = self
            .surfaces
            .iter_mut()
            .find(|record| record.role.surface() == surface)
            && let Some(ui) = &self.ui
        {
            record.dirty |= ui.frame_ready(&record.presentation_key);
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
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_output(output);
    }
    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.output == output) {
            s.dirty = true;
        }
    }
    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(ui) = &mut self.ui {
            for record in self.surfaces.iter().filter(|s| s.output == output) {
                ui.retire_presentation(&record.presentation_key);
                if self.active.as_ref() == Some(&record.presentation_key) {
                    ui.mask_response();
                    self.active = None;
                }
            }
        }
        self.surfaces.retain(|s| s.output != output);
    }
}
impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces
            .retain(|s| s.role.surface() != layer.wl_surface());
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(s) = self
            .surfaces
            .iter_mut()
            .find(|s| s.role.surface() == layer.wl_surface())
        {
            (s.width, s.height) = configure.new_size;
            s.dirty = true;
        }
    }
}
impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.confirmed = true;
        if let Some(tracker) = &self.logind {
            tracker.set_locked(true);
        }
        self.begin_authentication();
        self.widgets = start_widgets(&self.settings, self.updates.clone());
        if let Some(fd) = self.ready.take() {
            let mut file = std::fs::File::from(fd);
            if file.write_all(b"1").is_err() {
                eprintln!("could not publish lock readiness");
            }
        }
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        // The compositor owns this terminal event. It may revoke a previously
        // acquired lock after an alternative secure authentication mechanism.
        if self.confirmed {
            if let Some(session) = &self.session {
                session.unlock();
            }
            if self.conn.roundtrip().is_ok()
                && let Some(tracker) = &self.logind
            {
                tracker.set_locked(false);
            }
        } else {
            self.error = Some(crate::logind::Refused.into());
        }
        self.exit = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        if let Some(s) = self
            .surfaces
            .iter_mut()
            .find(|s| s.role.surface() == surface.wl_surface())
        {
            (s.width, s.height) = configure.new_size;
            s.dirty = true;
        }
    }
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
        capability: Capability,
    ) {
        if self.ui.is_some()
            && capability == Capability::Keyboard
            && !self.keyboards.iter().any(|(s, _)| s == &seat)
        {
            match self.seats.get_keyboard(qh, &seat, None) {
                Ok(keyboard) => self.keyboards.push((seat.clone(), keyboard)),
                Err(error) => eprintln!("keyboard unavailable: {error}"),
            }
        }
        if self.ui.is_some()
            && capability == Capability::Pointer
            && !self.pointers.iter().any(|(s, _)| s == &seat)
            && let Ok(pointer) = self.seats.get_pointer_with_theme(
                qh,
                &seat,
                self.shm.wl_shm(),
                self.compositor.create_surface(qh),
                ThemeSpec::default(),
            )
        {
            self.pointers.push((seat.clone(), pointer));
        }
        if self.ui.is_some()
            && capability == Capability::Touch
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
            self.remove_keyboard(&seat);
        }
        if capability == Capability::Touch {
            self.touch.remove(&seat);
        }
        if capability == Capability::Pointer {
            self.redraw();
            if let Some(ui) = &self.ui {
                ui.cancel_interactions();
            }
            self.remove_pointer(&seat);
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        if let Some(ui) = &self.ui {
            ui.cancel_interactions();
        }
        self.redraw();
        self.remove_keyboard(&seat);
        self.remove_pointer(&seat);
        self.touch.remove(&seat);
    }
}
impl App {
    fn remove_pointer(&mut self, seat: &wl_seat::WlSeat) {
        self.pointers.retain(|(s, p)| {
            if s == seat {
                p.pointer().release();
                false
            } else {
                true
            }
        });
    }
    fn remove_keyboard(&mut self, seat: &wl_seat::WlSeat) {
        self.layouts.retain(|(keyboard, _)| {
            !self
                .keyboards
                .iter()
                .any(|(s, k)| s == seat && k == keyboard)
        });
        self.keyboards.retain(|(s, k)| {
            if s == seat {
                k.release();
                false
            } else {
                true
            }
        });
        if let Some(ui) = &mut self.ui {
            ui.secret.clear();
        }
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
        if let Some(record) = self.surfaces.iter().find(|s| s.role.surface() == surface) {
            self.activate(record.presentation_key.clone());
        }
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
        if let Some(ui) = &mut self.ui {
            ui.caps = modifiers.caps_lock;
            ui.layout = self.input.label();
            ui.can_select_layout = self.input.can_select();
            self.redraw();
        }
    }
    fn update_keymap(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        keymap: smithay_client_toolkit::seat::keyboard::Keymap<'_>,
    ) {
        self.input.keymap(keymap.as_string());
        if let Some(ui) = &mut self.ui {
            ui.layout = self.input.label();
            ui.can_select_layout = self.input.can_select();
        }

        use xkbcommon::xkb;
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        if let Some(keymap) = xkb::Keymap::new_from_string(
            &context,
            keymap.as_string(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        ) {
            let names = (0..keymap.num_layouts())
                .map(|i| keymap.layout_get_name(i).to_owned())
                .collect();
            self.layouts.retain(|(k, _)| k != keyboard);
            self.layouts.push((keyboard.clone(), names));
        }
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
            if let Some((_, p)) = self.pointers.iter().find(|(_, p)| p.pointer() == pointer) {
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
    ) -> Cursor {
        let mut shown = Cursor::Default;
        if !self.confirmed || self.leaving {
            return shown;
        }
        let Some(record) = self.surfaces.iter().find(|s| s.role.surface() == surface) else {
            return shown;
        };
        let presentation_key = record.presentation_key.clone();
        let inputs = inputs(record.scale as f32);
        if inputs.iter().any(|input| matches!(input, Pointer::Press)) {
            self.activate(presentation_key.clone());
        }
        // A press or scroll wakes a resting lock screen without reaching the
        // form under it.
        if inputs
            .iter()
            .any(|input| matches!(input, Pointer::Press | Pointer::Scroll { .. }))
            && self.wake()
        {
            return shown;
        }
        // Nor does the pointer point at what a resting lock screen hides.
        let inputs = if self.ui.as_ref().is_some_and(|ui| ui.resting) {
            vec![Pointer::Leave]
        } else {
            inputs
        };
        for input in inputs {
            let Some(ui) = &mut self.ui else {
                break;
            };
            let interaction = ui.pointer(&self.settings, &presentation_key, input);
            shown = interaction.cursor;
            if let Some((anchor, cursor)) = interaction.selection {
                ui.secret.set_selection(anchor, cursor);
                ui.set_focus(None);
            }
            for id in interaction.controls {
                self.control(id);
            }
            if interaction.selection.is_some() {
                self.redraw();
            } else if interaction.redraw
                && let Some(record) = self
                    .surfaces
                    .iter_mut()
                    .find(|r| r.presentation_key == presentation_key)
            {
                record.dirty = true;
            }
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
/// Show an image on an output's surface. The compositor keeps the buffer's
/// memory until it no longer needs it; this process keeps nothing.
fn submit(
    image: &image::RgbImage,
    record: &mut DisplaySurface,
    shm: &Shm,
    qh: &QueueHandle<App>,
) -> Result<()> {
    let (width, height) = image.dimensions();
    let mut pool = RawPool::new(background::dimensions(width, height)?, shm)?;
    fade::write(image, pool.mmap(), 255);
    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        width as i32 * 4,
        wl_shm::Format::Xrgb8888,
        (),
        qh,
    );
    let surface = record.role.surface();
    surface.set_buffer_scale(record.scale);
    surface.attach(Some(&buffer), 0, 0);
    surface.damage_buffer(0, 0, width as i32, height as i32);
    surface.commit();
    buffer.destroy();
    record.shown = Some((width, height));
    Ok(())
}
/// Decoding and resampling can leave large free allocator arenas. An idle daemon
/// has no reason to retain that scratch memory for the next image.
fn trim() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim has no preconditions.
    unsafe {
        libc::malloc_trim(0);
    }
}
smithay_client_toolkit::delegate_compositor!(App);
smithay_client_toolkit::delegate_subcompositor!(App);
smithay_client_toolkit::delegate_output!(App);
smithay_client_toolkit::delegate_seat!(App);
smithay_client_toolkit::delegate_keyboard!(App);
smithay_client_toolkit::delegate_layer!(App);
smithay_client_toolkit::delegate_session_lock!(App);
smithay_client_toolkit::delegate_shm!(App);
smithay_client_toolkit::delegate_registry!(App);
wayland_client::delegate_noop!(App:ignore wl_buffer::WlBuffer);

/// An output's wallpaper behind the lock screen. An unreadable picture must
/// never prevent locking: the theme background stands in for it.
fn lock_background(
    settings: &Settings,
    name: &str,
    width: u32,
    height: u32,
) -> Option<canopa_session_ui::presentation::Background> {
    let prepare = |settings: &Settings| {
        LockUi::wallpaper(settings, name, width, height).and_then(|wallpaper| {
            canopa_session_ui::presentation::Background::for_lock(wallpaper, settings)
        })
    };
    prepare(settings)
        .or_else(|error| {
            eprintln!("lock wallpaper unavailable; using the theme background: {error}");
            let mut settings = settings.clone();
            settings.background.image = None;
            settings.outputs.clear();
            prepare(&settings)
        })
        .ok()
}

type WidgetRuntime = canopa_session_ui::widgets::Runtime;
fn start_widgets(settings: &Settings, updates: channel::Sender<Update>) -> Option<WidgetRuntime> {
    canopa_session_ui::widgets::start(settings, move |event| {
        use canopa_session_ui::widgets::Update as Widget;
        updates
            .send(match event {
                Widget::Battery(v) => Update::Battery(v),
                Widget::Media(v) => Update::Media(v),
                Widget::Notifications(v) => Update::Notifications(v),
                Widget::Custom { name, text } => Update::Custom { name, text },
            })
            .is_ok()
    })
}

smithay_client_toolkit::delegate_pointer!(App);
