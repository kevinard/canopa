use anyhow::Result;
use canopa_config::{Component, Request};
use canopa_session::{idle, wayland};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "canopa-idle",
    version,
    about = "Lock, turn off the displays and suspend while nobody uses the computer"
)]
struct Cli {
    /// The logind session, when the user has several.
    #[arg(long, global = true)]
    session: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Follow the idle block of the configuration in the foreground.
    Run {
        #[arg(long)]
        canopa_config: Option<PathBuf>,
    },
    /// Lock, wait for the compositor to confirm it, then suspend.
    Suspend,
    /// Hold the idle actions off until `resume`, or for some minutes.
    Pause {
        #[arg(value_parser = clap::value_parser!(u32).range(1..=10_080))]
        minutes: Option<u32>,
    },
    /// Let the idle actions happen again.
    Resume,
    /// Pause or resume, whichever it is not.
    Toggle,
    /// Print active, paused or inhibited.
    Status,
    /// Validate the idle namespace without connecting to Wayland.
    CheckConfig {
        #[arg(long, conflicts_with = "defaults")]
        canopa_config: Option<PathBuf>,
        #[arg(long)]
        defaults: bool,
        #[arg(long)]
        show_source: bool,
    },
}

fn main() {
    canopa_i18n::init();
    if let Err(error) = run(Cli::parse()) {
        eprintln!("canopa-idle: {error:#}");
        std::process::exit(1);
    }
}

fn request(path: Option<PathBuf>) -> Request {
    path.map_or(Request::Discover, Request::common)
}

fn run(Cli { session, command }: Cli) -> Result<()> {
    if let Command::CheckConfig {
        canopa_config,
        defaults,
        show_source,
    } = command
    {
        let request = if defaults {
            Request::Defaults
        } else {
            request(canopa_config)
        };
        let loaded = idle::load(&request).map(|(_, document)| document);
        return wayland::report_config(Component::Idle, loaded, show_source);
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let state = match command {
                Command::Run { canopa_config } => {
                    return idle::run(request(canopa_config), session.as_deref()).await;
                }
                Command::Suspend => return idle::suspend(session.as_deref()).await,
                Command::Pause { minutes } => idle::pause(minutes.map(|m| m * 60)).await?,
                Command::Resume => idle::resume().await?,
                Command::Toggle => idle::toggle().await?,
                Command::Status => idle::status().await?,
                Command::CheckConfig { .. } => unreachable!("handled above"),
            };
            println!("{}", state.name());
            Ok(())
        })
}
