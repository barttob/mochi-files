//! Reading a folder.

use std::ffi::OsString;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use files_core::entry::Entry;

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const FOLDER: u32 = 0x10;
/// Entries between two looks at whether anybody still wants them.
const LOOK_UP: usize = 512;
/// From 1601-01-01, where Windows counts from, to 1970-01-01, in seconds.
const TO_1970: i64 = 11_644_473_600;

/// What `folder` holds, in no order; whatever was read so far once `overtaken`. Windows gives sizes, dates and
/// attributes along with the names, so no file is opened and online-only files stay online.
pub(crate) fn folder(folder: &Path, hidden: bool, overtaken: &dyn Fn() -> bool) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for (i, found) in std::fs::read_dir(folder)?.enumerate() {
        if i % LOOK_UP == 0 && overtaken() {
            break;
        }
        let found = found?;
        // Deleted a moment ago, perhaps: the rest of the folder still counts.
        let Ok(data) = found.metadata() else { continue };
        out.extend(entry(found.file_name(), data.file_attributes(), data.file_size(), data.last_write_time(), hidden));
    }
    Ok(out)
}

/// The entry for a file as Windows describes it, or None when it must not show: hidden ones unless `hidden`, and
/// those marked as the system's too in any case, like Explorer does by default.
pub(crate) fn entry(name: OsString, attributes: u32, size: u64, written: u64, hidden: bool) -> Option<Entry> {
    let is_hidden = attributes & HIDDEN != 0;
    if (is_hidden && !hidden) || attributes & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM {
        return None;
    }
    let folder = attributes & FOLDER != 0;
    let modified = (written / 10_000_000) as i64 - TO_1970;
    Some(Entry::new(name, folder, if folder { 0 } else { size }, modified, is_hidden))
}

/// Why a folder cannot be read, for people.
pub(crate) fn words(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "This folder is gone".into(),
        io::ErrorKind::PermissionDenied => "Windows does not let you look into this folder".into(),
        _ => format!("This folder cannot be read: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_sizes_and_dates_and_stops_when_overtaken() {
        let at = std::env::temp_dir().join(format!("mochi-files-read-{}", std::process::id()));
        std::fs::create_dir_all(at.join("folder")).unwrap();
        std::fs::write(at.join("zażółć 🍡.txt"), "12345").unwrap();
        let mut entries = folder(&at, false, &|| false).unwrap();
        entries.sort_by_key(|e| e.folder);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!((entries[0].name.as_str(), entries[0].size), ("zażółć 🍡.txt", 5));
        assert!((now - entries[0].modified).abs() < 60);
        assert!(entries[1].folder && entries.len() == 2);
        assert!(folder(&at, false, &|| true).unwrap().is_empty());
        std::fs::remove_dir_all(&at).unwrap();
        assert_eq!(words(&folder(&at, false, &|| false).unwrap_err()), "This folder is gone");
    }
}
