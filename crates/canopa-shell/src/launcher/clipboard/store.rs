//! Opt-in clipboard history on disk: `index.json` lists entries newest first, and
//! each kept representation is its own owner-only file named `ID-PART`, so images
//! and HTML keep their exact bytes. Entries never change once captured, so the
//! writer writes each part once per session; later writes only replace the index
//! and remove what it no longer names. Entry IDs restart with each session, so a
//! part left by an earlier one is always rewritten before it is named again.
use super::{Content, FILE_BYTES, HTML, HTML_BYTES, Planned, TEXT_BYTES, assemble, image_data};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

const INDEX: &str = "index.json";
/// Room for the largest history (10,000 entries).
const INDEX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u8,
    entries: Vec<Stored>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    id: u64,
    kind: Kind,
    /// MIME types of the parts, primary first.
    parts: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Text,
    Image,
    Files,
}
impl Kind {
    fn planned(self) -> Planned {
        match self {
            Self::Text => Planned::Text,
            Self::Image => Planned::Image,
            Self::Files => Planned::Files { gnome: false },
        }
    }
    /// The largest part this kind admits, by position.
    fn limit(self, part: usize, mime: &str) -> usize {
        match (self, part) {
            (Self::Image, 0) => image_data::MAX_BYTES,
            (Self::Files, _) => FILE_BYTES,
            _ if mime == HTML => HTML_BYTES,
            _ => TEXT_BYTES,
        }
    }
}

fn part_name(id: u64, part: usize) -> String {
    format!("{id}-{part}")
}

/// Reads the stored history, newest first. Entries that no longer validate are
/// skipped; a missing store is empty. Blocking: images are decoded here.
pub(super) fn load(directory: &Path) -> io::Result<Vec<Content>> {
    let index = match canopa_file::private_state::read(&directory.join(INDEX), INDEX_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let index: Index = serde_json::from_slice(&index)
        .ok()
        .filter(|index: &Index| index.version == 1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid clipboard history"))?;
    Ok(index
        .entries
        .into_iter()
        .filter_map(|stored| {
            let parts = stored
                .parts
                .iter()
                .enumerate()
                .map(|(part, mime)| {
                    let path = directory.join(part_name(stored.id, part));
                    canopa_file::private_state::read(&path, stored.kind.limit(part, mime)).ok()
                })
                .collect::<Option<Vec<_>>>()?;
            assemble(stored.kind.planned(), parts)
        })
        .collect())
}

/// Writes the complete history, newest first. `written` names the parts this
/// session already wrote.
fn save(
    directory: &Path,
    entries: &[(u64, Content)],
    written: &mut HashSet<String>,
) -> io::Result<()> {
    let mut index = Index {
        version: 1,
        entries: Vec::with_capacity(entries.len()),
    };
    let mut keep = HashSet::from([INDEX.to_owned()]);
    for (id, content) in entries {
        let (planned, parts) = content.parts();
        let kind = match planned {
            Planned::Text => Kind::Text,
            Planned::Image => Kind::Image,
            Planned::Files { .. } => Kind::Files,
        };
        for (part, (_, bytes)) in parts.iter().enumerate() {
            let name = part_name(*id, part);
            if !written.contains(&name) {
                canopa_file::private_state::write(&directory.join(&name), bytes)?;
                written.insert(name.clone());
            }
            keep.insert(name);
        }
        index.entries.push(Stored {
            id: *id,
            kind,
            parts: parts.into_iter().map(|(mime, _)| mime.to_owned()).collect(),
        });
    }
    let bytes = serde_json::to_vec(&index).map_err(io::Error::other)?;
    canopa_file::private_state::write(&directory.join(INDEX), &bytes)?;
    remove_except(directory, &keep)
}

/// Removes the parts and index not in `keep`; everything when it is empty.
fn remove_except(directory: &Path, keep: &HashSet<String>) -> io::Result<()> {
    let listing = match std::fs::read_dir(directory) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in listing {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = name == INDEX
            || name.split_once('-').is_some_and(|(id, part)| {
                id.parse::<u64>().is_ok() && part.parse::<usize>().is_ok()
            });
        if ours && !keep.contains(name) {
            std::fs::remove_file(directory.join(name))?;
        }
    }
    if keep.is_empty() {
        // Leaves a folder that still holds anything else, such as a stray temporary.
        let _ = std::fs::remove_dir(directory);
    }
    Ok(())
}

/// The complete history to keep, or `None` to erase the store.
type Update = Option<Arc<[(u64, Content)]>>;

/// Serializes writes on one thread. Only the newest update matters, so updates
/// queued behind a slow write are skipped.
#[derive(Debug)]
pub(super) struct Writer(mpsc::Sender<Update>);
impl Writer {
    #[cfg_attr(test, allow(dead_code))]
    pub fn start(directory: PathBuf) -> io::Result<Self> {
        let (sender, updates) = mpsc::channel::<Update>();
        std::thread::Builder::new()
            .name("clipboard-history".into())
            .spawn(move || {
                let mut written = HashSet::new();
                while let Ok(mut update) = updates.recv() {
                    while let Ok(newer) = updates.try_recv() {
                        update = newer;
                    }
                    let result = match &update {
                        Some(entries) => save(&directory, entries, &mut written),
                        None => {
                            written.clear();
                            remove_except(&directory, &HashSet::new())
                        }
                    };
                    if let Err(error) = result {
                        tracing::warn!(%error, "could not store clipboard history");
                    }
                }
            })?;
        Ok(Self(sender))
    }
    pub fn save(&self, entries: Arc<[(u64, Content)]>) {
        let _ = self.0.send(Some(entries));
    }
    pub fn erase(&self) {
        let _ = self.0.send(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopa_launcher::clipboard::Text;

    #[test]
    fn the_largest_history_index_fits_its_read_budget() {
        let index = Index {
            version: 1,
            entries: (0..canopa_launcher::clipboard::HISTORY_LIMIT as u64)
                .map(|id| Stored {
                    id: u64::MAX - id,
                    kind: Kind::Image,
                    parts: vec!["image/webp".into(), "text/plain;charset=utf-8".into()],
                })
                .collect(),
        };
        assert!(serde_json::to_vec(&index).unwrap().len() <= INDEX_BYTES);
    }

    #[test]
    fn stored_history_round_trips_and_forgets_removed_parts() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("clipboard-history");
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(3, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let formatted = Content::Text {
            text: Text::new("bold".into()).unwrap(),
            html: Some(Arc::from(&b"<b>bold</b>"[..])),
        };
        let image = Content::Image {
            image: super::super::Image::decode(png.into_inner()).unwrap(),
            text: Text::new("caption".into()),
        };
        let files = Content::Files(
            super::super::Files::parse(b"file:///tmp/caf%C3%A9.txt\r\n", false).unwrap(),
        );
        let history = [
            (3, formatted.clone()),
            (2, image.clone()),
            (1, files.clone()),
        ];
        save(&directory, &history, &mut HashSet::new()).unwrap();
        assert_eq!(
            load(&directory).unwrap(),
            [formatted.clone(), image, files.clone()]
        );

        // A later session numbers entries afresh: id 3 now names other content.
        let mut written = HashSet::new();
        save(&directory, &[(3, files.clone())], &mut written).unwrap();
        save(&directory, &[(3, files.clone())], &mut written).unwrap();
        assert_eq!(load(&directory).unwrap(), [files]);
        save(&directory, &[(3, formatted.clone())], &mut HashSet::new()).unwrap();
        assert_eq!(load(&directory).unwrap(), [formatted]);
        let mut names: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["3-0", "3-1", INDEX]);

        remove_except(&directory, &HashSet::new()).unwrap();
        assert!(!directory.exists());
        assert!(load(&directory).unwrap().is_empty());
    }
}
