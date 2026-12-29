//! Prepared XDG personal-folder paths. Loading belongs on a filesystem worker.
use crate::interface::PlaceKind;
use std::{
    io,
    path::{Path, PathBuf},
};

const NAMES: [&str; 8] = [
    "DESKTOP",
    "DOCUMENTS",
    "DOWNLOAD",
    "PICTURES",
    "MUSIC",
    "VIDEOS",
    "TEMPLATES",
    "PUBLICSHARE",
];
/// The icon-theme names of the folders in `NAMES`, as freedesktop themes name them.
const ICONS: [&str; 8] = [
    "user-desktop",
    "folder-documents",
    "folder-download",
    "folder-pictures",
    "folder-music",
    "folder-videos",
    "folder-templates",
    "folder-publicshare",
];

/// One process's personal-folder definitions, preserving original Unix bytes.
#[derive(Clone, Debug)]
pub struct PersonalFolders {
    paths: [PathBuf; 8],
}

impl PersonalFolders {
    /// Read a bounded regular `user-dirs.dirs` source under an absolute config
    /// root. Missing/unreadable sources and invalid assignments retain conventional
    /// Home subfolders. Neither definitions nor destination folders are modified.
    /// Relative Home/config roots are invalid requests.
    pub fn load(home: &Path, config_home: &Path) -> io::Result<Self> {
        if !config_home.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an absolute configuration root is required",
            ));
        }
        let mut folders = Self::conventional(home)?;
        let definitions = canopa_file::user_dirs::load(home, config_home);
        for (path, name) in folders.paths.iter_mut().zip(NAMES) {
            if let Some(defined) = definitions.get(name) {
                path.clone_from(defined);
            }
        }
        Ok(folders)
    }

    pub(crate) fn conventional(home: &Path) -> io::Result<Self> {
        if !home.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an absolute Home is required",
            ));
        }
        Ok(Self {
            paths: [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
                "Templates",
                "Public",
            ]
            .map(|name| home.join(name)),
        })
    }

    /// Home, Filesystem, Trash and bookmarks have separate application meanings.
    pub fn path(&self, place: PlaceKind) -> Option<&Path> {
        let index = match place {
            PlaceKind::Desktop => 0,
            PlaceKind::Documents => 1,
            PlaceKind::Downloads => 2,
            PlaceKind::Pictures => 3,
            PlaceKind::Music => 4,
            PlaceKind::Videos => 5,
            PlaceKind::Templates => 6,
            PlaceKind::Public => 7,
            PlaceKind::Recent
            | PlaceKind::Home
            | PlaceKind::Filesystem
            | PlaceKind::Trash
            | PlaceKind::Recovery => {
                return None;
            }
        };
        Some(&self.paths[index])
    }

    /// Each personal folder with the icon-theme name that marks it, such as
    /// `folder-download`. A definition pointing at Home itself marks nothing:
    /// XDG uses that to switch a folder off, and Home keeps its own icon.
    pub fn icons<'a>(&'a self, home: &'a Path) -> impl Iterator<Item = (&'a Path, &'static str)> {
        self.paths
            .iter()
            .zip(ICONS)
            .filter(move |(path, _)| path.as_path() != home)
            .map(|(path, icon)| (path.as_path(), icon))
    }
}
