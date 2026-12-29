use anyhow::Result;
use canopa_settings::{
    Page,
    registry::{self, Target},
    session::Paths,
    storage::Snapshot,
};
use clap::{
    Parser, Subcommand,
    builder::{PossibleValue, PossibleValuesParser, TypedValueParser},
};
use std::io::Write;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Canopa desktop settings",
    args_conflicts_with_subcommands = true
)]
struct Cli {
    /// Open the settings window at this page. A running window switches to it.
    #[arg(value_name = "PAGE", value_parser = page_parser())]
    target: Option<Target>,
    /// The same as PAGE.
    #[arg(long, value_name = "PAGE", value_parser = page_parser(), conflicts_with = "target")]
    page: Option<Target>,
    /// Open Displays with a saved layout selected for review. It opens
    /// Displays, so it cannot be combined with the Network options.
    #[arg(long, value_name = "NAME", conflicts_with_all = ["network", "security", "view"])]
    display_profile: Option<String>,
    /// Open Network at this Wi-Fi network.
    #[arg(long, value_name = "SSID")]
    network: Option<String>,
    /// The security of --network, to tell apart networks sharing a name.
    #[arg(long, value_name = "SECURITY", requires = "network", value_parser = ["open", "personal", "enterprise"])]
    security: Option<String>,
    /// How to show --network: its details or its join form in the list; or
    /// `hidden`, the form that joins a hidden network (no --network needed).
    #[arg(long, value_name = "VIEW", value_parser = ["details", "join", "hidden"])]
    view: Option<String>,
    #[command(subcommand)]
    command: Option<Operation>,
}
/// Page and section ids from the registry; hidden pages are accepted but not listed.
fn page_parser() -> impl TypedValueParser<Value = Target> {
    PossibleValuesParser::new(
        registry::PAGES
            .iter()
            .map(|entry| PossibleValue::new(entry.id).hide(entry.hidden))
            .chain(
                registry::SECTIONS
                    .iter()
                    .map(|section| PossibleValue::new(section.id)),
            ),
    )
    .map(|id| id.parse().expect("the parser lists registry ids"))
}
#[derive(Subcommand)]
enum Operation {
    /// Initialize a separate Canopa compositor configuration without replacing files.
    InitSession {
        #[arg(long)]
        directory: Option<PathBuf>,
        #[arg(long)]
        defaults_file: Option<PathBuf>,
    },
    /// Validate the Canopa compositor configuration without changing the session.
    Check {
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Print connected monitor information as JSON.
    Outputs,
    /// Print the visible pages as JSON, in sidebar order, for launchers.
    Pages,
    /// Apply a JSON input-settings document in the current Canopa session.
    ApplyInput {
        #[arg(long)]
        file: PathBuf,
    },
    /// Show the first session's setup: language, keyboard, network, time zone,
    /// privacy and appearance.
    Setup,
    #[command(hide = true)]
    DisplayGuard {
        #[arg(long)]
        profile: Option<String>,
        #[arg(long, requires = "profile")]
        automatic: bool,
    },
    #[command(hide = true)]
    WatchDisplayProfiles,
    /// Label each display with the number Displays gives it, reading the
    /// labels from standard input until it closes.
    #[command(hide = true)]
    IdentifyDisplays,
}
/// `{"pages":[{"id","title","description","icon","keywords"}]}`, the same
/// registry entries the sidebar, search and D-Bus `Pages` use, then the
/// sections with an id of their own, in the
/// selected language; keywords also list the English ones.
fn pages_json() -> serde_json::Value {
    let pages: Vec<_> = registry::navigation()
        .into_iter()
        .map(|entry| {
            serde_json::json!({
                "id": entry.id,
                "title": entry.title(),
                "description": entry.description(),
                "icon": entry.icon,
                // The Shell's launcher accepts up to 32 keywords a page.
                "keywords": entry.search_keywords(32),
            })
        })
        .chain(registry::SECTIONS.iter().map(|section| {
            serde_json::json!({
                "id": section.id,
                "title": section.title(),
                "description": section.description(),
                "icon": section.page.entry().icon,
                "keywords": section.keywords,
            })
        }))
        .collect();
    serde_json::json!({ "pages": pages })
}
fn main() {
    canopa_i18n::init();
    if let Err(error) = run() {
        eprintln!("canopa-settings: {error:#}");
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    let mut cli = Cli::parse();
    let target = cli.target.take().or(cli.page);
    let page = target.map(|target| target.page);
    anyhow::ensure!(
        page.is_none() || cli.command.is_none(),
        "a page is only available when opening the settings window"
    );
    anyhow::ensure!(
        cli.display_profile.is_none() || page.is_none_or(|page| page == Page::Displays),
        "--display-profile opens the Displays page"
    );
    let hidden = cli.view.as_deref() == Some("hidden");
    anyhow::ensure!(
        (cli.network.is_none() && !hidden) || page.is_none_or(|page| page == Page::Network),
        "--network and --view hidden open the Network page"
    );
    // An empty name is no name, as over D-Bus; it still asks for Network.
    let network_page = cli.network.is_some() || hidden;
    cli.network = cli.network.take().filter(|network| !network.is_empty());
    // The same rule as D-Bus `OpenPage`.
    canopa_settings::instance::check_network_view(
        cli.network.is_some(),
        cli.view
            .as_deref()
            .map(canopa_settings::network::model::View::parse),
    )
    .map_err(anyhow::Error::msg)?;
    match cli.command {
        Some(Operation::InitSession {
            directory,
            defaults_file,
        }) => {
            let paths = match directory {
                Some(directory) => Paths { directory },
                None => {
                    let paths = Paths::discover()?;
                    // The setup must never prevent logging in.
                    if let Err(error) = canopa_settings::setup::prepare(&paths) {
                        eprintln!("canopa-settings: the setup was not prepared: {error:#}");
                    }
                    paths
                }
            };
            paths.initialize(defaults_file.as_deref())?;
            // Shortcut changes must never prevent logging in: keep the last
            // valid files and report why they were not updated.
            match canopa_settings::shortcuts::refresh(
                &paths,
                defaults_file.as_deref(),
                canopa_settings::niri::validate,
            ) {
                Ok(Some(change)) => eprintln!("canopa-settings: {change}"),
                Ok(None) => {}
                Err(error) => {
                    eprintln!("canopa-settings: keyboard shortcuts were not updated: {error:#}")
                }
            }
            // Keep the previous compositor appearance if regeneration fails.
            if let Err(error) =
                canopa_settings::titlebar::appearance(&paths).and_then(|appearance| {
                    canopa_settings::titlebar::refresh(
                        &paths,
                        &appearance,
                        canopa_settings::niri::validate,
                    )
                })
            {
                eprintln!("canopa-settings: the compositor appearance was not updated: {error:#}");
            }
            canopa_settings::niri::validate(&paths.niri())?;
            println!("{}", paths.niri().display());
        }
        Some(Operation::Check { directory }) => {
            let paths = directory
                .map(|directory| Paths { directory })
                .map(Ok)
                .unwrap_or_else(Paths::discover)?;
            canopa_settings::niri::validate(&paths.niri())?;
        }
        Some(Operation::Pages) => println!("{}", pages_json()),
        Some(Operation::Outputs) => println!(
            "{}",
            serde_json::to_string(&canopa_settings::niri::Client::discover()?.outputs()?)?
        ),
        Some(Operation::ApplyInput { file }) => {
            let paths = Paths::discover()?;
            anyhow::ensure!(paths.active(), "input settings require the Canopa session");
            let value: canopa_settings::input::Input =
                serde_json::from_slice(&canopa_file::read_bounded(&file, 16384)?)?;
            let source = Snapshot::load(paths.input())?;
            canopa_settings::input::apply(&paths, &source, &value)?;
        }
        Some(Operation::DisplayGuard { profile, automatic }) => {
            if let Err(error) = canopa_settings::display::guard(profile.as_deref(), automatic) {
                let _ = writeln!(
                    std::io::stdout(),
                    "{}",
                    serde_json::json!({"state":"error", "message":format!("{error:#}")})
                );
                return Err(error);
            }
        }
        Some(Operation::WatchDisplayProfiles) => canopa_settings::profile_watch::run()?,
        Some(Operation::Setup) => {
            #[cfg(feature = "desktop")]
            {
                canopa_settings::ui::run_setup()?;
                canopa_settings::setup::finish()?;
            }
            #[cfg(not(feature = "desktop"))]
            anyhow::bail!("this build does not include the desktop interface");
        }
        Some(Operation::IdentifyDisplays) => {
            #[cfg(feature = "desktop")]
            canopa_settings::identify::run()?;
            #[cfg(not(feature = "desktop"))]
            anyhow::bail!("this build does not include the desktop interface");
        }
        None => {
            #[cfg(feature = "desktop")]
            {
                use canopa_settings::{
                    instance::{Claim, Request, claim},
                    network::model::{self, NetworkLink, View},
                };
                // What the running window would refuse is dropped here, so a
                // forward never fails into a second window.
                let request = Request {
                    // A display profile is reviewed on Displays, a network on Network.
                    page: page
                        .or(cli.display_profile.as_ref().map(|_| Page::Displays))
                        .or(network_page.then_some(Page::Network)),
                    section: target.and_then(|target| target.section),
                    display_profile: cli.display_profile,
                    network: cli
                        .network
                        .or(hidden.then(String::new))
                        .map(|ssid| NetworkLink {
                            ssid,
                            security: cli.security.as_deref().and_then(model::parse_security),
                            view: View::parse(cli.view.as_deref().unwrap_or("")),
                        }),
                }
                .sanitized();
                // One window per session: a running one shows the page instead.
                let instance = match claim(&request) {
                    Ok(Claim::Forwarded) => return Ok(()),
                    Ok(Claim::Primary(instance)) => Some(instance),
                    Err(error) => {
                        eprintln!("canopa-settings: opening a separate window: {error:#}");
                        None
                    }
                };
                canopa_settings::ui::run(request, instance)?;
            }
            #[cfg(not(feature = "desktop"))]
            anyhow::bail!("this build does not include the desktop interface");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requested_page_is_explicit_and_does_not_mix_with_operations() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(std::iter::once("canopa-settings").chain(args.iter().copied()))
        };
        let id = |id: &str| Some(id.parse::<Target>().unwrap());
        assert_eq!(parse(&["--page", "input"]).unwrap().page, id("input"));
        assert_eq!(parse(&["power"]).unwrap().target, id("power"));
        let night_light = parse(&["night-light"]).unwrap().target.unwrap();
        assert_eq!(night_light.page, Page::Displays);
        assert_eq!(night_light.section.unwrap().id, registry::NIGHT_LIGHT);
        assert_eq!(
            parse(&["widgets", "--display-profile", "Desk"])
                .unwrap()
                .target,
            id("widgets")
        );
        assert!(parse(&["--page", "unknown"]).is_err());
        assert!(parse(&["unknown"]).is_err());
        assert!(parse(&["power", "--page", "input"]).is_err());
        let network = parse(&["--page", "network", "--network", "Home", "--view", "join"]).unwrap();
        assert_eq!(network.network.as_deref(), Some("Home"));
        assert_eq!(network.view.as_deref(), Some("join"));
        assert!(parse(&["--view", "hidden"]).is_ok());
        use canopa_settings::{instance::check_network_view, network::model::View};
        assert!(check_network_view(false, Some(View::Hidden)).is_ok());
        assert!(check_network_view(true, Some(View::Hidden)).is_err());
        assert!(check_network_view(false, Some(View::Join)).is_err());
        assert!(check_network_view(true, Some(View::Details)).is_ok());
        // One page per launch: a display profile opens Displays, a network
        // Network, never both (the running window would refuse it).
        assert!(parse(&["--display-profile", "Desk", "--network", "Home"]).is_err());
        assert!(parse(&["--display-profile", "Desk", "--view", "hidden"]).is_err());
        assert!(parse(&["--network", "Home", "--view", "sideways"]).is_err());
        let secured =
            parse(&["--network=eduroam", "--security=enterprise", "--view=join"]).unwrap();
        assert_eq!(secured.security.as_deref(), Some("enterprise"));
        assert!(parse(&["--security", "open"]).is_err());
        assert!(parse(&["--page", "power", "outputs"]).is_err());
        // Operations remain subcommands, not page ids.
        assert!(matches!(
            parse(&["outputs"]).unwrap().command,
            Some(Operation::Outputs)
        ));
        assert!(parse(&["check", "power"]).is_err());
        assert!(matches!(
            parse(&["pages"]).unwrap().command,
            Some(Operation::Pages)
        ));
    }

    #[test]
    fn pages_list_the_visible_registry_in_sidebar_order() {
        let json = pages_json();
        let pages = json["pages"].as_array().unwrap();
        let ids: Vec<_> = pages
            .iter()
            .map(|page| page["id"].as_str().unwrap())
            .collect();
        let sections = registry::SECTIONS.iter().map(|section| section.id);
        assert_eq!(ids, registry::ids().chain(sections).collect::<Vec<_>>());
        let displays = pages.iter().find(|page| page["id"] == "displays").unwrap();
        assert_eq!(displays["title"], Page::Displays.title());
        assert!(
            displays["keywords"]
                .as_array()
                .is_some_and(|k| !k.is_empty())
        );
    }
}
