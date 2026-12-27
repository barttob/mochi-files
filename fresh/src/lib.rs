//! What Mochi Files needs to live on other people's PCs: the installer and uninstaller for one user, updates that are signed
//! and installed only after a click, and crash reports that stay on the PC. Made after Mochi Shell's `tools/fresh`.

pub mod crash;
mod hex;
pub mod install;
pub mod instead;
pub mod release;
pub mod update;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// This build's version, as releases are numbered.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where releases and issues live.
pub const REPO: &str = "barttob/mochi-files";

/// `%LOCALAPPDATA%\MochiFiles`, where what is kept is.
pub fn state_dir() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(local).join("MochiFiles"))
}

/// Writes one of this program's own files whole or not at all.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension(format!("new-{}", std::process::id()));
    fs::write(&new, bytes).and_then(|()| fs::rename(&new, path)).inspect_err(|_| drop(fs::remove_file(&new)))
}

#[cfg(test)]
pub(crate) fn temp_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mochi-files-fresh-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}
