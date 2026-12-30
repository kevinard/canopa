//! Fullscreen xdg-shell client. The kiosk compositor, not this UI, owns DRM/VTs.
use crate::{
    accounts, avatars,
    config::Config,
    controller::{Controller, Phase, Switch},
    protocol::{self, Command},
};
use anyhow::{Result, bail};
use calloop::{
    EventLoop, LoopHandle,
    channel::{self, Event},
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use canopa_session_ui::{
    background,
    presentation::{Cursor, Pointer},
    repeat::Repeat,
    touch::Touch,
    view::FocusKey,
    widgets,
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
enum Update {
    Power(crate::power::Update),
    Catalog(Vec<crate::config::Session>, bool),
    Accounts(Vec<accounts::Account>),
    Avatar(u64, Option<std::sync::Arc<image::RgbaImage>>),
    /// The picture of a listed account, `None` when it has none.
    Picture(u64, Option<std::sync::Arc<image::RgbaImage>>),
    Auth(protocol::Event),
    Widget(widgets::Update),
}
struct App {
    accessibility: Option<canopa_session_ui::accessibility::Accessibility>,
    preference_path: Option<PathBuf>,
    input: canopa_session_ui::input::Keyboard,
    handle: LoopHandle<'static, App>,
    compositor: CompositorState,
    layout_names: Vec<String>,
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    graphics: canopa_session_ui::presentation::Graphics,
    window: Window,
    controller: Controller,
    config: Config,
    worker: protocol::Worker,
    _widgets: Option<widgets::Runtime>,
    _accounts: Option<accounts::Worker>,
    catalog: crate::catalog::Worker,
    power: Option<crate::power::Worker>,
    avatars: Option<avatars::Worker>,
    avatar_key: Option<(String, Vec<PathBuf>)>,
    avatar_generation: u64,
    /// Loads the pictures of the listed accounts, one at a time.
    pictures: Option<avatars::Worker>,
    picture_request: Option<(u64, String)>,
    keyboards: Vec<(wl_seat::WlSeat, wl_keyboard::WlKeyboard)>,
    pointers: Vec<(wl_seat::WlSeat, ThemedPointer)>,
    touch: Touch,
    repeat: Repeat,
    cursor_cache: canopa_session_ui::presentation::CursorCache,
    /// A timer waits to clear a response nobody finished.
    forgetting: bool,
    /// A timer waits for the check to be a slow one.
    following: bool,
    width: u32,
    height: u32,
    scale: i32,
    configured: bool,
    dirty: bool,
    exit: bool,
    error: bool,
    /// Frame callbacks seen since the session was accepted; see `hand_off`.
    handoff: Option<u8>,
    output_name: String,
    background: Option<canopa_session_ui::presentation::Background>,
    ready_socket: Option<PathBuf>,
}
pub fn run(config: Config, socket: PathBuf, ready_socket: Option<PathBuf>) -> Result<()> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<App>(&conn)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = XdgShell::bind(&globals, &qh)?;
    let window = shell.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_app_id("org.canopa.Greeter");
    window.set_title(fl!("greeter-title"));
    window.set_fullscreen(None);
    window.commit();
    let (sender, receiver) = channel::channel();
    let auth_sender = sender.clone();
    let worker = protocol::Worker::start(socket, config.view.auth_timeout, move |event| {
        let _ = auth_sender.send(Update::Auth(event));
    });
    let account_sender = sender.clone();
    let account_worker = config.discover_users.then(|| {
        accounts::Worker::start(
            config.user_source,
            config.nss.clone(),
            config.avatars_enabled(),
            move |users| {
                let _ = account_sender.send(Update::Accounts(users));
            },
        )
    });
    let avatar_sender = sender.clone();
    let avatars = config.avatars_enabled().then(|| {
        avatars::Worker::start(move |generation, image| {
            let _ = avatar_sender.send(Update::Avatar(generation, image));
        })
    });
    let picture_sender = sender.clone();
    let pictures = config.avatars_enabled().then(|| {
        avatars::Worker::start(move |generation, image| {
            let _ = picture_sender.send(Update::Picture(generation, image));
        })
    });
    let catalog_sender = sender.clone();
    let catalog = crate::catalog::Worker::start(config.clone(), move |sessions, invalidate| {
        let _ = catalog_sender.send(Update::Catalog(sessions, invalidate));
    });
    let power_sender = sender.clone();
    let power = config.power_controls.then(|| {
        crate::power::Worker::start(move |update| {
            let _ = power_sender.send(Update::Power(update));
        })
    });
    let observers = widgets::start(&config.view, move |event| {
        sender.send(Update::Widget(event)).is_ok()
    });
    let mut controller = Controller::new(&config)?;
    controller.ui.motion().enable();
    let preference_path = config
        .remember_selection
        .then(crate::preferences::Preferences::path)
        .flatten();
    if let Some(path) = &preference_path {
        match crate::preferences::Preferences::load(path) {
            Ok(preferences) => controller.apply_preferences(&config, preferences),
            Err(error) => {
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_none_or(|e| e.kind() != std::io::ErrorKind::NotFound)
                {
                    eprintln!("greeter: saved selection unavailable; using configured defaults");
                }
            }
        }
    }
    let shm = Shm::bind(&globals, &qh)?;
    let graphics = canopa_session_ui::presentation::Graphics::new(
        &conn,
        &qh,
        &event_loop.handle(),
        |app: &mut App| app.repaint(),
    )?;
    let mut app = App {
        accessibility: None,
        preference_path,
        input: Default::default(),
        handle: event_loop.handle(),
        compositor,
        layout_names: Vec::new(),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        shm,
        graphics,
        window,
        controller,
        config,
        worker,
        _widgets: observers,
        _accounts: account_worker,
        catalog,
        power,
        avatars,
        avatar_key: None,
        avatar_generation: 0,
        pictures,
        picture_request: None,
        keyboards: Vec::new(),
        pointers: Vec::new(),

        touch: Touch::default(),
        repeat: Repeat::default(),
        cursor_cache: Default::default(),
        forgetting: false,
        following: false,
        width: 1280,
        height: 800,
        scale: 1,
        configured: false,
        dirty: true,
        exit: false,
        error: false,
        handoff: None,
        output_name: String::new(),
        background: None,
        ready_socket,
    };
    // A remembered user opens straight onto their password; the worker sends
    // this after resetting greetd, so it follows the startup cancellation.
    let command = app.controller.start_remembered();
    app.send(command);
    app.controller.refresh(&app.config);
    let (a11y_sender, a11y_receiver) = channel::channel();
    app.accessibility = Some(canopa_session_ui::accessibility::Accessibility::new(
        &fl!("greeter-title"),
        move |request| {
            let _ = a11y_sender.send(request);
        },
    ));
    event_loop
        .handle()
        .insert_source(a11y_receiver, |event, _, app| {
            if let Event::Msg(request) = event {
                app.accessible(request);
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

    event_loop
        .handle()
        .insert_source(receiver, |event, _, app| {
            if let Event::Msg(event) = event {
                match event {
                    Update::Power(crate::power::Update::Capabilities(capabilities)) => {
                        app.controller.power_capabilities = capabilities
                    }
                    Update::Power(crate::power::Update::Finished(success)) => {
                        let command = app.controller.power_finished(success);
                        app.send(command);
                    }
                    Update::Catalog(sessions, invalidate) => {
                        let command = app.controller.apply_sessions(sessions.clone());
                        app.config.sessions = sessions;
                        app.send(command);
                        if invalidate {
                            if let Some(avatars) = &app.avatars {
                                avatars.invalidate();
                            }
                            app.avatar_key = None;
                            if let Some(pictures) = &app.pictures {
                                pictures.invalidate();
                            }
                            app.picture_request = None;
                            app.controller.pictures.clear();
                        }
                    }
                    Update::Accounts(users) => {
                        app.picture_request = None;
                        app.controller.apply_accounts(&app.config, users);
                        let command = app.controller.start_remembered();
                        app.send(command);
                    }
                    Update::Avatar(generation, image) => {
                        if generation != app.avatar_generation {
                            return;
                        }
                        app.controller.ui.set_user_avatar(image);
                    }
                    Update::Picture(generation, image) => {
                        if let Some((_, username)) = app
                            .picture_request
                            .take_if(|(requested, _)| *requested == generation)
                        {
                            app.controller.pictures.insert(username, image);
                        }
                    }
                    Update::Auth(event) => {
                        let command = app.controller.event(event, &app.config);
                        app.send(command);
                        if app.controller.phase == Phase::Done {
                            if let Some(path) = &app.preference_path
                                && app.controller.preferences.save(path).is_err()
                            {
                                eprintln!("greeter: could not save the successful login selection");
                            }
                            app.leave();
                        }
                        if app.controller.phase == Phase::Fatal {
                            app.error = true;
                            app.exit = true;
                        }
                    }
                    Update::Widget(widgets::Update::Battery(v)) => {
                        if app.controller.ui.battery.as_ref() == Some(&v) {
                            return;
                        }
                        app.controller.ui.battery = Some(v)
                    }
                    Update::Widget(
                        widgets::Update::Media(_) | widgets::Update::Notifications(_),
                    ) => {}
                    Update::Widget(widgets::Update::Custom { name, text }) => {
                        if app.controller.ui.custom.get(&name) == text.as_ref() {
                            return;
                        }
                        if let Some(text) = text {
                            app.controller.ui.custom.insert(name, text);
                        } else {
                            app.controller.ui.custom.remove(&name);
                        }
                    }
                }
                app.redraw();
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    event_loop
        .handle()
        .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
            if app.controller.ui.tick(&app.config.view) {
                app.dirty = true;
            }
            TimeoutAction::ToDuration(Duration::from_secs(
                if app.config.view.minute_resolution() {
                    60 - chrono::Local::now().timestamp().rem_euclid(60) as u64
                } else {
                    1
                },
            ))
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    WaylandSource::new(conn.clone(), queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    while !app.exit {
        event_loop.dispatch(None, &mut app)?;
        if !app.exit {
            app.paint()?;
        }
        conn.flush()?;
    }
    if app.error || app.controller.phase != Phase::Done {
        bail!("greeter ended without an authenticated session handoff");
    }
    Ok(())
}
/// Upper bound on waiting for the neutral frame before exiting anyway.
const HANDOFF_TIMEOUT: Duration = Duration::from_millis(500);
impl App {
    /// The session was accepted: the login screen fades to the plain colour the
    /// desktop starts on.
    fn leave(&mut self) {
        if self.controller.ui.motion().leaving() {
            return;
        }
        let fade = self.controller.ui.motion().leave();
        if fade.is_zero()
            || self
                .handle
                .insert_source(Timer::from_duration(fade), |_, _, app| {
                    app.hand_off();
                    TimeoutAction::Drop
                })
                .is_err()
        {
            self.hand_off();
        }
    }
    /// greetd starts the desktop once the greeter exits. First replace the
    /// login screen with its plain background colour, which the compositor fills
    /// other outputs with and may leave on screen until the desktop's first
    /// frame, so no account name or avatar stays visible during the switch.
    fn hand_off(&mut self) {
        if self.handoff.is_some() {
            return;
        }
        self.handoff = Some(0);
        self.controller.ui.blank = true;
        // `paint` rebuilds it as the plain colour.
        self.background = None;
        self.redraw();
        if !self.configured
            || self
                .handle
                .insert_source(Timer::from_duration(HANDOFF_TIMEOUT), |_, _, app| {
                    app.exit = true;
                    TimeoutAction::Drop
                })
                .is_err()
        {
            self.exit = true;
        }
    }
    /// Renderer wakeups (animations, timed redraws, retries) repaint the
    /// retained widgets without invalidating the presentation model.
    fn repaint(&mut self) {
        self.dirty = true;
    }
    fn redraw(&mut self) {
        self.controller.ui.changed();
        self.dirty = true;
        // A check that takes long gets a Cancel button.
        if let Some(at) = self.controller.ui.follow_check()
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

    fn accessible(&mut self, request: canopa_session_ui::accessibility::Request) {
        if let Some(a) = &mut self.accessibility {
            a.update(
                &fl!("greeter-title"),
                &self.controller.ui,
                &self.config.view,
                true,
            );
        }
        use canopa_session_ui::accessibility::{Operation, select};
        if !self
            .accessibility
            .as_ref()
            .is_some_and(|a| a.accepts(&request))
        {
            return;
        }
        match request.operation {
            Operation::Control(id) => self.action(id),
            Operation::Submit if self.controller.choosing() => {
                let command = self.controller.confirm_choice();
                self.send(command);
            }
            Operation::Cancel if self.controller.choosing() => {
                let command = self.controller.close_chooser();
                self.send(command);
            }
            Operation::Submit => {
                let cmd = self.controller.submit();
                self.send(cmd);
            }
            Operation::Cancel if self.controller.power_menu != crate::power::Menu::Closed => {
                self.leave_power();
            }
            Operation::Cancel => {
                let cmd = self.controller.escape();
                self.send(cmd);
            }
            Operation::Replace(secret) => {
                if !self.controller.choosing() && self.controller.editable() {
                    self.controller.clear_input();
                    self.controller.input(secret.text());
                }
            }
            Operation::Select {
                anchor,
                focus,
                echo,
            } => {
                if !self.controller.choosing() && self.controller.editable() {
                    select(&mut self.controller.ui.secret, anchor, focus, echo);
                }
            }
        }
        self.redraw();
    }

    fn send(&mut self, command: Option<Command>) {
        if let Some(command) = command
            && self.worker.send(command).is_err()
        {
            self.error = true;
            self.exit = true;
        }
        if let Some(at) = self.controller.held_until() {
            // A stale timer finds nothing held, or releases it on time.
            let _ = self
                .handle
                .insert_source(Timer::from_deadline(at), |_, _, app| {
                    let command = app.controller.release();
                    app.send(command);
                    app.redraw();
                    TimeoutAction::Drop
                });
        }
    }
    fn action(&mut self, id: usize) {
        if id == canopa_session_ui::input::REVEAL_CONTROL {
            self.controller.reveal();
            self.redraw();
            return;
        }
        if self.controller.choosing() && id != canopa_session_ui::input::LAYOUT_CONTROL {
            let command = self.controller.chooser_action(id);
            self.send(command);
            self.redraw();
            return;
        }
        // F10 does what the control it stands for can do now.
        let offered = |control: &canopa_session_ui::view::Control| control.id == 20;
        if id == 20
            && (self.controller.ui.checking() || !self.controller.ui.controls.iter().any(offered))
        {
            return;
        }
        if id == 20
            && self.config.power_controls
            && matches!(self.controller.phase, Phase::Waiting | Phase::Prompt)
        {
            let command = self.controller.power_from_prompt();
            self.send(command);
            self.redraw();
            return;
        }
        if (20..=26).contains(&id) && self.config.power_controls {
            if let Some(action) = self.controller.power_action(id)
                && !self
                    .power
                    .as_ref()
                    .is_some_and(|worker| worker.request(action))
            {
                self.controller.power_finished(false);
            }
            let command = self.controller.resume();
            self.send(command);
            self.redraw();
            return;
        }

        if id == canopa_session_ui::input::LAYOUT_CONTROL {
            if self.controller.ui.layout_ready() {
                self.input.cycle();
            }
            self.redraw();
            return;
        }
        let command = match id {
            1 => {
                if self.controller.phase == Phase::User {
                    self.controller
                        .open_chooser(crate::controller::Choice::Account);
                    None
                } else {
                    self.controller.switch_to(Switch::List)
                }
            }
            2 => {
                self.controller
                    .open_chooser(crate::controller::Choice::Desktop);
                None
            }
            3 => self.controller.submit(),
            crate::controller::CANCEL_CHECK => self.controller.escape(),
            crate::controller::ENTER_USERNAME if self.controller.phase != Phase::User => {
                self.controller.switch_to(Switch::Username)
            }
            crate::controller::ENTER_USERNAME => {
                self.controller.enter_username();
                None
            }
            id if id >= crate::controller::SWITCH_ACCOUNT => self
                .controller
                .switch_to(Switch::Account(id - crate::controller::SWITCH_ACCOUNT)),
            id if id >= crate::controller::FIRST_ACCOUNT => self
                .controller
                .sign_in_as(id - crate::controller::FIRST_ACCOUNT),
            _ => None,
        };
        self.send(command);
        self.redraw();
    }
    /// One step back from the power options: from the confirmation, its Cancel.
    fn leave_power(&mut self) {
        let confirming = matches!(self.controller.power_menu, crate::power::Menu::Confirm(_));
        self.action(if confirming { 25 } else { 23 });
    }
    fn key(&mut self, mut event: KeyEvent) {
        use crate::power::Menu;
        let (symbol, text) = self
            .input
            .translate(event.raw_code, event.keysym, event.utf8.take());
        event.keysym = symbol;
        // Keys act on the controls as they are now, not as last drawn.
        self.controller.refresh(&self.config);
        let choosing = self.controller.choosing();
        if choosing || self.controller.power_menu != Menu::Closed {
            match event.keysym {
                Keysym::Escape if choosing => {
                    let command = self.controller.close_chooser();
                    self.send(command);
                }
                Keysym::Escape => self.leave_power(),
                Keysym::F6 if choosing => {
                    self.action(canopa_session_ui::input::LAYOUT_CONTROL);
                }
                // Up and Down go through the choices; Tab goes through every control.
                Keysym::Up if choosing => self.controller.move_choice(true),
                Keysym::Down if choosing => self.controller.move_choice(false),
                Keysym::space if choosing && self.controller.searching() => {
                    self.controller.find_choice(&text);
                }
                key => match self.controller.ui.focus_key(key) {
                    FocusKey::Press(id) => self.action(id),
                    FocusKey::Other => self.controller.find_choice(&text),
                    FocusKey::Moved => self.controller.end_search(),
                },
            }
            self.redraw();
            return;
        }
        if text.as_str() == "\u{15}" {
            self.controller.clear_input();
            self.redraw();
            return;
        }
        if event.keysym == Keysym::F10 {
            self.action(20);
            return;
        }
        if event.keysym == Keysym::F5 {
            if let Some(accounts) = &self._accounts {
                accounts.refresh();
            }
            self.catalog.refresh();
            return;
        }
        if event.keysym == Keysym::F6 {
            self.action(canopa_session_ui::input::LAYOUT_CONTROL);
            return;
        }
        // Up and Down go through the accounts; Tab goes through every control.
        // Space is part of a name being typed to find it.
        let searching = event.keysym == Keysym::space && self.controller.searching();
        if !searching && !matches!(event.keysym, Keysym::Up | Keysym::Down) {
            match self.controller.ui.focus_key(event.keysym) {
                FocusKey::Moved => {
                    self.controller.end_search();
                    self.redraw();
                    return;
                }
                FocusKey::Press(id) => {
                    self.action(id);
                    return;
                }
                FocusKey::Other => {}
            }
        }
        if let Some(edit) = self.input.edit(event.keysym, self.controller.ui.mirrored()) {
            self.controller.edit(edit);
            self.redraw();
            return;
        }
        let command = match event.keysym {
            Keysym::Escape => self.controller.escape(),
            Keysym::Return | Keysym::KP_Enter => self.controller.submit(),
            Keysym::Up => {
                self.controller.user_next(true);
                None
            }
            Keysym::Down => {
                self.controller.user_next(false);
                None
            }
            Keysym::BackSpace => {
                self.controller.backspace();
                None
            }
            _ => {
                self.controller.input(&text);
                None
            }
        };
        self.send(command);
        self.redraw();
    }
    fn paint(&mut self) -> Result<()> {
        if !self.dirty || !self.configured {
            return Ok(());
        }
        self.dirty = false;
        self.controller.ui.layout = self.input.label();
        self.controller.ui.can_select_layout = self.input.can_select();

        self.controller.refresh(&self.config);
        if let Some(a) = &mut self.accessibility {
            a.update(
                &fl!("greeter-title"),
                &self.controller.ui,
                &self.config.view,
                true,
            );
        }

        if let Some(worker) = &self.avatars {
            let key = self.controller.avatar_request(&self.config);
            if self.avatar_key.as_ref() != Some(&key) {
                self.controller.ui.set_user_avatar(None);
                self.catalog.avatars(key.1.clone());
                self.avatar_generation = worker.request(key.1.clone());
                self.avatar_key = Some(key);
            }
        }
        if let Some(worker) = &self.pictures
            && self.picture_request.is_none()
            && let Some((username, paths)) = self.controller.missing_picture(&self.config)
        {
            self.picture_request = Some((worker.request(paths), username));
        }
        if !self.forgetting
            && let Some(at) = self.controller.forget_at()
        {
            // The timer follows typing, and clears what is left.
            self.forgetting = self
                .handle
                .insert_source(Timer::from_deadline(at), |now, _, app: &mut App| {
                    match app.controller.forget_at() {
                        Some(at) if at > now => return TimeoutAction::ToInstant(at),
                        Some(_) => {
                            app.controller.forget();
                            app.redraw();
                        }
                        None => {}
                    }
                    app.forgetting = false;
                    TimeoutAction::Drop
                })
                .is_ok();
        }
        let width = self.width.saturating_mul(self.scale as u32);
        let height = self.height.saturating_mul(self.scale as u32);
        background::dimensions(width, height)?;
        if self
            .background
            .as_ref()
            .is_none_or(|b| b.dimensions() != (width, height))
        {
            let color = self.config.view.color;
            let solid = || {
                image::RgbImage::from_pixel(width, height, image::Rgb([color.0, color.1, color.2]))
            };
            let image = if self.handoff.is_some() {
                solid()
            } else {
                canopa_session_ui::view::SessionView::prepare_background(
                    &self.config.view,
                    &self.output_name,
                    width,
                    height,
                )
                .unwrap_or_else(|_| solid())
            };
            self.background =
                Some(canopa_session_ui::presentation::Background::from_rgb(image).over(color));
        }
        let surface = self.window.wl_surface();
        surface.set_buffer_scale(self.scale);
        if let Err(error) = self.controller.ui.present(
            &self.config.view,
            &self.graphics,
            self.graphics.window(&self.window),
            canopa_session_ui::presentation::Frame {
                key: "",
                output: "",
                width,
                height,
                scale: canopa_session_ui::view::screen_scale(width, height),
                background: self.background.clone(),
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
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        c: WindowConfigure,
        _: u32,
    ) {
        self.width = c.new_size.0.map(|v| v.get()).unwrap_or(self.width);
        self.height = c.new_size.1.map(|v| v.get()).unwrap_or(self.height);
        self.configured = true;
        self.redraw();
    }
}
impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        factor: i32,
    ) {
        self.scale = factor.max(1);
        self.redraw();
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
        self.dirty |= self.controller.ui.frame_ready("");
        if let Some(seen) = &mut self.handoff {
            // The second callback follows a frame submitted after the hand-off
            // began, so the plain frame is on screen.
            *seen += 1;
            if *seen >= 2 {
                self.exit = true;
            } else {
                self.dirty = true;
            }
        }
        if let Some(path) = self.ready_socket.take() {
            // Explicit test-only destination. No authentication data is included.
            let result = (|| -> std::io::Result<()> {
                let socket = std::os::unix::net::UnixDatagram::unbound()?;
                let message = serde_json::json!({"pid":std::process::id(),
                    "width":self.width * self.scale as u32,"height":self.height * self.scale as u32});
                socket.send_to(message.to_string().as_bytes(), path)?;
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("greeter readiness notification failed: {error}");
            }
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        if let Some(info) = self.outputs.info(output) {
            self.output_name = info.name.unwrap_or_default();
            self.background = None;
            self.redraw();
        }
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
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.background = None;
        self.redraw();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.background = None;
        self.redraw();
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
            self.controller.ui.cancel_interactions();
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
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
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
        // Whoever comes back sees the field as it first appears.
        self.controller.ui.mask_response();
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
        self.controller.ui.caps = modifiers.caps_lock;
        self.controller.ui.layout = self
            .layout_names
            .get(layout as usize)
            .cloned()
            .unwrap_or_else(|| {
                let number = u64::from(layout) + 1;
                fl!("greeter-layout-number", number = number)
            });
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
        use xkbcommon::xkb;
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        if let Some(map) = xkb::Keymap::new_from_string(
            &context,
            keymap.as_string(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        ) {
            self.layout_names = (0..map.num_layouts())
                .map(|i| map.layout_get_name(i).to_owned())
                .collect();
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
        if surface != self.window.wl_surface() {
            return None;
        }
        let mut shown = None;
        for input in inputs(self.scale as f32) {
            let interaction = self.controller.ui.pointer(&self.config.view, "", input);
            shown = Some(interaction.cursor);
            if let Some((anchor, cursor)) = interaction.selection {
                self.controller.select_input(anchor, cursor);
                self.controller.ui.set_focus(None);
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
