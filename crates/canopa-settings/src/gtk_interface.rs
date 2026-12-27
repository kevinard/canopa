//! Keeps GTK's interface settings in GSettings equal to what the Settings
//! portal serves (`canopa_config::gtk`). GTK applications outside a sandbox
//! read them from there and update while running.
use crate::{session::Paths, storage};
use anyhow::Result;
use canopa_config::gtk::{self, SCHEMA, Sources, Value};
use canopa_file::watch::{Target, Watcher};
use std::collections::BTreeMap;

type Values = BTreeMap<&'static str, Value>;

/// Apply the settings now and at each change of a file they come from, until
/// the file watch fails. The session observer runs this next to the lid choice.
pub async fn follow(paths: Paths) -> Result<()> {
    let sources = Sources::discover();
    let mut targets = vec![Target::File(paths.common())];
    targets.extend(sources.files().cloned().map(Target::File));
    let watcher = Watcher::new(targets)?;
    // SAFETY: Watcher owns its inotify descriptor and never replaces it.
    let mut file =
        unsafe { tokio::io::unix::AsyncFd::register(watcher) }.map_err(std::io::Error::from)?;
    let mut applied = None;
    loop {
        let (paths, sources, previous) = (paths.clone(), sources.clone(), applied.take());
        applied = tokio::task::spawn_blocking(move || {
            // An invalid config.kdl keeps the last settings.
            let Ok(appearance) = crate::titlebar::appearance(&paths) else {
                return previous;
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
            Some(next)
        })
        .await?;
        crate::profile_watch::file_changed(&mut file).await?;
    }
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
