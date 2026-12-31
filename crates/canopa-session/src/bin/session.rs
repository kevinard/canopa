use anyhow::Result;
use canopa_session::login::{self, Installation};
use clap::Parser;
use std::{path::PathBuf, process::ExitCode};

/// Start a dedicated Canopa systemd user session; never enable host services.
#[derive(Parser)]
#[command(name = "canopa-session", version)]
struct Cli {
    /// Show the session contract without changes.
    #[arg(long)]
    print_command: bool,
    // For tests: the installed files to use.
    #[arg(long, hide = true, default_value = "/usr/lib/canopa/niri")]
    compositor: PathBuf,
    #[arg(
        long,
        hide = true,
        default_value = "/usr/share/canopa/dbus-1/services/org.freedesktop.Notifications.service"
    )]
    notifications: PathBuf,
}

fn main() -> ExitCode {
    canopa_i18n::init();
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("canopa-session: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    if cli.print_command {
        println!("{}", login::contract()?);
        return Ok(ExitCode::SUCCESS);
    }
    let installation = Installation {
        compositor: cli.compositor,
        notifications: cli.notifications,
    };
    let code = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(login::run(&installation))?;
    Ok(code.into())
}
