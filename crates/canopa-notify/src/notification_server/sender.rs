//! Which application a notification really comes from (ADR 0060).
//!
//! A program outside a sandbox may call itself anything, and such names are taken as
//! they are. The name of an installed Flatpak application counts only when it comes
//! from that application's sandbox, which Flatpak marks with `/.flatpak-info`.
use canopa_notify::NotificationInput;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const INFO_BYTES: u64 = 64 * 1024;

/// The Flatpak installations that define which names are protected.
#[derive(Clone)]
pub(super) struct Sandboxes(Vec<PathBuf>);

impl Sandboxes {
    pub(super) fn system() -> Self {
        let user = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")));
        Self(
            [Some(PathBuf::from("/var/lib")), user]
                .into_iter()
                .flatten()
                .map(|root| root.join("flatpak/app"))
                .collect(),
        )
    }

    #[cfg(test)]
    pub(super) fn for_test(root: PathBuf) -> Self {
        Self(vec![root])
    }

    pub(super) fn installed(&self, app: &str) -> bool {
        !app.is_empty()
            && !app.starts_with('.')
            && !app.contains(['/', '\0'])
            && self.0.iter().any(|root| root.join(app).exists())
    }

    /// Settle who `input` is from. `sandbox` is the application whose sandbox sent it.
    /// A name that belongs to another application becomes a separate, marked one, so it
    /// gets none of that application's rules and preferences.
    pub(super) fn identify(&self, input: &mut NotificationInput, sandbox: Option<&str>) {
        let claimed = input.app_identity();
        input.verified = sandbox == Some(claimed.as_str());
        if !input.verified && self.installed(&claimed) {
            let name = input.app_name.trim();
            let name = if name.is_empty() { &claimed } else { name };
            input.app_name = fl!("notify-unverified-app", app = name);
            input.desktop_entry = Some(format!("unverified:{claimed}"));
        }
    }
}

/// The Flatpak application behind a bus connection. Its connection to the session bus
/// belongs to a proxy that Flatpak starts inside a sandbox of the same application.
pub(super) async fn sandbox(
    connection: &zbus::Connection,
    sender: &zbus::names::UniqueName<'_>,
) -> Option<String> {
    let process = zbus::fdo::DBusProxy::new(connection)
        .await
        .ok()?
        .get_connection_unix_process_id(sender.clone().into())
        .await
        .ok()?;
    application(&PathBuf::from(format!(
        "/proc/{process}/root/.flatpak-info"
    )))
}

fn application(info: &Path) -> Option<String> {
    // The sandbox decides what is at this path: never follow a link or wait on a pipe.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(info)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(INFO_BYTES).read_to_string(&mut text).ok()?;
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Application]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("name="))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sandbox_of_an_application_uses_its_name() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("org.example.Chat")).unwrap();
        let sandboxes = Sandboxes::for_test(temp.path().into());
        let identify = |desktop_entry: Option<&str>, app_name: &str, sandbox| {
            let mut input = NotificationInput {
                app_name: app_name.into(),
                desktop_entry: desktop_entry.map(str::to_owned),
                ..Default::default()
            };
            sandboxes.identify(&mut input, sandbox);
            (input.app_identity(), input.verified)
        };
        let chat = Some("org.example.Chat");
        assert_eq!(
            identify(chat, "Chat", chat),
            ("org.example.Chat".into(), true)
        );
        let unverified = ("unverified:org.example.Chat".to_owned(), false);
        assert_eq!(identify(chat, "Chat", None), unverified);
        assert_eq!(
            identify(chat, "Chat", Some("org.example.Other")),
            unverified
        );
        assert_eq!(identify(None, "org.example.Chat", None), unverified);
        // Every other name is taken as it is.
        assert_eq!(
            identify(Some("firefox"), "Firefox", None),
            ("firefox".into(), false)
        );
        assert!(!sandboxes.installed("../org.example.Chat"));
    }

    #[test]
    fn the_sandbox_names_its_application() {
        let temp = tempfile::tempdir().unwrap();
        let info = temp.path().join("info");
        std::fs::write(
            &info,
            "[Context]\nname=no\n[Application]\nname=org.example.Chat\n[Instance]\nname=no\n",
        )
        .unwrap();
        assert_eq!(application(&info).as_deref(), Some("org.example.Chat"));
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&info, &link).unwrap();
        assert_eq!(application(&link), None);
        assert_eq!(application(&temp.path().join("missing")), None);
    }
}
