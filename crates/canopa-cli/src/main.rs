//! Product configuration operations delegate schema checks to the owning executables.
#[macro_use]
mod i18n;
use canopa_config::{Component, Format, MAX_BYTES, Request};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Parser)]
#[command(name = "canopa", version, about = "Canopa desktop tools")]
struct Cli {
    #[command(subcommand)]
    command: Operation,
}
#[derive(Subcommand)]
enum Operation {
    /// Open Canopa Settings for devices, appearance, system and desktop preferences.
    #[command(disable_help_flag = true)]
    Settings {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Select a part of the screen, draw on it, then copy or save it.
    #[command(disable_help_flag = true)]
    Screenshot {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Wallpaper daemon and live image controls.
    #[command(disable_help_flag = true)]
    Wallpaper {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Secure session lock; pass preview or --help for rendering tools.
    #[command(disable_help_flag = true)]
    Lock {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Graphical greetd login interface and preview tools.
    #[command(disable_help_flag = true)]
    Greeter {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Graphical polkit authentication agent and preview tools.
    #[command(disable_help_flag = true)]
    Polkit {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// GnuPG PIN/passphrase dialog and preview tools.
    #[command(disable_help_flag = true)]
    Pinentry {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Lock, turn off the displays and suspend while nobody uses the computer.
    #[command(disable_help_flag = true)]
    Idle {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Warmer display colors: on, off, toggle or status.
    #[command(disable_help_flag = true)]
    NightLight {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Check or migrate the Canopa configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}
#[derive(Subcommand)]
enum ConfigCommand {
    /// Check all owning schemas. With no file, use the normal discovery order.
    Check {
        /// Shared Canopa file (never interpreted as a legacy file).
        #[arg(long)]
        file: Option<PathBuf>,
        /// Print local schema diagnostics, which may include configuration contents.
        #[arg(long)]
        show_source: bool,
    },
    /// Wrap explicit legacy sources, check all schemas, then create a new file.
    /// Omitting a component uses its embedded defaults. Existing files are never replaced.
    Migrate {
        #[arg(long)]
        shell: Option<PathBuf>,
        #[arg(long)]
        notifications: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
    },
}

/// The command line with its descriptions in the person's language; the
/// derive's doc comments are the English source.
fn localized_command() -> clap::Command {
    Cli::command()
        .about(fl!("cli-about"))
        .mut_subcommand("settings", |c| c.about(fl!("cli-settings-about")))
        .mut_subcommand("screenshot", |c| c.about(fl!("cli-screenshot-about")))
        .mut_subcommand("wallpaper", |c| c.about(fl!("cli-wallpaper-about")))
        .mut_subcommand("lock", |c| c.about(fl!("cli-lock-about")))
        .mut_subcommand("greeter", |c| c.about(fl!("cli-greeter-about")))
        .mut_subcommand("polkit", |c| c.about(fl!("cli-polkit-about")))
        .mut_subcommand("pinentry", |c| c.about(fl!("cli-pinentry-about")))
        .mut_subcommand("idle", |c| c.about(fl!("cli-idle-about")))
        .mut_subcommand("night-light", |c| c.about(fl!("cli-night-light-about")))
        .mut_subcommand("config", |c| {
            c.about(fl!("cli-config-about"))
                .mut_subcommand("check", |c| {
                    c.about(fl!("cli-config-check-about"))
                        .mut_arg("file", |a| a.help(fl!("cli-config-check-file")))
                        .mut_arg("show_source", |a| {
                            a.help(fl!("cli-config-check-show-source"))
                        })
                })
                .mut_subcommand("migrate", |c| {
                    c.about(fl!("cli-config-migrate-about"))
                        .long_about(fl!("cli-config-migrate-long-about"))
                })
        })
}

fn main() {
    canopa_i18n::init();
    let cli = Cli::from_arg_matches(&localized_command().get_matches())
        .unwrap_or_else(|error| error.exit());
    if let Err(error) = run(cli) {
        eprintln!("canopa: {error:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Operation::Settings { args } => return companion("canopa-settings", args),
        Operation::Screenshot { args } => return companion("canopa-screenshot", args),
        Operation::Idle { args } => return companion("canopa-idle", args),
        Operation::NightLight { args } => return companion("canopa-night-light", args),
        Operation::Wallpaper { args } => return companion("canopa-wallpaper", args),
        Operation::Lock { args } => return companion("canopa-lock", args),
        Operation::Greeter { args } => return companion("canopa-greeter", args),
        Operation::Polkit { args } => return companion("canopa-polkit", args),
        Operation::Pinentry { args } => return companion("canopa-pinentry", args),
        Operation::Config {
            command: ConfigCommand::Check { file, show_source },
        } => {
            let request = file.map(Request::common).unwrap_or(Request::Discover);
            anyhow::ensure!(check(&request, show_source)?, fl!("cli-check-failed"));
        }
        Operation::Config {
            command:
                ConfigCommand::Migrate {
                    shell,
                    notifications,
                    output,
                },
        } => {
            anyhow::ensure!(
                shell.is_some() || notifications.is_some(),
                fl!("cli-migrate-no-source")
            );
            // No source rewriting: wrapping preserves comments and relative path semantics.
            let mut text = String::from("schema-version 1\n");
            for (component, path) in [
                (Component::Shell, shell),
                (Component::Notifications, notifications),
            ] {
                if let Some(path) = path {
                    let source = canopa_config::read(&path)?;
                    // Parsing as legacy before wrapping rejects a file that could escape its block.
                    canopa_config::parse_kdl(&source)?;
                    text.push_str(component.namespace());
                    text.push_str(" {\n");
                    text.push_str(source.trim_start_matches('\u{feff}'));
                    text.push_str("\n}\n");
                }
            }
            anyhow::ensure!(text.len() <= MAX_BYTES, fl!("cli-migrate-too-large"));
            let mut snapshot = tempfile::NamedTempFile::new()?;
            snapshot.write_all(text.as_bytes())?;
            anyhow::ensure!(
                check(&Request::common(snapshot.path()), false)?,
                fl!("cli-migrate-rejected")
            );
            install_new(&output, text.as_bytes())?;
            println!(
                "{}",
                fl!("cli-migrate-created", path = output.display().to_string())
            );
        }
    }
    Ok(())
}

fn companion(name: &str, args: Vec<std::ffi::OsString>) -> anyhow::Result<()> {
    let executable = std::env::current_exe()?;
    let path = executable
        .parent()
        .ok_or_else(|| anyhow::anyhow!(fl!("cli-no-installation-directory")))?
        .join(name);
    use std::os::unix::process::CommandExt;
    // Replace the forwarding CLI so resident companions have one process lifetime.
    Err(Command::new(path).args(args).exec().into())
}

/// Read each selected file once for this invocation. All owners see the same common bytes.
fn check(request: &Request, show_source: bool) -> anyhow::Result<bool> {
    let mut snapshots = HashMap::new();
    let mut valid = true;
    for component in [
        Component::Shell,
        Component::Notifications,
        Component::Files,
        Component::Wallpaper,
        Component::Lockscreen,
        Component::Greeter,
        Component::Polkit,
        Component::Pinentry,
        Component::NightLight,
        Component::Idle,
    ] {
        let result = check_component(request, component, show_source, &mut snapshots);
        match result {
            Ok(report) => {
                valid &= report.get("error").is_none();
                println!("{report}");
            }
            Err(error) => {
                valid = false;
                // All shared intake errors are content-free. Operational errors don't include config text.
                let diagnostic = match error.downcast_ref::<canopa_config::Diagnostic>() {
                    Some(diagnostic) => serde_json::to_value(diagnostic)?,
                    None => serde_json::json!({"code": "validator", "message": error.to_string()}),
                };
                println!(
                    "{}",
                    serde_json::json!({"component": component, "error": diagnostic})
                );
            }
        }
    }
    Ok(valid)
}

struct ValidationSnapshot {
    main: tempfile::NamedTempFile,
    _directory: tempfile::TempDir,
    fingerprint: String,
    theme: Option<canopa_config::ThemeSource>,
    combined_fingerprint: Option<String>,
    reference_length_delta: isize,
}
impl ValidationSnapshot {
    fn restore_offset(&self, report: &mut serde_json::Value) {
        let Some(theme) = &self.theme else { return };
        let Some(error) = report.get_mut("error") else {
            return;
        };
        if error.get("source").and_then(|s| s.as_str()) == Some("theme") {
            return;
        }
        if let Some(offset) = error.get("offset").and_then(|v| v.as_u64()) {
            let replacement_end = theme.reference_span.end as isize + self.reference_length_delta;
            if offset as isize >= replacement_end {
                error["offset"] =
                    serde_json::json!((offset as isize - self.reference_length_delta) as usize);
            } else if offset as usize >= theme.reference_span.start {
                error["offset"] = serde_json::json!(theme.reference_span.start);
            }
        }
    }
    fn capture(path: &Path, format: Format) -> anyhow::Result<Self> {
        let text = canopa_config::read(path)?;
        let theme = if format == Format::CanopaV1 {
            match canopa_config::capture_theme(&text, Some(path)) {
                Ok(theme) => theme,
                // A malformed main document has no usable theme reference. Keep
                // its bytes for the owners, including their opt-in source diagnostics.
                Err(error) if error.code == canopa_config::Code::Syntax => None,
                Err(error) => return Err(error.into()),
            }
        } else {
            None
        };
        let directory = tempfile::tempdir()?;
        let mut captured_text = text.clone();
        if let Some(theme) = &theme {
            std::fs::write(directory.path().join("t"), theme.text.as_bytes())?;
            // A one-character relative path cannot inflate a valid source past
            // the combined input budget. Both files live in the private snapshot.
            captured_text = theme.snapshot_text(&text, Path::new("t"));
        }
        let mut main = tempfile::NamedTempFile::new_in(directory.path())?;
        main.write_all(captured_text.as_bytes())?;
        Ok(Self {
            main,
            _directory: directory,
            reference_length_delta: captured_text.len() as isize - text.len() as isize,
            fingerprint: canopa_config::fingerprint(&text),
            combined_fingerprint: theme.as_ref().map(|t| t.combined_fingerprint(&text)),
            theme,
        })
    }
}

fn check_component(
    request: &Request,
    component: Component,
    show_source: bool,
    snapshots: &mut HashMap<PathBuf, ValidationSnapshot>,
) -> anyhow::Result<serde_json::Value> {
    let resolved = request.resolve(component)?;
    let mut command = validator(component)?;
    let mut original_path = None;
    match &resolved {
        Request::File { path, format } => {
            if !snapshots.contains_key(path) {
                snapshots.insert(path.clone(), ValidationSnapshot::capture(path, *format)?);
            }
            let snapshot = &snapshots[path];
            original_path = Some(path);
            command
                .arg(match format {
                    Format::CanopaV1 => "--canopa-config",
                    Format::Legacy => "--config",
                })
                .arg(snapshot.main.path());
        }
        Request::Defaults => {
            command.arg("--defaults");
        }
        Request::Discover => unreachable!(),
    }
    if show_source {
        command.arg("--show-source");
    }
    let output = command
        .output()
        .map_err(|_| anyhow::anyhow!(fl!("cli-validator-cannot-run")))?;
    if show_source {
        if let Some(path) = original_path {
            eprintln!(
                "{}",
                fl!(
                    "cli-show-source-copy",
                    component = component.namespace(),
                    path = path.display().to_string()
                )
            );
        }
        std::io::stderr().write_all(&output.stderr)?;
    }
    let mut report: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| anyhow::anyhow!(fl!("cli-validator-invalid-report")))?;
    anyhow::ensure!(
        report.get("component") == Some(&serde_json::to_value(component)?),
        fl!("cli-validator-wrong-owner")
    );
    anyhow::ensure!(
        output.status.success() == report.get("error").is_none(),
        fl!("cli-validator-inconsistent")
    );
    if let Some(path) = original_path {
        snapshots[path].restore_offset(&mut report);
        if let Some(source) = report.get_mut("source") {
            source["path"] = serde_json::to_value(path)?;
            let snapshot = &snapshots[path];
            source["fingerprint"] = serde_json::to_value(&snapshot.fingerprint)?;
            if let Some(theme) = &snapshot.theme {
                source["dependencies"] = serde_json::json!([{ "path": theme.path, "fingerprint": canopa_config::fingerprint(&theme.text) }]);
                source["combined_fingerprint"] =
                    serde_json::to_value(&snapshot.combined_fingerprint)?;
            }
        }
        report["path"] = serde_json::to_value(path)?;
    }
    Ok(report)
}

fn validator(component: Component) -> anyhow::Result<Command> {
    // Resolve sibling executables, keeping validation on the same installed release.
    let executable = std::env::current_exe()?;
    let sibling = executable
        .parent()
        .ok_or_else(|| anyhow::anyhow!(fl!("cli-no-installation-directory")))?
        .join(match component {
            Component::Shell => "canopa-shell",
            Component::Notifications => "canopa-notify",
            Component::Files => "canopa-files",
            Component::Wallpaper => "canopa-wallpaper",
            Component::Lockscreen => "canopa-lock",
            Component::Greeter => "canopa-greeter",
            Component::Polkit => "canopa-polkit",
            Component::Pinentry => "canopa-pinentry",
            Component::NightLight => "canopa-night-light",
            Component::Idle => "canopa-idle",
        });
    anyhow::ensure!(sibling.is_file(), fl!("cli-install-all-executables"));
    let mut command = Command::new(sibling);
    command.arg(match component {
        Component::Shell => "--check-config",
        Component::Notifications
        | Component::Wallpaper
        | Component::Lockscreen
        | Component::Greeter
        | Component::Polkit
        | Component::Pinentry
        | Component::NightLight
        | Component::Idle => "check-config",
        Component::Files => "--check-config",
    });
    Ok(command)
}

fn install_new(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let path = std::path::absolute(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!(fl!("cli-output-no-parent")))?;
    // Require an existing directory: the command only creates the requested file.
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(bytes)?;
    pending.as_file().sync_all()?;
    pending
        .persist_noclobber(&path)
        .map_err(|_| anyhow::anyhow!(fl!("cli-output-exists")))?;
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn validation_snapshot_captures_main_and_theme_before_either_consumer_runs() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.kdl");
        let theme = directory.path().join("theme.kdl");
        let main = "schema-version 1\nappearance { theme \"theme.kdl\"; }\n";
        std::fs::write(&path, main).unwrap();
        std::fs::write(&theme, "palette { accent \"#123456\"; }\n").unwrap();
        let snapshot = ValidationSnapshot::capture(&path, Format::CanopaV1).unwrap();
        std::fs::write(&path, "invalid").unwrap();
        std::fs::remove_file(&theme).unwrap();
        for consumer in [Component::Shell, Component::Notifications, Component::Files] {
            let document =
                canopa_config::Document::load(&Request::common(snapshot.main.path()), consumer, "")
                    .unwrap();
            let accent = document.appearance().palette().accent;
            assert_eq!((accent.0, accent.1, accent.2), (18, 52, 86));
        }
        assert_eq!(snapshot.fingerprint, canopa_config::fingerprint(main));
        assert_eq!(snapshot.theme.as_ref().unwrap().path, theme);
        assert!(snapshot.combined_fingerprint.is_some());
    }

    #[test]
    fn captured_theme_reference_preserves_original_main_error_offsets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.kdl");
        let source = "schema-version 1\nappearance { theme \"long-theme-name.kdl\"; typography { body-size -1; }; }\n";
        std::fs::write(&path, source).unwrap();
        std::fs::write(dir.path().join("long-theme-name.kdl"), "").unwrap();
        let direct = canopa_config::Document::load(&Request::common(&path), Component::Shell, "")
            .unwrap_err();
        let snapshot = ValidationSnapshot::capture(&path, Format::CanopaV1).unwrap();
        let captured = canopa_config::Document::load(
            &Request::common(snapshot.main.path()),
            Component::Shell,
            "",
        )
        .unwrap_err();
        assert_ne!(direct.offset, captured.offset);
        let mut report = serde_json::json!({"error":captured});
        snapshot.restore_offset(&mut report);
        assert_eq!(report["error"]["offset"], serde_json::json!(direct.offset));
        report["error"]["source"] = serde_json::json!("theme");
        let unchanged = report.clone();
        snapshot.restore_offset(&mut report);
        assert_eq!(report, unchanged);
    }

    #[test]
    fn messages_and_help_follow_the_language() {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        struct Restore(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
        impl Drop for Restore {
            fn drop(&mut self) {
                canopa_i18n::select(canopa_i18n::Selection::default());
            }
        }
        let english = localized_command();
        assert_eq!(
            english.get_about().unwrap().to_string(),
            "Canopa desktop tools"
        );
        let (message, about) = {
            let _restore = Restore(SERIAL.lock().unwrap_or_else(|p| p.into_inner()));
            canopa_i18n::select(canopa_i18n::Selection {
                languages: canopa_i18n::negotiate(&["fr".parse().unwrap()]),
                time: "fr".parse().unwrap(),
                numbers: "fr".parse().unwrap(),
                pseudo: false,
            });
            let command = localized_command();
            let check = command
                .find_subcommand("config")
                .and_then(|config| config.find_subcommand("check"))
                .unwrap();
            (
                fl!("cli-check-failed"),
                check.get_about().unwrap().to_string(),
            )
        };
        assert_eq!(message, "la vérification de la configuration a échoué");
        assert!(about.starts_with("Vérifier"), "{about}");
        localized_command().debug_assert();
    }

    #[test]
    fn migration_install_never_clobbers_and_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("config.kdl");
        install_new(&output, b"original").unwrap();
        assert_eq!(
            std::fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(install_new(&output, b"replacement").is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"original");
    }
}
