//! Assistive programs that Canopa does not include: the Orca screen reader and
//! the Squeekboard on-screen keyboard. Each runs as a user service that Canopa
//! ships; enabling it starts it now and at each login.
use crate::storage::command;
use anyhow::Result;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assistant {
    ScreenReader,
    ScreenKeyboard,
}

/// What Settings can do with an [`Assistant`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    /// Canopa's user services are not installed, as in a development build.
    NoService,
    Installed {
        enabled: bool,
    },
}

impl Assistant {
    pub const ALL: [Self; 2] = [Self::ScreenReader, Self::ScreenKeyboard];

    pub fn program(self) -> &'static str {
        match self {
            Self::ScreenReader => "orca",
            Self::ScreenKeyboard => "squeekboard",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::ScreenReader => "canopa-screen-reader.service",
            Self::ScreenKeyboard => "canopa-screen-keyboard.service",
        }
    }

    /// Asks the user service manager, so this belongs on a worker thread.
    pub fn status(self) -> Status {
        let installed = std::env::var_os("PATH").is_some_and(|directories| {
            std::env::split_paths(&directories)
                .any(|directory| Path::new(&directory).join(self.program()).is_file())
        });
        if !installed {
            return Status::NotInstalled;
        }
        let state = systemctl(&["show", "--property=UnitFileState", "--value", self.unit()]);
        match state.as_deref().map(str::trim) {
            Ok("enabled") => Status::Installed { enabled: true },
            Ok("disabled") => Status::Installed { enabled: false },
            _ => Status::NoService,
        }
    }

    /// Starts the program now and at each login, or stops it.
    pub fn enable(self, enabled: bool) -> Result<()> {
        let action = if enabled { "enable" } else { "disable" };
        systemctl(&[action, "--now", self.unit()]).map(drop)
    }
}

fn systemctl(arguments: &[&str]) -> Result<String> {
    let arguments: Vec<String> = std::iter::once("--user")
        .chain(arguments.iter().copied())
        .map(str::to_owned)
        .collect();
    command("systemctl", &arguments)
}
