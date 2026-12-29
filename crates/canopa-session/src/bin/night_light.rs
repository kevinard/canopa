use anyhow::Result;
use canopa_config::{Component, Request};
use canopa_session::{night_light, wayland};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "canopa-night-light",
    version,
    about = "Warmer display colors in the evening"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Follow the night-light block of the configuration in the foreground.
    Run {
        #[arg(long)]
        canopa_config: Option<PathBuf>,
    },
    /// Turn Night light on until the schedule's next change.
    On,
    /// Turn Night light off until the schedule's next change.
    Off,
    /// Turn Night light on or off, whichever it is not.
    Toggle,
    /// Print the state as JSON. Times are Unix seconds.
    Status,
    /// Validate the night-light namespace without connecting to Wayland.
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
    if let Err(error) = run(Cli::parse().command) {
        eprintln!("canopa-night-light: {error:#}");
        std::process::exit(1);
    }
}

fn request(path: Option<PathBuf>) -> Request {
    path.map_or(Request::Discover, Request::common)
}

fn run(command: Command) -> Result<()> {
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
        let loaded = night_light::load(&request).map(|(_, document)| document);
        return wayland::report_config(Component::NightLight, loaded, show_source);
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let status = match command {
                Command::Run { canopa_config } => {
                    return night_light::run(request(canopa_config)).await;
                }
                Command::On => night_light::switch(Some(true)).await?,
                Command::Off => night_light::switch(Some(false)).await?,
                Command::Toggle => night_light::switch(None).await?,
                Command::Status => night_light::status().await?,
                Command::CheckConfig { .. } => unreachable!("handled above"),
            };
            println!(
                "{}",
                serde_json::json!({
                    "supported": status.supported,
                    "active": status.active,
                    "until": status.until,
                    "period": status.period,
                })
            );
            Ok(())
        })
}
