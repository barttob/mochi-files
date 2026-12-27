//! The places in the sidebar: the user's own folders, the Recycle Bin and the drives.

use std::path::PathBuf;

use files_core::bin;
use files_windows::known::{self, Known};
use mochi_windows::system;

/// Somewhere to go with a click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    pub group: Group,
}

/// What kind of place it is; those of one kind are together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// One of the folders Windows makes for each user, or the Recycle Bin.
    Own,
    /// One the user put there.
    Favourite,
    Drive,
}

const FOLDERS: [(&str, Known); 7] = [
    ("Home", Known::Home),
    ("Desktop", Known::Desktop),
    ("Documents", Known::Documents),
    ("Downloads", Known::Downloads),
    ("Pictures", Known::Pictures),
    ("Music", Known::Music),
    ("Videos", Known::Videos),
];

/// Reads the disk and, for a drive that is a server, the network.
pub(crate) fn all() -> Vec<Place> {
    let folder = |(name, known): (&str, Known)| {
        let path = known::folder(known).filter(|path| path.is_dir())?;
        Some(Place { name: name.into(), path, group: Group::Own })
    };
    let mut out: Vec<Place> = FOLDERS.into_iter().filter_map(folder).collect();
    out.push(Place { name: bin::NAME.into(), path: bin::PLACE.into(), group: Group::Own });
    for letter in 'A'..='Z' {
        let path = PathBuf::from(format!(r"{letter}:\"));
        if path.is_dir() {
            out.push(Place { name: system::drive_name(letter), path, group: Group::Drive });
        }
    }
    out
}
