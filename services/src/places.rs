//! The places in the sidebar: the user's own folders and the drives.

use std::path::PathBuf;

use mochi_windows::{registry, system};

/// Somewhere to go with a click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    pub drive: bool,
}

/// Where Windows keeps the user's folders, which may be in OneDrive or on another drive.
const FOLDERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";

/// Reads the disk and, for a drive that is a server, the network.
pub(crate) fn all() -> Vec<Place> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let named = [
        ("Desktop", "Desktop"),
        ("Documents", "Personal"),
        ("Downloads", "{374DE290-123F-4565-9164-39C4925E467B}"),
        ("Pictures", "My Pictures"),
        ("Music", "My Music"),
        ("Videos", "My Video"),
    ];
    let place = |name: &str, path: PathBuf| Place { name: name.into(), path, drive: false };
    let mut out: Vec<Place> = home.iter().map(|home| place("Home", home.clone())).collect();
    for (name, value) in named {
        let path = registry::get_string(FOLDERS, value).map(PathBuf::from);
        out.extend(path.or_else(|| Some(home.as_ref()?.join(name))).filter(|p| p.is_dir()).map(|p| place(name, p)));
    }
    for letter in 'A'..='Z' {
        let path = PathBuf::from(format!(r"{letter}:\"));
        if path.is_dir() {
            out.push(Place { name: system::drive_name(letter), path, drive: true });
        }
    }
    out
}
