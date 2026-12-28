//! Applications the Shell started and that have not opened a window yet
//! (Shell ADR 0033). The taskbar marks them as starting. One that exits with an
//! error first is reported in a notification that can start it again.
use std::collections::HashSet;

use iced::Task;

use super::{App, Message};
use crate::command::app_scope::{self, Ending};
use crate::desktop_apps::DesktopApplication;
use crate::notice::{Notice, NoticeAction, NoticeSlot, Source};

/// What a launch starts: an application, or one of its `[Desktop Action]`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub application: DesktopApplication,
    pub action: Option<String>,
}

impl Target {
    /// "Firefox", or "Firefox — New Private Window" for one of its actions.
    pub(super) fn name(&self) -> String {
        let name = &self.application.name;
        self.action
            .as_ref()
            .and_then(|id| (self.application.actions.iter()).find(|action| action.id == *id))
            .map_or_else(
                || name.clone(),
                |action| format!("{name} — {}", action.name),
            )
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The application could not be handed over to the session.
    Refused { launch: String, error: String },
    /// It may take longer than this, but it is no longer shown as starting.
    TimedOut { launch: String },
}

#[derive(Default)]
pub(super) struct Launches {
    pending: Vec<Pending>,
    /// The application the notification on screen is about.
    reported: Option<String>,
}

struct Pending {
    launch: String,
    target: Target,
    /// The windows that were open when it started.
    windows: HashSet<u64>,
}

impl Pending {
    /// Whether `window` shows that the application started. A terminal entry
    /// opens the terminal's window, and a window no desktop entry claims may
    /// belong to any application that is starting.
    fn opened(&self, window: &niri_ipc::Window, applications: &[DesktopApplication]) -> bool {
        let Some(app_id) = window.app_id.as_deref().filter(|id| !id.is_empty()) else {
            return false;
        };
        !self.windows.contains(&window.id)
            && (self.target.application.terminal
                || crate::focused_window_icons::match_desktop_application_for_app_id(
                    app_id,
                    applications,
                )
                .is_none_or(|app| app.id == self.target.application.id))
    }
}

impl Launches {
    /// The applications to mark as starting, oldest launch first.
    pub(super) fn applications(&self) -> impl Iterator<Item = &DesktopApplication> {
        self.pending.iter().map(|launch| &launch.target.application)
    }
}

impl App {
    /// Starts `target` and follows it until its window opens.
    pub(super) fn launch(&mut self, target: Target) -> Task<Message> {
        let (launch, follow) = self.begin_launch(target.clone());
        let start = Task::future(async move {
            match start(&target, &launch, None).await {
                Ok(()) => None,
                Err(error) => Some(Message::Launch(Event::Refused {
                    launch,
                    error: error.to_string(),
                })),
            }
        })
        .and_then(Task::done);
        Task::batch([follow, start])
    }

    /// Starts an installed application or one of its desktop actions.
    pub(super) fn launch_installed(&mut self, id: &str, action: Option<&str>) -> Task<Message> {
        match installed(id) {
            Some(application) => self.launch(Target {
                application,
                action: action.map(str::to_owned),
            }),
            None => {
                tracing::warn!(target: "canopa_shell::launcher", %id, "desktop application is no longer available");
                Task::none()
            }
        }
    }

    /// Follows a launch the caller performs. The name it returns goes with the
    /// spawn, so the `--app-scope` helper can report how the launch ended.
    pub(super) fn begin_launch(&mut self, target: Target) -> (String, Task<Message>) {
        if self.launches.reported.as_ref() == Some(&target.application.id) {
            self.launches.reported = None;
            self.notices.clear(NoticeSlot::Launch);
        }
        let launch = app_scope::random_suffix();
        self.launches.pending.push(Pending {
            launch: launch.clone(),
            target,
            windows: self.niri.state().windows.keys().copied().collect(),
        });
        self.refresh_taskbar();
        let timed_out = Event::TimedOut {
            launch: launch.clone(),
        };
        let follow = Task::future(async move {
            tokio::time::sleep(app_scope::WATCH).await;
            Message::Launch(timed_out)
        });
        (launch, follow)
    }

    /// Stops following `launch`, which is `None` once its window opened.
    pub(super) fn end_launch(&mut self, launch: &str) -> Option<Target> {
        let position = (self.launches.pending.iter()).position(|other| other.launch == launch)?;
        let ended = self.launches.pending.remove(position);
        self.refresh_taskbar();
        Some(ended.target)
    }

    pub(super) fn handle_launch_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Refused { launch, error } => {
                tracing::warn!(target: "canopa_shell::launcher", %error, "application launch failed");
                if let Some(target) = self.end_launch(&launch) {
                    self.report_launch(target, crate::notice::sanitize(&error, 200));
                }
            }
            Event::TimedOut { launch } => {
                self.end_launch(&launch);
            }
        }
        Task::none()
    }

    /// The `--app-scope` helper saw the application exit.
    pub(super) fn handle_launch_ending(&mut self, launch: &str, ending: Ending) {
        if let Some(target) = self.end_launch(launch)
            && ending == Ending::Failed
        {
            self.report_launch(target, fl!("shell-launch-exited"));
        }
    }

    fn report_launch(&mut self, target: Target, body: String) {
        let application = &target.application;
        self.launches.reported = Some(application.id.clone());
        self.notices.show(
            NoticeSlot::Launch,
            Notice {
                summary: fl!("shell-launch-failed", name = application.name.clone()),
                body,
                persistent: false,
                source: Some(Source {
                    name: application.name.clone(),
                    icon: application.icon.clone().unwrap_or_default(),
                    desktop_entry: application.id.trim_end_matches(".desktop").to_owned(),
                }),
                actions: vec![NoticeAction::Launch(Box::new(target))],
            },
        );
    }

    /// Forgets the launches whose window opened. Called with every new window list.
    pub(super) fn settle_launches(&mut self) {
        if self.launches.pending.is_empty() {
            return;
        }
        let applications = super::taskbar::applications();
        let windows = &self.niri.state().windows;
        self.launches.pending.retain(|launch| {
            !(windows.values()).any(|window| launch.opened(window, &applications))
        });
    }
}

/// The entry from the catalog read when the launcher opened, so the launch is
/// the row the person chose, without a rescan.
pub(super) fn installed(id: &str) -> Option<DesktopApplication> {
    super::taskbar::applications()
        .iter()
        .find(|app| app.id == id)
        .cloned()
}

/// Hands `target` to the session, with the activation token of the key or click.
#[cfg(not(test))]
pub(super) async fn start(
    target: &Target,
    launch: &str,
    token: Option<String>,
) -> std::io::Result<()> {
    let application = &target.application;
    match &target.action {
        Some(action) => {
            crate::command::launch_desktop_action(application, action, token, launch).await
        }
        None => crate::command::spawn_desktop_application(application, token, launch).await,
    }
    .map(|_| ())
}

// Unit tests never start the host's applications.
#[cfg(test)]
pub(super) async fn start(_: &Target, _: &str, _: Option<String>) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;
