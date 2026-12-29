//! Keeps GTK's interface settings in GSettings equal to what the Settings
//! portal serves (`canopa_config::gtk`). GTK applications outside a sandbox
//! read them from there and update while running. The keyboard layouts go to
//! GSettings too: the on-screen keyboard shows the one listed first.
use crate::{session::Paths, storage};
use anyhow::Result;
use canopa_config::gtk::{self, SCHEMA, Sources, Value};
use canopa_file::watch::{Target, Watcher};
use std::collections::BTreeMap;

type Values = BTreeMap<&'static str, Value>;

/// Where GNOME keeps the keyboard layouts.
const LAYOUTS_SCHEMA: &str = "org.gnome.desktop.input-sources";

#[derive(Default)]
struct Applied {
    interface: Option<Values>,
    layouts: Option<String>,
}

/// Apply the settings now and at each change of a file they come from, until
/// the file watch fails. The session observer runs this next to the lid choice.
pub async fn follow(paths: Paths) -> Result<()> {
    let sources = Sources::discover();
    let mut targets = vec![Target::File(paths.common()), Target::File(paths.input())];
    targets.extend(sources.files().cloned().map(Target::File));
    let watcher = Watcher::new(targets)?;
    // SAFETY: Watcher owns its inotify descriptor and never replaces it.
    let mut file =
        unsafe { tokio::io::unix::AsyncFd::register(watcher) }.map_err(std::io::Error::from)?;
    let mut applied = Applied::default();
    loop {
        let (paths, sources, previous) =
            (paths.clone(), sources.clone(), std::mem::take(&mut applied));
        applied = tokio::task::spawn_blocking(move || {
            let layouts = apply_layouts(&paths, previous.layouts);
            let previous = previous.interface;
            // An invalid config.kdl keeps the last settings.
            let Ok(appearance) = crate::titlebar::appearance(&paths) else {
                return Applied {
                    interface: previous,
                    layouts,
                };
            };
            let next: Values = gtk::interface(&appearance, &sources).into_iter().collect();
            let changes = changes(previous.as_ref(), &next);
            for arguments in &changes {
                if let Err(error) = storage::command("gsettings", arguments) {
                    eprintln!("canopa-settings: GTK interface settings: {error:#}");
                    break;
                }
            }
            // The portal already follows a save in Settings, not a new cursor
            // size or an edited GTK file.
            if previous.is_some() && !changes.is_empty() {
                let _ = crate::preferences::reload_portal();
            }
            Applied {
                interface: Some(next),
                layouts,
            }
        })
        .await?;
        crate::profile_watch::file_changed(&mut file).await?;
    }
}

/// Sets the saved keyboard layouts unless they are `previous`; returns those
/// that are set. An unreadable file keeps the last ones.
fn apply_layouts(paths: &Paths, previous: Option<String>) -> Option<String> {
    let input = storage::Snapshot::load(paths.input())
        .and_then(|source| crate::input::Input::parse(&source.text));
    let Ok(input) = input else {
        return previous;
    };
    let layouts = layout_sources(&input);
    if previous.as_ref() != Some(&layouts) {
        let arguments = ["set", LAYOUTS_SCHEMA, "sources", &layouts].map(str::to_owned);
        if let Err(error) = storage::command("gsettings", &arguments) {
            eprintln!("canopa-settings: keyboard layouts: {error:#}");
        }
    }
    Some(layouts)
}

/// The layouts as GNOME lists them, such as `[('xkb', 'us'), ('xkb', 'fr+bepo')]`.
/// Validated input holds no quotes.
fn layout_sources(input: &crate::input::Input) -> String {
    let mut variants = input.variants.split(',');
    let sources: Vec<_> = input
        .layouts
        .split(',')
        .map(
            |layout| match variants.next().filter(|variant| !variant.is_empty()) {
                Some(variant) => format!("('xkb', '{layout}+{variant}')"),
                None => format!("('xkb', '{layout}')"),
            },
        )
        .collect();
    format!("[{}]", sources.join(", "))
}

/// The `gsettings` commands that turn `previous` into `next`. The first time
/// all are set; a key that loses its source returns to its default.
fn changes(previous: Option<&Values>, next: &Values) -> Vec<Vec<String>> {
    let set = next
        .iter()
        .filter(|(key, value)| previous.and_then(|values| values.get(*key)) != Some(value))
        .map(|(key, value)| {
            let value = match value {
                Value::Text(text) => {
                    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
                }
                Value::Integer(number) => number.to_string(),
            };
            vec!["set".into(), SCHEMA.into(), (*key).into(), value]
        });
    let reset = previous
        .into_iter()
        .flat_map(Values::keys)
        .filter(|key| !next.contains_key(*key))
        .map(|key| vec!["reset".into(), SCHEMA.into(), (*key).into()]);
    set.chain(reset).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_are_listed_with_their_variants() {
        let input = crate::input::Input {
            layouts: "us,fr".into(),
            variants: ",bepo".into(),
            ..Default::default()
        };
        assert_eq!(
            layout_sources(&input),
            "[('xkb', 'us'), ('xkb', 'fr+bepo')]"
        );
    }

    #[test]
    fn only_changed_keys_are_written_and_lost_ones_reset() {
        let first = Values::from([
            ("cursor-size", Value::Integer(48)),
            ("font-name", Value::Text("It's 10".into())),
        ]);
        let command = |parts: &[&str]| parts.iter().map(|part| part.to_string()).collect();
        let expected: Vec<Vec<String>> = vec![
            command(&["set", SCHEMA, "cursor-size", "48"]),
            command(&["set", SCHEMA, "font-name", "'It\\'s 10'"]),
        ];
        assert_eq!(changes(None, &first), expected);
        assert!(changes(Some(&first), &first).is_empty());
        let next = Values::from([("font-name", Value::Text("Inter 10.5".into()))]);
        let expected: Vec<Vec<String>> = vec![
            command(&["set", SCHEMA, "font-name", "'Inter 10.5'"]),
            command(&["reset", SCHEMA, "cursor-size"]),
        ];
        assert_eq!(changes(Some(&first), &next), expected);
    }
}
