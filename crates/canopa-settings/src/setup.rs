//! A new user's first Canopa session: what `init-session` prepares before the
//! compositor starts, and what `canopa-settings setup` leaves behind. The
//! setup itself is the Settings window in `ui/setup.rs`.
use crate::{input::Input, region, session::Paths};
use anyhow::{Context, Result};
use canopa_services::locale::{self, SystemLocale};
use std::path::PathBuf;

/// `canopa-setup.service` runs while this file exists.
fn marker() -> Result<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| Some(absolute("HOME")?.join(".local/state")))
        .map(|state| state.join("canopa/setup-pending"))
        .context("there is no state folder")
}

/// Before the session files are created: without a compositor configuration
/// this is the user's first session, so ask for the setup and start with the
/// computer's keyboard layout, which the user needs to answer it.
pub fn prepare(paths: &Paths) -> Result<()> {
    if paths.niri().exists() {
        return Ok(());
    }
    if let Some(input) = system_locale().and_then(|system| system_input(&system)) {
        std::fs::create_dir_all(&paths.directory)?;
        crate::session::create(&paths.input(), &input.text()?)?;
    }
    let marker = marker()?;
    std::fs::create_dir_all(marker.parent().expect("a file in a folder"))?;
    std::fs::write(marker, "")?;
    Ok(())
}

/// What localed reports; `None` when it does not answer in time.
fn system_locale() -> Option<SystemLocale> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?
        .block_on(async {
            let connection = canopa_services::bus::system().await.ok()?;
            locale::read(&connection).await.ok()
        })
}

/// The computer's keyboard, when it has one that compiles.
fn system_input(system: &SystemLocale) -> Option<Input> {
    let input = Input {
        layouts: system.x11_layout.clone(),
        variants: system.x11_variant.clone(),
        options: system.x11_options.clone(),
        ..Input::default()
    };
    input.validate().is_ok().then_some(input)
}

/// The setup was finished or closed: do not show it again, and give the
/// language and formats chosen in it to what the session starts next.
pub fn finish() -> Result<()> {
    match std::fs::remove_file(marker()?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let variables = region::user_environment(&canopa_config::config_home()?);
    if variables.is_empty() {
        return Ok(());
    }
    let status = std::process::Command::new("dbus-update-activation-environment")
        .arg("--systemd")
        .args(variables)
        .status()?;
    anyhow::ensure!(
        status.success(),
        "dbus-update-activation-environment: {status}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_session_starts_with_the_computers_keyboard() {
        let system = |layout: &str, variant: &str| SystemLocale {
            x11_layout: layout.into(),
            x11_variant: variant.into(),
            ..Default::default()
        };
        let input = system_input(&system("fr", "oss")).unwrap();
        assert_eq!(
            (input.layouts.as_str(), input.variants.as_str()),
            ("fr", "oss")
        );
        // Nothing set, or nothing usable: Canopa's own default applies.
        assert!(system_input(&system("", "")).is_none());
        assert!(system_input(&system("no-such-layout", "")).is_none());
    }
}
