use super::{Action, Batch, Cancellation, Config, NamedAction, RESULT_LIMIT, ResultItem};
use crate::app::panel_search::{SearchField, SearchMatch, SearchText, best_match, rank_matches};
use std::{
    collections::HashSet,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Up to `max-paths` names, kept while the Shell runs. One buffer that spells
/// each folder once takes a third of the memory of separate paths.
#[derive(Debug, Clone, Default)]
pub struct FileIndex {
    /// Records that each end with a NUL: a folder's absolute path, then the
    /// names in it, with a `/` after those of directories.
    records: Vec<u8>,
    pub status: String,
}

impl FileIndex {
    /// The names added next are in `folder`, an absolute path.
    fn add_folder(&mut self, folder: &Path) {
        self.records.extend(folder.as_os_str().as_bytes());
        self.records.push(0);
    }

    fn add(&mut self, name: &OsStr, is_dir: bool) {
        self.records.extend(name.as_bytes());
        self.records.extend(is_dir.then_some(b'/'));
        self.records.push(0);
    }

    /// Each entry's folder and name, and whether it is a directory.
    fn entries(&self) -> impl Iterator<Item = (&Path, &OsStr, bool)> {
        let mut folder = Path::new("");
        self.records
            .split(|byte| *byte == 0)
            .filter_map(move |record| {
                if record.starts_with(b"/") {
                    folder = Path::new(OsStr::from_bytes(record));
                    return None;
                }
                let name = record.strip_suffix(b"/");
                let is_dir = name.is_some();
                let name = name.unwrap_or(record);
                (!name.is_empty()).then(|| (folder, OsStr::from_bytes(name), is_dir))
            })
    }
}

/// A session-local name cache, refreshed independently of typing. Never follows
/// directory symlinks, crosses a filesystem boundary, or indexes hidden entries.
pub(crate) fn build_index(config: &Config, cancel: &Cancellation) -> FileIndex {
    use std::os::unix::fs::MetadataExt;
    let started = Instant::now();
    let mut folders = Vec::new();
    let mut found = 0;
    let mut visited = HashSet::new();
    let mut skipped = false;
    let mut limited = false;
    for root in &config.roots {
        let root = if root == std::path::Path::new("~") {
            let Some(home) = std::env::var_os("HOME") else {
                skipped = true;
                continue;
            };
            PathBuf::from(home)
        } else {
            root.clone()
        };
        let Ok(root) = root.canonicalize() else {
            skipped = true;
            continue;
        };
        let Ok(metadata) = root.metadata() else {
            skipped = true;
            continue;
        };
        let device = metadata.dev();
        let mut pending = vec![(root, 0)];
        while let Some((directory, depth)) = pending.pop() {
            if cancel.cancelled() {
                return FileIndex::default();
            }
            if found >= config.max_paths || started.elapsed() > Duration::from_secs(10) {
                limited = true;
                break;
            }
            if !visited.insert(directory.clone()) {
                continue;
            }
            let Ok(entries) = directory.read_dir() else {
                skipped = true;
                continue;
            };
            let mut names = Vec::new();
            for entry in entries {
                if cancel.cancelled() {
                    return FileIndex::default();
                }
                if found >= config.max_paths || started.elapsed() > Duration::from_secs(10) {
                    limited = true;
                    break;
                }
                let Ok(entry) = entry else {
                    skipped = true;
                    continue;
                };
                let name = entry.file_name();
                if name.as_bytes().starts_with(b".")
                    || config
                        .excludes
                        .iter()
                        .any(|excluded| name == excluded.as_str())
                {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    skipped = true;
                    continue;
                };
                if kind.is_symlink() {
                    continue;
                }
                let is_dir = kind.is_dir();
                if !is_dir && !kind.is_file() {
                    continue;
                }
                if is_dir {
                    let Ok(metadata) = entry.metadata() else {
                        skipped = true;
                        continue;
                    };
                    if metadata.dev() != device {
                        continue;
                    }
                    if depth < 32 {
                        pending.push((entry.path(), depth + 1));
                    } else {
                        limited = true;
                    }
                }
                names.push((name, is_dir));
                found += 1;
            }
            names.sort();
            folders.push((directory, names));
        }
        if limited {
            break;
        }
    }
    folders.sort();
    let mut index = FileIndex::default();
    for (folder, names) in &folders {
        index.add_folder(folder);
        for (name, is_dir) in names {
            index.add(name, *is_dir);
        }
    }
    index.records.shrink_to_fit();
    index.status = match (limited, skipped) {
        (true, _) => fl!("shell-files-index-partial"),
        (_, true) => fl!("shell-files-locations-unreadable"),
        _ => String::new(),
    };
    index
}

/// The status of a file search that found more matches than it shows.
pub(crate) fn match_limit_status() -> String {
    fl!("shell-files-top-matches")
}

pub(crate) fn search_files(index: &FileIndex, query: &str, cancel: &Cancellation) -> Batch {
    let mut matches = Vec::new();
    if query.is_empty() {
        return Batch::default();
    }
    let query = query.to_lowercase();
    let mut current = Path::new("");
    let mut parent = String::new();
    for (source_index, entry) in index.entries().enumerate() {
        if cancel.cancelled() {
            return Batch::default();
        }
        let (folder, name, _) = entry;
        if folder != current {
            current = folder;
            parent = folder.to_string_lossy().to_lowercase();
        }
        let name = name.to_string_lossy().to_lowercase();
        let fields = [
            SearchText {
                field: SearchField::Label,
                text: &name,
            },
            SearchText {
                field: SearchField::Secondary,
                text: &parent,
            },
        ];
        if let Some(score) = best_match(&fields, &query) {
            matches.push(SearchMatch {
                item: entry,
                score,
                source_index,
            });
        }
    }
    let more = matches.len() > RESULT_LIMIT;
    let results = rank_matches(matches)
        .into_iter()
        .take(RESULT_LIMIT)
        .map(|(folder, name, is_dir)| result(&folder.join(name), is_dir))
        .collect();
    Batch {
        results,
        status: if more {
            match_limit_status()
        } else {
            index.status.clone()
        },
    }
}

/// The files in the desktop's recently-used `list` that still exist and match:
/// the best matches first, or the most recent ones for an empty query.
pub(crate) fn search_recent(list: &std::path::Path, query: &str, cancel: &Cancellation) -> Batch {
    let mut index = FileIndex::default();
    for (path, _) in canopa_file::recent::read(list) {
        if cancel.cancelled() {
            return Batch::default();
        }
        // Hidden names stay out, as in the file index.
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            continue;
        };
        if name.as_bytes().starts_with(b".") {
            continue;
        }
        if let Ok(metadata) = path.metadata() {
            index.add_folder(folder);
            index.add(name, metadata.is_dir());
        }
    }
    if !query.is_empty() {
        return search_files(&index, query, cancel);
    }
    Batch {
        results: index
            .entries()
            .take(RESULT_LIMIT)
            .map(|(folder, name, is_dir)| result(&folder.join(name), is_dir))
            .collect(),
        status: String::new(),
    }
}

fn result(path: &std::path::Path, is_dir: bool) -> ResultItem {
    let parent = home_relative(path.parent().unwrap_or(path));
    ResultItem {
        id: crate::app::launcher::file_uri(path),
        label: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        description: if is_dir {
            fl!("shell-files-folder-in", parent = parent)
        } else {
            fl!("shell-files-file-in", parent = parent)
        },
        icon: Some(if is_dir { "folder" } else { file_icon(path) }.into()),
        actions: actions(path, is_dir),
    }
}

/// A generic freedesktop icon for common document kinds, by extension.
fn file_icon(path: &std::path::Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "pdf" => "application-pdf",
        "odt" | "doc" | "docx" | "rtf" => "x-office-document",
        "ods" | "xls" | "xlsx" | "csv" => "x-office-spreadsheet",
        "odp" | "ppt" | "pptx" => "x-office-presentation",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" => "image-x-generic",
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video-x-generic",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "package-x-generic",
        "html" | "htm" => "text-html",
        "md" | "markdown" => "text-markdown",
        _ => "text-x-generic",
    }
}

/// A folder under the home directory as `~/…`, as file managers show it; the
/// home directory itself by name.
fn home_relative(path: &std::path::Path) -> String {
    match std::env::var_os("HOME").map(std::path::PathBuf::from) {
        Some(home) if home.is_absolute() && path == home => fl!("shell-launcher-home-folder"),
        Some(home) if home.is_absolute() => match path.strip_prefix(&home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        },
        _ => path.display().to_string(),
    }
}

pub(crate) fn actions(path: &std::path::Path, is_dir: bool) -> Vec<NamedAction> {
    let mut actions = vec![NamedAction {
        label: fl!("shell-launcher-open"),
        action: Action::Open {
            path: path.to_path_buf(),
            line: None,
            column: None,
        },
    }];
    if let Some(text) = path.to_str() {
        actions.push(NamedAction {
            label: fl!("shell-files-copy-path"),
            action: Action::Copy { text: text.into() },
        });
    }
    actions.push(NamedAction {
        label: fl!("shell-files-open-folder"),
        action: Action::Reveal {
            path: path.to_path_buf(),
        },
    });
    if !is_dir {
        actions.push(NamedAction {
            label: fl!("shell-files-open-with"),
            action: Action::ChooseApplication {
                path: path.to_path_buf(),
            },
        });
        actions.push(NamedAction {
            label: fl!("shell-files-quick-look"),
            action: Action::Preview {
                path: path.to_path_buf(),
            },
        });
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_exclusions_unicode_and_refresh_follow_real_files() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("folder")).unwrap();
        std::fs::create_dir(temp.path().join("target")).unwrap();
        for name in [
            "Été.txt",
            "folder/a quote'\n.txt",
            ".secret",
            "target/hidden",
        ] {
            std::fs::write(temp.path().join(name), b"fixture").unwrap();
        }
        std::os::unix::fs::symlink(temp.path(), temp.path().join("loop")).unwrap();
        let config = Config {
            roots: vec![temp.path().into(), temp.path().join("folder")],
            ..Config::default()
        };
        let cancel = Cancellation::default();
        let index = build_index(&config, &cancel);
        assert_eq!(index.entries().count(), 3);
        assert_eq!(index.entries().filter(|(_, _, is_dir)| *is_dir).count(), 1);
        assert_eq!(
            search_files(&index, "ÉTÉ", &cancel).results[0].label,
            "Été.txt"
        );
        let found = search_files(&index, "quote", &cancel).results;
        assert!(
            matches!(&found[0].actions[0].action, Action::Open { path, .. } if path == &temp.path().join("folder/a quote'\n.txt"))
        );
        std::fs::rename(temp.path().join("Été.txt"), temp.path().join("renamed.txt")).unwrap();
        let index = build_index(&config, &cancel);
        // The fixture's random directory name can itself match a short query.
        assert!(
            search_files(&index, "été", &cancel)
                .results
                .iter()
                .all(|result| result.label != "Été.txt")
        );
        assert_eq!(search_files(&index, "renamed", &cancel).results.len(), 1);
    }

    #[test]
    fn recent_files_come_newest_first_and_leave_when_they_are_gone() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["old notes.txt", "new notes.txt", ".hidden", "picture.png"] {
            std::fs::write(temp.path().join(name), b"fixture").unwrap();
        }
        let list = temp.path().join("recently-used.xbel");
        for (seconds, name) in [
            "old notes.txt",
            "picture.png",
            "new notes.txt",
            ".hidden",
            "gone notes.txt",
        ]
        .into_iter()
        .enumerate()
        {
            canopa_file::recent::add(
                &list,
                &[canopa_file::recent::Use {
                    path: temp.path().join(name),
                    mime: "text/plain".into(),
                    application: "Editor".into(),
                    exec: "editor %u".into(),
                }],
                std::time::UNIX_EPOCH + Duration::from_secs(seconds as u64),
            )
            .unwrap();
        }
        let labels = |query: &str| -> Vec<String> {
            search_recent(&list, query, &Cancellation::default())
                .results
                .into_iter()
                .map(|result| result.label)
                .collect()
        };
        assert_eq!(
            labels(""),
            ["new notes.txt", "picture.png", "old notes.txt"]
        );
        assert_eq!(labels("notes"), ["new notes.txt", "old notes.txt"]);
    }

    #[test]
    fn cap_cancellation_missing_roots_and_non_utf8_paths() {
        use std::os::unix::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        let path = temp
            .path()
            .join(std::ffi::OsString::from_vec(b"odd-\xff.txt".to_vec()));
        std::fs::write(&path, b"fixture").unwrap();
        let config = Config {
            roots: vec![temp.path().into()],
            max_paths: 1,
            ..Config::default()
        };
        let index = build_index(&config, &Cancellation::default());
        let batch = search_files(&index, "odd", &Cancellation::default());
        assert_eq!(batch.results[0].actions.len(), 4);
        assert_eq!(
            batch.results[0].actions[0].action,
            Action::Open {
                path,
                line: None,
                column: None
            }
        );
        let cancel = Cancellation::default();
        cancel.cancel();
        assert_eq!(build_index(&config, &cancel).entries().count(), 0);
        let missing = Config {
            roots: vec![temp.path().join("absent")],
            ..config
        };
        assert!(
            !build_index(&missing, &Cancellation::default())
                .status
                .is_empty()
        );
    }
}
