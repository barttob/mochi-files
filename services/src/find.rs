//! Making a typed path into a folder to go to, and finding the names it may go on with.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::bin;
use files_core::entry::{Order, sort};
use files_core::typed;
use files_windows::known::{self, Known};

use crate::{archive, read};

/// Where a typed path leads: a folder, and the name to go to in it when the path is a file's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub folder: PathBuf,
    pub name: Option<OsString>,
}

/// The path that `text` stands for; what is not complete counts from `here`.
fn path(text: &str, here: &Path) -> Option<PathBuf> {
    let home = known::folder(Known::Home).unwrap_or_default();
    let text = typed::expand(text, &home.to_string_lossy(), &|name| std::env::var(name).ok());
    if text.get(..6).is_some_and(|start| start.eq_ignore_ascii_case("shell:")) {
        // `shell:Downloads\x` is a folder of Windows' with a path below it.
        let (name, below) = text.split_once(['\\', '/']).unwrap_or((&text, ""));
        return Some(known::named(name)?.join(below));
    }
    // Nothing is in the Recycle Bin by a path that can be typed.
    let here = if bin::is(here) { &home } else { here };
    // `C:` alone would be the folder this process has on that drive.
    let bare = text.len() == 2 && text.ends_with(':');
    let path = here.join(if bare { text + r"\" } else { text });
    std::path::absolute(path).ok()
}

/// Where a path goes on in an archive. That of an archive itself with a backslash at its end leads into it.
fn in_archive(path: &Path) -> Option<Found> {
    let there = |path: &Path| archive::folder(path, true).is_some_and(|there| there.is_ok());
    if !archive::has(path) {
        return None;
    }
    let folder: PathBuf = path.components().collect();
    if there(&folder) {
        return Some(Found { folder, name: None });
    }
    let name = folder.file_name()?.to_os_string();
    let entry = archive::entry(&folder)?.ok()?;
    (!entry.folder).then_some(Found { folder: folder.parent()?.into(), name: Some(name) })
}

/// Looks where `text` leads. Asks the disk or a server.
pub(crate) fn find(text: &str, here: &Path) -> Result<Found, String> {
    let nothing = || format!("There is no folder or file {}", text.trim());
    if bin::is(Path::new(text.trim())) {
        return Ok(Found { folder: bin::PLACE.into(), name: None });
    }
    let path = path(text, here).ok_or_else(nothing)?;
    if let Some(found) = in_archive(&path) {
        return Ok(found);
    }
    let data = std::fs::metadata(&path).map_err(|error| match error.kind() {
        std::io::ErrorKind::PermissionDenied => read::words(&error),
        _ => nothing(),
    })?;
    if data.is_dir() {
        return Ok(Found { folder: path, name: None });
    }
    let folder = path.parent().ok_or_else(nothing)?.to_path_buf();
    Ok(Found { folder, name: path.file_name().map(ToOwned::to_owned) })
}

/// The names of the folders in the folder `text` stands for, in order; none when it cannot be read.
pub(crate) fn folders(text: &str, here: &Path, hidden: bool) -> Vec<String> {
    let Some(path) = path(text, here) else { return Vec::new() };
    let mut entries = read::folder(&path, hidden, &|| false, &mut |_| {}).unwrap_or_default();
    // A name with stand-ins would lead nowhere.
    entries.retain(|entry| entry.folder && entry.file_name() == entry.name.as_str());
    sort(&mut entries, Order::default());
    entries.into_iter().map(|entry| entry.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_lead_to_folders_and_files() {
        let at = std::env::temp_dir().join(format!("mochi-files-find-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"sub\deep")).unwrap();
        std::fs::write(at.join("notes.txt"), "").unwrap();
        let folder = |path: PathBuf| Ok(Found { folder: path, name: None });
        let name = at.file_name().unwrap().to_str().unwrap();
        assert_eq!(find("sub/deep", &at), folder(at.join(r"sub\deep")));
        assert_eq!(find("..", &at.join("sub")), folder(at.clone()));
        assert_eq!(find(&format!(r"%TEMP%\{name}\sub"), Path::new(r"C:\")), folder(at.join("sub")));
        let notes = Found { folder: at.clone(), name: Some("notes.txt".into()) };
        assert_eq!(find("notes.txt", &at), Ok(notes));
        assert_eq!(find("nope", &at), Err("There is no folder or file nope".into()));
        assert_eq!(find("C:", &at), folder(r"C:\".into()));
        assert_eq!(find("~", &at), folder(known::folder(Known::Home).unwrap()));
        assert_eq!(find("shell:Downloads", &at), folder(known::folder(Known::Downloads).unwrap()));
        assert_eq!(find("shell:recyclebinfolder ", &at), folder(bin::PLACE.into()));
        assert!(find("shell:nonsense", &at).is_err() && find("nope", Path::new(bin::PLACE)).is_err());
        assert_eq!(folders("", &at, false), ["sub"]);
        assert_eq!(folders("nope\\", &at, false), [""; 0]);
        archive::tests::make(&at.join("a.zip"), &[("in/b.txt", "")]);
        assert_eq!(find("a.zip", &at), Ok(Found { folder: at.clone(), name: Some("a.zip".into()) }));
        assert_eq!(find(r"a.zip\", &at), folder(at.join("a.zip")));
        assert_eq!(find("a.zip/in", &at), folder(at.join(r"a.zip\in")));
        assert_eq!(find("a.zip/in/b.txt", &at).unwrap().name, Some("b.txt".into()));
        assert!(find("a.zip/no", &at).is_err());
        assert_eq!(folders(r"a.zip\", &at, false), ["in"]);
        std::fs::remove_dir_all(&at).unwrap();
    }
}
