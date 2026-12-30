//! The wallpaper picker: the person's pictures under a live preview of their
//! displays. A choice is applied at once and can be reverted; the daemon owns
//! what is saved and draws the desktop.
mod library;
mod view;

use crate::{
    background::Fit,
    ipc,
    settings::{Background, Settings},
    wallpaper_state::{Choices, Saved, Slideshow},
};
use anyhow::Result;
use canopa_ui::accessibility::{self, Bridge};
use iced::{
    Event, Point, Size, Subscription, Task, keyboard, mouse,
    widget::{image::Handle, operation, scrollable},
    window,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

const ACCESSIBILITY_ROOT: &str = "wallpaper";
/// How long a preview takes to change, as the desktop behind it does.
const FADE: Duration = Duration::from_millis(320);
/// How often to look whether a running slideshow moved on.
const SLIDESHOW_CHECK: Duration = Duration::from_secs(4);
/// How long a thumbnail takes to appear.
const APPEAR: Duration = Duration::from_millis(160);
/// How long the window waits for its displays, and for its pictures.
const OPENING: Duration = Duration::from_millis(250);
/// Thumbnails decoded at once.
const DECODERS: usize = 4;
const WINDOW: Size = Size::new(1000., 784.);
/// Thumbnails kept beyond the visible ones, in each direction.
const NEARBY: usize = 48;

/// Open the picker. `inputs` are pictures and folders to offer instead of the
/// usual ones; a single picture is applied as if it had been chosen.
pub fn run(settings: Settings, inputs: Vec<PathBuf>) -> Result<()> {
    let theme = canopa_ui::theme(settings.appearance.clone());
    let font = canopa_ui::font(&settings.appearance);
    let scale = f32::from(settings.appearance.text_scale()) / 100.;
    iced::application(
        move || {
            let mut picker = Picker::new(settings.clone(), inputs.clone());
            let mut bridge = Bridge::new("canopa-wallpaper");
            bridge.set_scale(f64::from(scale));
            bridge.open(ACCESSIBILITY_ROOT, &fl!("wallpaper-title"), None);
            bridge.set_window_focused(ACCESSIBILITY_ROOT, true);
            picker.bridge = Some(bridge);
            let start = picker.start();
            (picker, start)
        },
        Picker::update,
        Picker::view,
    )
    .title(|_: &Picker| fl!("wallpaper-title"))
    .theme(move |_: &Picker| theme.clone())
    .scale_factor(move |_: &Picker| scale)
    .subscription(Picker::subscription)
    .settings(iced::Settings {
        default_font: font,
        default_text_size: 14.into(),
        ..Default::default()
    })
    .window(window::Settings {
        size: WINDOW,
        // The toolkit scales the size, not this one.
        min_size: Some(Size::new(560., 480.) * scale),
        platform_specific: window::settings::PlatformSpecific {
            application_id: "org.canopa.WallpaperPicker".into(),
            ..Default::default()
        },
        // A choice on its way to the daemon is finished first.
        exit_on_close_request: false,
        ..Default::default()
    })
    .run()
    .map_err(|error| anyhow::anyhow!(error.to_string()))
}

/// One choice in the grid: a picture file, or what displays without one show.
struct Picture {
    path: Option<PathBuf>,
    /// When the file last changed, once the folders were looked at.
    modified: Option<SystemTime>,
    thumbnail: Thumbnail,
}
enum Thumbnail {
    Waiting,
    Loading,
    Ready(Handle, Instant),
    Failed,
}

struct Display {
    output: ipc::Output,
    /// Its product name, with the connector when another has the same.
    title: String,
    /// What the preview shows. It is drawn over the thumbnail it sharpens and
    /// the wallpaper it replaces, which also cover for it while it is uploaded.
    image: Option<Handle>,
    shows: Option<Background>,
    thumbnail: Option<Handle>,
    previous: Option<Handle>,
    changed: Instant,
    /// The size of the picture it was last drawn with.
    resolution: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    /// Pictures: the "add" tile, then each picture.
    Add,
    Picture(usize),
    Target(usize),
    Fit(Fit),
    Revert,
    /// Start the wallpaper service, when it is not running.
    Retry,
}

const FITS: [Fit; 4] = [Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Center];

/// Every choice, and what the displays show.
type Snapshot = (Choices, Vec<ipc::Output>);

struct Picker {
    settings: Settings,
    font: iced::Font,
    inputs: Vec<PathBuf>,
    /// The person's own pictures, then the installed ones.
    pictures: Vec<Picture>,
    own: usize,
    displays: Vec<Display>,
    /// The display a choice applies to; every display when `None`.
    target: Option<String>,
    choices: Choices,
    /// The choices in place when the picker opened, for Revert.
    opening: Option<Snapshot>,
    /// What each change replaced, for Ctrl+Z.
    history: Vec<Snapshot>,
    problem: Option<String>,
    unavailable: bool,
    /// The wallpaper service was asked to start.
    starting: bool,
    /// A choice is on its way to the daemon; `stale` when it changed since.
    sending: Option<Choices>,
    stale: bool,
    previewing: bool,
    preview_stale: bool,
    adding: bool,
    focus: Focus,
    /// The keyboard moved the focus last, so it is drawn.
    keyboard: bool,
    /// The pointer moved since the window opened or the last key, so what is
    /// under it is marked.
    pointing: bool,
    pointer: Option<Point>,
    size: Size,
    scroll: f32,
    loading: usize,
    scanned: bool,
    /// The person used the window, so what they scrolled to stays.
    used: bool,
    /// The window closes once the daemon has the last choice.
    closing: bool,
    now: Instant,
    bridge: Option<Bridge<Message>>,
}

#[derive(Clone, Debug)]
enum Message {
    Resized(Size),
    Focused(bool),
    Key(keyboard::Key, keyboard::Modifiers),
    /// Ask what the displays have.
    Look,
    Status(Result<Box<ipc::Response>, String>),
    Scanned(HashMap<PathBuf, SystemTime>),
    Thumbnail(Option<PathBuf>, Option<Handle>),
    Previewed(Vec<library::Preview>),
    Scrolled(scrollable::Viewport),
    Frame(Instant),
    Choose(usize),
    Fit(Fit),
    Target(Option<String>),
    Add,
    Added(Result<library::Added, String>),
    Revert,
    Applied(Result<(), String>),
    Retry,
    Pointed(Point),
    Used,
    Close,
    Accessibility(accessibility::Event<Message>),
}
impl accessibility::Message for Message {
    fn accessibility(event: accessibility::Event<Self>) -> Self {
        Self::Accessibility(event)
    }
}

/// Asks to look at a running slideshow again, until nobody listens. The
/// application's thread pool has no timer.
fn looks() -> impl iced::futures::Stream<Item = Message> {
    let (mut sender, receiver) = iced::futures::channel::mpsc::channel(1);
    std::thread::spawn(move || {
        while !sender.is_closed() {
            std::thread::sleep(SLIDESHOW_CHECK);
            // A look still waiting is enough.
            let _ = sender.try_send(Message::Look);
        }
    });
    receiver
}

/// Run blocking work on the application's thread pool.
fn work<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
    message: impl Fn(T) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(async move { task() }, message)
}

impl Picker {
    fn new(settings: Settings, inputs: Vec<PathBuf>) -> Self {
        Self {
            font: canopa_ui::font(&settings.appearance),
            settings,
            inputs,
            pictures: Vec::new(),
            own: 0,
            displays: Vec::new(),
            target: None,
            choices: Choices::default(),
            opening: None,
            history: Vec::new(),
            problem: None,
            unavailable: false,
            starting: false,
            sending: None,
            stale: false,
            previewing: false,
            preview_stale: false,
            adding: false,
            focus: Focus::Add,
            keyboard: false,
            pointing: false,
            pointer: None,
            size: WINDOW,
            scroll: 0.,
            loading: 0,
            scanned: false,
            used: false,
            closing: false,
            now: Instant::now(),
            bridge: None,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![iced::event::listen_with(|event, status, _| match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored => {
                // Letters work with Caps Lock and on every layout.
                let key = match key.to_latin(physical_key) {
                    Some(letter) => {
                        keyboard::Key::Character(letter.to_lowercase().to_string().into())
                    }
                    None => key,
                };
                Some(Message::Key(key, modifiers))
            }
            Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
                Some(Message::Resized(size))
            }
            Event::Window(window::Event::Focused) => Some(Message::Focused(true)),
            Event::Window(window::Event::Unfocused) => Some(Message::Focused(false)),
            Event::Window(window::Event::CloseRequested) => Some(Message::Close),
            _ => None,
        })];
        if !self.pointing {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::Pointed(position))
                }
                _ => None,
            }));
        }
        if !self.used {
            subscriptions.push(iced::event::listen_with(|event, _, _| {
                matches!(
                    event,
                    Event::Mouse(
                        mouse::Event::WheelScrolled { .. } | mouse::Event::ButtonPressed(_)
                    ) | Event::Touch(_)
                )
                .then_some(Message::Used)
            }));
        }
        if let Some(bridge) = &self.bridge {
            subscriptions.push(bridge.subscription());
        }
        if self.choices.live.slideshow.is_some() && !self.unavailable {
            // Its next picture is not announced.
            subscriptions.push(Subscription::run(looks));
        }
        if self.animating() {
            subscriptions.push(window::frames().map(Message::Frame));
        }
        Subscription::batch(subscriptions)
    }

    fn fade(&self) -> Duration {
        self.motion(FADE)
    }
    fn motion(&self, duration: Duration) -> Duration {
        if self.settings.appearance.reduced_motion() {
            Duration::ZERO
        } else {
            duration
        }
    }
    fn animating(&self) -> bool {
        let running = |start: Instant, duration| self.now < start + duration;
        self.displays
            .iter()
            .any(|display| display.previous.is_some() && running(display.changed, self.fade()))
            || self.pictures.iter().any(|picture| {
                matches!(picture.thumbnail, Thumbnail::Ready(_, at) if running(at, self.motion(APPEAR)))
            })
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Accessibility(event) = message {
            return match &mut self.bridge {
                Some(bridge) => bridge.update(event),
                None => Task::none(),
            };
        }
        let task = self.apply(message);
        match &mut self.bridge {
            Some(bridge) => Task::batch([task, bridge.refresh()]),
            None => task,
        }
    }

    fn apply(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Resized(size) => {
                // The picture in use stays in view when the columns change.
                let keep = self.focus_visible();
                self.size = size;
                let revealed = if !self.used {
                    self.reveal_first()
                } else if keep {
                    self.reveal()
                } else {
                    Task::none()
                };
                Task::batch([revealed, self.load_thumbnails()])
            }
            Message::Focused(focused) => {
                if let Some(bridge) = &mut self.bridge {
                    bridge.set_window_focused(ACCESSIBILITY_ROOT, focused);
                }
                // Displays and pictures may have changed while away.
                if focused && self.scanned && !self.starting && !self.adding {
                    self.refresh()
                } else {
                    Task::none()
                }
            }
            Message::Retry if self.starting => Task::none(),
            Message::Retry => {
                self.starting = true;
                // Where another service manager starts it, asking again is enough.
                let start = work(
                    || {
                        let _ = std::process::Command::new("systemctl")
                            .args(["--user", "start", "canopa-wallpaper.service"])
                            .status();
                        ask_starting()
                    },
                    |answer| Message::Status(answer.map(Box::new)),
                );
                Task::batch([start, self.scan()])
            }
            // A window that opens under the pointer hears of it too.
            Message::Pointed(at) => {
                self.pointing = self.pointer.replace(at).is_some_and(|before| before != at);
                Task::none()
            }
            Message::Used => {
                self.used = true;
                Task::none()
            }
            Message::Close => {
                // Asked again, do not wait.
                if self.sending.is_some() && !self.closing {
                    self.closing = true;
                    Task::none()
                } else {
                    iced::exit()
                }
            }
            Message::Key(key, modifiers) => {
                self.pointing = false;
                self.used = true;
                self.key(key.as_ref(), modifiers)
            }
            Message::Look => status(),
            Message::Status(Ok(response)) => self.adopt(*response),
            Message::Status(Err(_)) => {
                self.unavailable = true;
                self.problem =
                    std::mem::take(&mut self.starting).then(|| fl!("wallpaper-start-failed"));
                self.displays.clear();
                self.focus = Focus::Retry;
                Task::none()
            }
            Message::Scanned(files) => {
                self.scanned = true;
                let offered = self.offer(files.keys().cloned().collect());
                // A file that was replaced looks different now.
                for picture in &mut self.pictures {
                    let modified = picture.path.as_ref().and_then(|path| files.get(path));
                    let Some(modified) = modified.copied() else {
                        continue;
                    };
                    if picture
                        .modified
                        .replace(modified)
                        .is_some_and(|m| m != modified)
                    {
                        picture.thumbnail = Thumbnail::Waiting;
                    }
                }
                let thumbnails = self.load_thumbnails();
                Task::batch([offered, thumbnails, self.reveal_first()])
            }
            Message::Thumbnail(path, image) => {
                self.loading = self.loading.saturating_sub(1);
                self.now = Instant::now();
                let now = self.now;
                if let Some(picture) = self.pictures.iter_mut().find(|p| p.path == path) {
                    picture.thumbnail = match image {
                        Some(handle) => Thumbnail::Ready(handle, now),
                        None => Thumbnail::Failed,
                    };
                }
                self.preview_thumbnails();
                self.load_thumbnails()
            }
            Message::Previewed(previews) => {
                self.previewing = false;
                self.previewed(previews);
                if std::mem::take(&mut self.preview_stale) {
                    self.preview()
                } else {
                    Task::none()
                }
            }
            Message::Scrolled(viewport) => {
                self.scroll = viewport.absolute_offset().y;
                self.load_thumbnails()
            }
            Message::Frame(now) => {
                self.now = now;
                let fade = self.fade();
                for display in &mut self.displays {
                    if now >= display.changed + fade {
                        display.previous = None;
                    }
                }
                Task::none()
            }
            Message::Choose(index) => {
                self.keyboard = false;
                self.focus = Focus::Picture(index);
                self.choose(index)
            }
            Message::Fit(fit) => {
                self.keyboard = false;
                self.focus = Focus::Fit(fit);
                self.fit(fit)
            }
            Message::Target(target) => {
                self.keyboard = false;
                self.target = target;
                // Arrow keys go on from the picture it has.
                self.focus = self.first_focus();
                self.reveal_selected()
            }
            Message::Add if self.adding || self.unavailable => Task::none(),
            Message::Add => {
                self.adding = true;
                self.focus = Focus::Add;
                let known: Vec<_> = self.paths().cloned().collect();
                work(move || add_pictures(&known), Message::Added)
            }
            Message::Added(result) => {
                self.adding = false;
                match result {
                    Ok(library::Added { pictures, failed }) => {
                        let problem = failed.then(|| match pictures.as_slice() {
                            [] => fl!("wallpaper-add-failed"),
                            _ => fl!("wallpaper-add-some-failed"),
                        });
                        let first = pictures.first().cloned();
                        let known = self.paths().cloned().chain(pictures).collect();
                        let offered = self.offer(known);
                        let chosen = first.map(|path| self.choose_path(&path));
                        self.problem = problem;
                        Task::batch([offered, chosen.unwrap_or_else(Task::none)])
                    }
                    Err(_) => {
                        self.problem = Some(fl!("wallpaper-add-failed"));
                        Task::none()
                    }
                }
            }
            Message::Revert => {
                self.keyboard = false;
                self.revert()
            }
            Message::Applied(result) => {
                let sent = self.sending.take();
                if result.is_err() {
                    // There is nothing to go back to.
                    (self.history).retain(|(choices, _)| Some(choices) != sent.as_ref());
                }
                let stale = std::mem::take(&mut self.stale);
                match result {
                    _ if stale => self.send(),
                    Ok(()) if self.closing => iced::exit(),
                    Ok(()) => Task::none(),
                    Err(_) => {
                        // Stay to say that the last choice was not kept.
                        self.closing = false;
                        let unreadable = self.selected().is_some_and(|index| {
                            let picture = &self.pictures[index];
                            picture.path.is_some() && matches!(picture.thumbnail, Thumbnail::Failed)
                        });
                        self.problem = Some(if unreadable {
                            fl!("wallpaper-picture-failed")
                        } else {
                            fl!("wallpaper-change-failed")
                        });
                        // Show what the daemon kept.
                        status()
                    }
                }
            }
            Message::Accessibility(_) => Task::none(),
        }
    }

    /// Look at the displays and the picture folders before the window opens, so
    /// it opens complete. What takes too long comes later.
    fn start(&mut self) -> Task<Message> {
        // Nothing is drawn before both are known.
        (self.loading, self.previewing) = (DECODERS, true);
        let folders = self.folders();
        let (sender, files) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(library::scan(&folders)));
        let displays = match ipc::send_with_timeout(&ipc::Request::Status {}, OPENING) {
            Ok(response) => self.update(Message::Status(Ok(Box::new(response)))),
            Err(_) => status(),
        };
        let pictures = match files.recv_timeout(OPENING) {
            Ok(files) => self.update(Message::Scanned(files)),
            Err(_) => work(move || files.recv().unwrap_or_default(), Message::Scanned),
        };
        (self.loading, self.previewing) = (0, false);
        Task::batch([displays, pictures, self.draw_first()])
    }
    /// Have the pictures in view and the previews for the window's first frame,
    /// as far as they are ready in time.
    fn draw_first(&mut self) -> Task<Message> {
        let until = Instant::now() + OPENING;
        let left = || until.saturating_duration_since(Instant::now());
        let (sender, previews) = std::sync::mpsc::channel();
        let previewing = std::mem::take(&mut self.preview_stale);
        if previewing {
            self.previewing = true;
            let settings = self.settings.clone();
            let outputs: Vec<_> = self.displays.iter().map(|d| d.output.clone()).collect();
            std::thread::spawn(move || sender.send(library::previews(&settings, &outputs)));
        }
        // The grid opens scrolled to the picture in use.
        let scroll = (self.focused_tile()).map_or(0., |tile| self.offset(0., tile));
        let top = std::mem::replace(&mut self.scroll, scroll);
        let visible = self.visible();
        self.scroll = top;
        let (sender, thumbnails) = std::sync::mpsc::channel();
        // A taller window than asked for shows a few more.
        for picture in self
            .pictures
            .iter()
            .take(visible.end + 12)
            .skip(visible.start)
        {
            let (sender, settings) = (sender.clone(), self.settings.clone());
            let path = picture.path.clone();
            std::thread::spawn(move || {
                let image = match &path {
                    Some(path) => library::cached(path),
                    None => library::default_thumbnail(&settings),
                };
                sender.send((path, image))
            });
        }
        drop(sender);
        while let Ok((path, image)) = thumbnails.recv_timeout(left()) {
            let picture = self.pictures.iter_mut().find(|p| p.path == path);
            if let (Some(picture), Some(image)) = (picture, image) {
                // It does not fade in.
                picture.thumbnail = Thumbnail::Ready(image, self.now - APPEAR);
            }
        }
        self.preview_thumbnails();
        let previewed = match previews.recv_timeout(left()) {
            _ if !previewing => Task::none(),
            Ok(previews) => self.update(Message::Previewed(previews)),
            Err(_) => work(
                move || previews.recv().unwrap_or_default(),
                Message::Previewed,
            ),
        };
        Task::batch([previewed, self.load_thumbnails()])
    }
    /// Look at the displays and the picture folders again.
    fn refresh(&self) -> Task<Message> {
        Task::batch([status(), self.scan()])
    }
    fn scan(&self) -> Task<Message> {
        let folders = self.folders();
        work(move || library::scan(&folders), Message::Scanned)
    }
    fn folders(&self) -> Vec<PathBuf> {
        if self.inputs.is_empty() {
            library::default_folders(&|name| std::env::var_os(name))
        } else {
            self.inputs.clone()
        }
    }

    /// Show what the daemon says the displays have.
    fn adopt(&mut self, response: ipc::Response) -> Task<Message> {
        if self.sending.is_some() {
            return Task::none();
        }
        self.starting = false;
        if std::mem::take(&mut self.unavailable) {
            // As when the picker opens: the picture in use is shown.
            self.problem = None;
            self.focus = Focus::Add;
            self.keyboard = false;
            self.used = false;
        }
        if let Some([r, g, b]) = response.color {
            self.settings.color = canopa_theme::Rgb(r, g, b);
        }
        let mut outputs = response.outputs;
        outputs.retain(|output| output.width > 0 && output.height > 0);
        outputs.sort_by(|a, b| (a.x, a.y, &a.name).cmp(&(b.x, b.y, &b.name)));
        self.choices = response.choices.unwrap_or_default();
        let first = self.opening.is_none();
        if first {
            self.opening = Some((self.choices.clone(), outputs.clone()));
        }
        let titles: Vec<_> = outputs
            .iter()
            .map(|output| canopa_ui::monitor_title(&output.make, &output.model, &output.name))
            .collect();
        let mut previous = std::mem::take(&mut self.displays);
        self.displays = outputs
            .into_iter()
            .zip(&titles)
            .map(|(output, title)| {
                let title = if titles.iter().filter(|other| *other == title).count() > 1 {
                    format!("{title} ({})", output.name)
                } else {
                    title.clone()
                };
                let known = previous
                    .iter()
                    .position(|display| display.output.name == output.name)
                    .map(|index| previous.swap_remove(index));
                match known {
                    Some(display) => Display {
                        output,
                        title,
                        ..display
                    },
                    None => Display {
                        output,
                        title,
                        image: None,
                        shows: None,
                        thumbnail: None,
                        previous: None,
                        changed: self.now,
                        resolution: None,
                    },
                }
            })
            .collect();
        if !self
            .displays
            .iter()
            .any(|display| Some(&display.output.name) == self.target.as_ref())
        {
            self.target = None;
        }
        // A picture named on the command line was already chosen by the person,
        // whether or not the folders have been looked at.
        let named = match self.inputs.as_slice() {
            [picture] if first && picture.is_file() => std::path::absolute(picture).ok(),
            _ => None,
        };
        // Displays that were set one by one are changed one by one.
        if first && named.is_none() && self.picture().is_none() {
            self.target = self
                .displays
                .first()
                .map(|display| display.output.name.clone());
        }
        let paths = self.paths().chain(&named).cloned().collect();
        let offered = self.offer(paths);
        let chosen = named.map_or_else(Task::none, |path| self.choose_path(&path));
        Task::batch([offered, chosen, self.reveal_first(), self.preview()])
    }

    fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.pictures.iter().filter_map(|p| p.path.as_ref())
    }

    /// Offer these pictures and the ones in use, keeping loaded thumbnails.
    fn offer(&mut self, mut paths: Vec<PathBuf>) -> Task<Message> {
        paths.extend(
            self.displays
                .iter()
                .filter_map(|display| display.output.background.image.clone()),
        );
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let own = |path: &PathBuf| home.as_ref().is_some_and(|home| path.starts_with(home));
        paths.sort_by_cached_key(|path| {
            (
                !own(path),
                library::title(path).to_lowercase(),
                path.clone(),
            )
        });
        paths.dedup();
        let focused = match self.focus {
            Focus::Picture(index) => self.pictures.get(index).map(|p| p.path.clone()),
            _ => None,
        };
        self.own = paths.iter().take_while(|path| own(path)).count();
        let mut known = std::mem::take(&mut self.pictures);
        let mut paths: Vec<_> = paths.into_iter().map(Some).collect();
        paths.insert(self.own, None);
        self.pictures = paths
            .into_iter()
            .map(|path| {
                known
                    .iter()
                    .position(|picture| picture.path == path)
                    .map(|index| known.swap_remove(index))
                    .unwrap_or(Picture {
                        path,
                        modified: None,
                        thumbnail: Thumbnail::Waiting,
                    })
            })
            .collect();
        if self.unavailable {
            return self.load_thumbnails();
        }
        let picture = focused.and_then(|path| self.pictures.iter().position(|p| p.path == path));
        self.focus = match (picture, self.focus) {
            (Some(index), _) => Focus::Picture(index),
            // A look at a running slideshow leaves the keyboard where it is.
            (_, Focus::Target(_)) if self.displays.len() > 1 => Focus::Target(self.target_index()),
            (_, Focus::Fit(fit)) if self.offers_fits() => Focus::Fit(fit),
            (_, Focus::Revert) if self.changed() => Focus::Revert,
            (_, Focus::Add) if self.keyboard => Focus::Add,
            // Arrow keys start from the picture in use.
            _ => self.first_focus(),
        };
        self.load_thumbnails()
    }

    /// Decode the visible thumbnails first, the picture in use before the
    /// others, then their neighbours, and forget the ones scrolled far away.
    fn load_thumbnails(&mut self) -> Task<Message> {
        let visible = self.visible();
        let near = visible.start.saturating_sub(NEARBY)..visible.end + NEARBY;
        for (index, picture) in self.pictures.iter_mut().enumerate() {
            if !near.contains(&index) && matches!(picture.thumbnail, Thumbnail::Ready(..)) {
                picture.thumbnail = Thumbnail::Waiting;
            }
        }
        let mut tasks = Vec::new();
        let chosen = self.selected().filter(|index| visible.contains(index));
        let order = (chosen.into_iter())
            .chain(visible.clone())
            .chain(visible.end..near.end)
            .chain(near.start..visible.start);
        for index in order {
            if self.loading >= DECODERS {
                break;
            }
            let Some(picture) = self.pictures.get_mut(index) else {
                continue;
            };
            if !matches!(picture.thumbnail, Thumbnail::Waiting) {
                continue;
            }
            picture.thumbnail = Thumbnail::Loading;
            self.loading += 1;
            let path = picture.path.clone();
            let settings = self.settings.clone();
            tasks.push(work(
                move || {
                    let image = match &path {
                        Some(path) => library::thumbnail(path),
                        None => library::default_thumbnail(&settings),
                    };
                    (path, image)
                },
                |(path, image)| Message::Thumbnail(path, image),
            ));
        }
        Task::batch(tasks)
    }

    fn targeted(&self) -> impl Iterator<Item = &Display> {
        self.displays.iter().filter(|display| {
            self.target
                .as_ref()
                .is_none_or(|name| *name == display.output.name)
        })
    }
    /// The picture the targeted displays share: `Some(None)` is no picture,
    /// `None` when they differ.
    fn picture(&self) -> Option<Option<&PathBuf>> {
        let mut pictures = self.targeted().map(|d| d.output.background.image.as_ref());
        let first = pictures.next()?;
        pictures.all(|picture| picture == first).then_some(first)
    }
    fn selected(&self) -> Option<usize> {
        let picture = self.picture()?;
        self.pictures
            .iter()
            .position(|p| p.path.as_ref() == picture)
    }
    /// Where the keyboard starts: the picture in use, or the choice of displays
    /// when they differ.
    fn first_focus(&self) -> Focus {
        match self.selected() {
            Some(index) => Focus::Picture(index),
            None if self.displays.len() > 1 => Focus::Target(self.target_index()),
            None => Focus::Add,
        }
    }
    /// The fit the targeted displays share.
    fn current_fit(&self) -> Option<Fit> {
        let mut fits = self.targeted().map(|d| d.output.background.fit);
        let first = fits.next()?;
        fits.all(|fit| fit == first).then_some(first)
    }
    /// A fit applies to one picture, or to Canopa's own. A slideshow on every
    /// display has one for all of them.
    fn offers_fits(&self) -> bool {
        if self.target.is_some() && self.slideshow().is_some_and(|show| show.output.is_none()) {
            return false;
        }
        match self.picture() {
            Some(Some(_)) => true,
            Some(None) => crate::background::shows_built_in(
                self.settings.solid_color,
                &self.settings.appearance,
            ),
            None => false,
        }
    }
    /// Something differs from when the picker opened.
    fn changed(&self) -> bool {
        self.opening.as_ref().is_some_and(|(choices, _)| {
            choices.saved != self.choices.saved
                || choices.live.settled() != self.choices.live.settled()
        })
    }

    fn choose(&mut self, index: usize) -> Task<Message> {
        let Some(picture) = self.pictures.get(index) else {
            return Task::none();
        };
        let background = Background {
            image: picture.path.clone(),
            fit: self.current_fit().unwrap_or_default(),
        };
        self.set(background, true)
    }
    fn choose_path(&mut self, path: &PathBuf) -> Task<Message> {
        match self
            .pictures
            .iter()
            .position(|p| p.path.as_ref() == Some(path))
        {
            Some(index) => {
                self.focus = Focus::Picture(index);
                Task::batch([self.choose(index), self.reveal()])
            }
            None => Task::none(),
        }
    }
    fn snapshot(&self) -> Snapshot {
        let outputs = self.displays.iter().map(|display| display.output.clone());
        (self.choices.clone(), outputs.collect())
    }
    /// Bring back what the displays had when the picker opened.
    fn revert(&mut self) -> Task<Message> {
        let Some(opening) = self.opening.clone().filter(|_| self.changed()) else {
            return Task::none();
        };
        self.history.push(self.snapshot());
        self.restore(opening)
    }
    /// Take back the last change, also a Revert.
    fn undo(&mut self) -> Task<Message> {
        while let Some(previous) = self.history.pop() {
            // A change the daemon refused left nothing to take back.
            if previous.0 != self.choices {
                return self.restore(previous);
            }
        }
        Task::none()
    }
    fn restore(&mut self, (choices, outputs): Snapshot) -> Task<Message> {
        self.choices = choices;
        for display in &mut self.displays {
            if let Some(output) = outputs.iter().find(|o| o.name == display.output.name) {
                display.output.background = output.background.clone();
            }
        }
        self.focus = self.first_focus();
        Task::batch([self.commit(), self.reveal()])
    }
    fn fit(&mut self, fit: Fit) -> Task<Message> {
        let Some(image) = self.picture().filter(|_| self.offers_fits()) else {
            return Task::none();
        };
        let background = Background {
            image: image.cloned(),
            fit,
        };
        self.set(background, false)
    }
    /// The slideshow, when it changes a targeted display.
    fn slideshow(&self) -> Option<&Slideshow> {
        let show = self.choices.live.slideshow.as_ref();
        show.filter(|show| covers(show, self.target.as_deref()))
    }
    /// Give the targeted displays this background. A `picked` picture stays, so
    /// it ends their slideshow, even when it is the one shown now.
    fn set(&mut self, background: Background, picked: bool) -> Task<Message> {
        if self.displays.is_empty() {
            return Task::none();
        }
        let shown = self.targeted().all(|d| d.output.background == background);
        if shown && !(picked && self.slideshow().is_some()) {
            return Task::none();
        }
        let before = self.snapshot();
        // Another display keeps its choice in each: a temporary picture stays
        // temporary.
        let target = self.target.as_deref();
        let running = self.choices.live.slideshow.clone();
        let Choices { saved, live } = &mut self.choices;
        let set = [saved, live].into_iter().try_for_each(|choices| {
            let displays = self.displays.iter().map(|display| &display.output);
            let others = displays
                .filter(|output| Some(output.name.as_str()) != target)
                .collect();
            let ended = change(choices, target, &background, picked)?;
            if let Some(show) = ended.filter(|show| target.is_some() && show.output.is_none()) {
                leave(choices, show, others, running.as_ref());
            }
            Ok::<_, anyhow::Error>(())
        });
        if set.is_err() {
            self.problem = Some(fl!("wallpaper-change-failed"));
            return Task::none();
        }
        for display in &mut self.displays {
            if self
                .target
                .as_ref()
                .is_none_or(|name| *name == display.output.name)
            {
                display.output.background = background.clone();
            }
        }
        self.history.push(before);
        self.commit()
    }
    /// Show a thumbnail at once where it looks as the wallpaper will, until the
    /// preview is drawn.
    fn preview_thumbnails(&mut self) {
        let now = Instant::now();
        for display in &mut self.displays {
            let background = &display.output.background;
            if display.shows.as_ref() == Some(background) {
                continue;
            }
            let thumbnail = self
                .pictures
                .iter()
                .find(|picture| picture.path == background.image)
                .map(|picture| &picture.thumbnail);
            if let (Fit::Fill, Some(Thumbnail::Ready(handle, _))) = (background.fit, thumbnail) {
                display.shows = Some(background.clone());
                display.previous = display.image.replace(handle.clone());
                display.thumbnail = None;
                display.changed = now;
                self.now = now;
            }
        }
    }

    /// Send the choices to the daemon and draw them in the previews.
    fn commit(&mut self) -> Task<Message> {
        self.problem = None;
        self.preview_thumbnails();
        if let (Focus::Fit(_), Some(fit)) = (self.focus, self.current_fit()) {
            self.focus = Focus::Fit(fit);
        }
        Task::batch([self.send(), self.preview()])
    }
    fn send(&mut self) -> Task<Message> {
        if self.sending.is_some() {
            // Only the latest choice matters: it follows the one on its way.
            self.stale = true;
            return Task::none();
        }
        let choices = self.choices.clone();
        self.sending = Some(choices.clone());
        work(
            move || {
                ipc::send(&ipc::Request::Choose { choices })
                    .map(drop)
                    .map_err(|error| format!("{error:#}"))
            },
            Message::Applied,
        )
    }
    fn preview(&mut self) -> Task<Message> {
        if self.previewing {
            self.preview_stale = true;
            return Task::none();
        }
        self.previewing = true;
        let settings = self.settings.clone();
        let outputs: Vec<_> = self.displays.iter().map(|d| d.output.clone()).collect();
        work(
            move || library::previews(&settings, &outputs),
            Message::Previewed,
        )
    }
    fn previewed(&mut self, previews: Vec<library::Preview>) {
        self.now = Instant::now();
        for preview in previews {
            let Some(display) = self.displays.iter_mut().find(|display| {
                display.output.name == preview.output
                    && display.output.background == preview.background
            }) else {
                // Another choice was made since; its preview follows.
                continue;
            };
            display.resolution = preview.picture;
            let previous = display.image.replace(preview.image);
            if display.shows.as_ref() == Some(&preview.background) {
                // The same wallpaper only gets sharper.
                display.thumbnail = previous;
            } else {
                display.shows = Some(preview.background);
                display.thumbnail = None;
                display.previous = previous;
                display.changed = self.now;
            }
        }
    }

    fn key(&mut self, key: keyboard::Key<&str>, modifiers: keyboard::Modifiers) -> Task<Message> {
        use keyboard::{Key, key::Named};
        if modifiers.command() {
            return match key {
                // Shift asks to redo, which there is not.
                Key::Character("z") if !self.unavailable && !modifiers.shift() => self.undo(),
                Key::Character("o") => self.apply(Message::Add),
                Key::Character("q" | "w") => self.apply(Message::Close),
                _ => Task::none(),
            };
        }
        let forward = if canopa_ui::direction::is_rtl() {
            -1
        } else {
            1
        };
        match key {
            Key::Named(Named::Escape) => self.apply(Message::Close),
            Key::Named(Named::F5) => self.refresh(),
            Key::Named(Named::Tab) => {
                self.keyboard = true;
                self.cycle(modifiers.shift());
                self.reveal()
            }
            Key::Named(Named::Enter | Named::Space) => {
                self.keyboard = true;
                self.activate()
            }
            Key::Named(Named::ArrowLeft) => self.step(-forward, 0),
            Key::Named(Named::ArrowRight) => self.step(forward, 0),
            Key::Named(Named::ArrowUp) => self.step(0, -1),
            Key::Named(Named::ArrowDown) => self.step(0, 1),
            Key::Named(Named::Home) if self.focused_tile().is_some() => self.go(self.edge(false)),
            Key::Named(Named::End) if self.focused_tile().is_some() => self.go(self.edge(true)),
            Key::Named(Named::PageUp) => self.go(self.page(-1.)),
            Key::Named(Named::PageDown) => self.go(self.page(1.)),
            Key::Character("f") if self.offers_fits() => {
                let next = FITS.iter().position(|fit| Some(*fit) == self.current_fit());
                self.fit(FITS[next.map_or(0, |index| (index + 1) % FITS.len())])
            }
            _ => Task::none(),
        }
    }

    /// Tab moves between groups; arrows move within one.
    fn cycle(&mut self, back: bool) {
        if self.unavailable {
            // Its only control; `keyboard` now shows that it has the focus.
            self.focus = Focus::Retry;
            return;
        }
        // The grid is a stop too when the displays differ.
        let first = (!self.pictures.is_empty()).then_some(0);
        let picture = self.selected().or(first);
        let mut stops = Vec::from_iter(picture.map(Focus::Picture));
        if self.displays.len() > 1 {
            stops.push(Focus::Target(self.target_index()));
        }
        if self.offers_fits() {
            stops.push(Focus::Fit(self.current_fit().unwrap_or_default()));
        }
        if self.changed() {
            stops.push(Focus::Revert);
        }
        stops.push(Focus::Add);
        let current = stops
            .iter()
            .position(|stop| std::mem::discriminant(stop) == std::mem::discriminant(&self.focus))
            .unwrap_or(0);
        let step = if back { stops.len() - 1 } else { 1 };
        self.focus = stops[(current + step) % stops.len()];
    }
    fn target_index(&self) -> usize {
        self.displays
            .iter()
            .position(|display| Some(&display.output.name) == self.target.as_ref())
            .map_or(0, |index| index + 1)
    }
    fn target_at(&self, index: usize) -> Option<String> {
        index
            .checked_sub(1)
            .and_then(|index| self.displays.get(index))
            .map(|display| display.output.name.clone())
    }

    /// Move within the focused group. Pictures, fits and displays are single
    /// choices, so moving chooses.
    fn step(&mut self, across: isize, down: isize) -> Task<Message> {
        self.keyboard = true;
        // The preview keeps the displays where they stand, in every language.
        let across = match self.focus {
            Focus::Target(_) if canopa_ui::direction::is_rtl() && !self.names_targets() => -across,
            _ => across,
        };
        let turn = |index: usize, count: usize| {
            (index as isize + across + down).rem_euclid(count as isize) as usize
        };
        match self.focus {
            Focus::Add | Focus::Picture(_) => self.go(self.neighbour(across, down)),
            Focus::Target(index) => {
                let index = turn(index, self.displays.len() + 1);
                self.focus = Focus::Target(index);
                self.target = self.target_at(index);
                self.reveal_selected()
            }
            Focus::Fit(fit) => {
                let index = FITS.iter().position(|f| *f == fit).unwrap_or(0);
                let fit = FITS[turn(index, FITS.len())];
                self.focus = Focus::Fit(fit);
                self.fit(fit)
            }
            Focus::Revert | Focus::Retry => Task::none(),
        }
    }
    /// Move to a tile of the grid, choosing its picture.
    fn go(&mut self, next: Focus) -> Task<Message> {
        self.keyboard = true;
        if next == self.focus || self.unavailable {
            return Task::none();
        }
        self.focus = next;
        let chosen = match next {
            Focus::Picture(index) => self.choose(index),
            _ => Task::none(),
        };
        Task::batch([chosen, self.reveal()])
    }
    fn activate(&mut self) -> Task<Message> {
        match self.focus {
            Focus::Add => self.apply(Message::Add),
            Focus::Picture(index) => self.choose(index),
            Focus::Fit(fit) => self.fit(fit),
            Focus::Target(_) => Task::none(),
            Focus::Revert => self.revert(),
            Focus::Retry => self.apply(Message::Retry),
        }
    }
    /// Open with the picture in use on screen, once it is known.
    fn reveal_first(&self) -> Task<Message> {
        if self.used || !self.scanned || self.displays.is_empty() {
            return Task::none();
        }
        self.focused_tile()
            .map_or_else(Task::none, |tile| self.scroll_from(0., tile))
    }
    fn focus_visible(&self) -> bool {
        self.focused_tile().is_some_and(|tile| {
            tile.y + tile.height > self.scroll && tile.y < self.scroll + self.grid_height()
        })
    }
    /// Scroll the focused picture into view.
    fn reveal(&self) -> Task<Message> {
        self.focused_tile()
            .map_or_else(Task::none, |tile| self.scroll_to(tile))
    }
    /// Scroll the picture the targeted displays have into view.
    fn reveal_selected(&self) -> Task<Message> {
        self.selected()
            .and_then(|index| self.tile_of(Focus::Picture(index)))
            .map_or_else(Task::none, |tile| self.scroll_to(tile))
    }
    fn scroll_to(&self, tile: iced::Rectangle) -> Task<Message> {
        self.scroll_from(self.scroll, tile)
    }
    /// Scroll as little as needed from `scroll` to show this tile.
    fn scroll_from(&self, scroll: f32, tile: iced::Rectangle) -> Task<Message> {
        let y = self.offset(scroll, tile);
        if y == self.scroll {
            return Task::none();
        }
        operation::scroll_to(view::GRID, scrollable::AbsoluteOffset { x: 0., y })
    }
    fn offset(&self, scroll: f32, tile: iced::Rectangle) -> f32 {
        let height = self.grid_height();
        let margin = 12.;
        let end = (self.content_height() - height).max(0.);
        // Above, with room for the heading of a section's first row.
        let target = if tile.y - view::HEADING < scroll {
            let top = tile.y - view::HEADING;
            if top <= view::TOP { 0. } else { top }
        } else if tile.y + tile.height + margin > scroll + height {
            let least = tile.y + tile.height + margin - height;
            self.stops()
                .into_iter()
                .find(|top| *top >= least - margin && *top < tile.y && *top <= end)
                .unwrap_or(least)
        } else {
            scroll
        };
        target.clamp(0., end)
    }
}

/// Whether a slideshow changes this display, or one of them all.
fn covers(show: &Slideshow, target: Option<&str>) -> bool {
    target.is_none() || show.output.is_none() || show.output.as_deref() == target
}

/// Give `target` this background in `choices`. A `picked` picture stays, so it
/// ends the slideshow there, which is returned; another fit applies to its next
/// pictures too.
fn change(
    choices: &mut Saved,
    target: Option<&str>,
    background: &Background,
    picked: bool,
) -> Result<Option<Slideshow>> {
    choices.set(target, background.clone())?;
    let ended = choices.slideshow.take_if(|show| covers(show, target));
    if picked {
        return Ok(ended);
    }
    choices.slideshow = ended
        .map(|show| Slideshow {
            fit: background.fit,
            ..show
        })
        .or(choices.slideshow.take());
    Ok(None)
}
/// One of the displays a slideshow was on has its own picture now. It goes on
/// where a slideshow can be: on the only other display. More than one keep what
/// they show, when it was `running`.
fn leave(
    choices: &mut Saved,
    show: Slideshow,
    others: Vec<&ipc::Output>,
    running: Option<&Slideshow>,
) {
    if running == Some(&show) {
        for output in &others {
            let background = output.background.clone();
            choices.outputs.insert(output.name.clone(), background);
        }
    }
    if let [other] = others[..] {
        choices.slideshow = Some(Slideshow {
            output: Some(other.name.clone()),
            ..show
        });
    }
}

fn status() -> Task<Message> {
    work(
        || {
            ipc::send_with_timeout(&ipc::Request::Status {}, Duration::from_secs(5))
                .map_err(|error| format!("{error:#}"))
        },
        |answer| Message::Status(answer.map(Box::new)),
    )
}

/// The daemon answers shortly after it is started.
fn ask_starting() -> Result<ipc::Response, String> {
    let mut answer = Err(String::new());
    for _ in 0..15 {
        answer = ipc::send_with_timeout(&ipc::Request::Status {}, Duration::from_secs(5))
            .map_err(|error| format!("{error:#}"));
        if answer.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    answer
}

/// Ask for pictures in the desktop's file chooser and keep them.
fn add_pictures(known: &[PathBuf]) -> Result<library::Added, String> {
    let chosen = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(canopa_services::file_chooser::open(
            &fl!("wallpaper-add"),
            Some(&fl!("wallpaper-filter")),
            true,
        ))
        .map_err(|error| error.to_string())?;
    library::add(chosen, known).map_err(|error| format!("{error:#}"))
}

#[cfg(test)]
mod tests;
