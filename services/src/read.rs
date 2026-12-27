//! Reading a folder.

use std::ffi::OsString;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use files_core::entry::Entry;

use crate::archive;

const READ_ONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
pub(crate) const FOLDER: u32 = 0x10;
/// OFFLINE, RECALL_ON_OPEN and RECALL_ON_DATA_ACCESS: looking into one would download it.
pub(crate) const ONLINE_ONLY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// Kinds of files that bring an icon.
const OWN_ICON: [&str; 9] = ["exe", "lnk", "ico", "url", "scr", "msc", "cpl", "appref-ms", "website"];
/// Kinds of files with a picture of what is in them: pictures, pages, films and the covers of songs.
const PICTURED: [&str; 34] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl",
    "dng", "cr2", "cr3", "nef", "arw", "pdf", "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mp3", "m4a",
    "flac", "wma", "psd",
];
/// Entries between two looks at whether anybody still wants them.
const LOOK_UP: usize = 512;
/// When the first part of a folder that takes long is given.
const PART: Duration = Duration::from_millis(50);
/// How long reading must have taken for each entry in a part. Sorting and showing one takes about an eighth of that,
/// so parts add little to the whole: a fast disk gives the first screens only, and a slow server all there is so far.
const PART_ENTRY: Duration = Duration::from_micros(5);
/// From 1601-01-01, where Windows counts from, to 1970-01-01, in seconds.
const TO_1970: i64 = 11_644_473_600;

/// What `folder` holds, in no order; whatever was read so far once `overtaken`. Windows gives sizes, dates and
/// attributes along with the names, so no file is opened and online-only files stay online.
///
/// `part` gets some of it after 50 ms and then ever more rarely.
pub(crate) fn folder(
    folder: &Path,
    hidden: bool,
    overtaken: &dyn Fn() -> bool,
    part: &mut dyn FnMut(&[Entry]),
) -> io::Result<Vec<Entry>> {
    if let Some(archived) = archive::folder(folder, hidden) {
        return archived;
    }
    let mut out = Vec::new();
    let (start, mut next) = (Instant::now(), PART);
    for (i, found) in std::fs::read_dir(folder)?.enumerate() {
        if i % LOOK_UP == 0 {
            if overtaken() {
                break;
            }
            let passed = start.elapsed();
            if passed >= next && !out.is_empty() {
                let most = (passed.as_nanos() / PART_ENTRY.as_nanos()) as usize;
                part(&out[..out.len().min(most)]);
                next = passed * 4;
            }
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
    let modified = seconds(written);
    let mut entry = Entry::new(name, folder, if folder { 0 } else { size }, modified, is_hidden);
    (entry.own_icon, entry.pictured) = pictures(&entry, attributes);
    Some(entry)
}

/// Whether one with these marks may have an icon of its own, and a picture of what is in it.
pub(crate) fn pictures(entry: &Entry, attributes: u32) -> (bool, bool) {
    // Windows looks for a folder's own icon only when it has one of these marks, and so does this.
    let own = if entry.folder { attributes & (READ_ONLY | SYSTEM) != 0 } else { OWN_ICON.contains(&entry.extension()) };
    let here = attributes & ONLINE_ONLY == 0;
    (own && here, !entry.folder && here && PICTURED.contains(&entry.extension()))
}

/// A time of Windows' in seconds since 1970-01-01.
pub(crate) fn seconds(written: u64) -> i64 {
    (written / 10_000_000) as i64 - TO_1970
}

/// Why a folder cannot be read, for people.
pub(crate) fn words(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "This folder is gone".into(),
        io::ErrorKind::PermissionDenied => "Windows does not let you look into this folder".into(),
        io::ErrorKind::InvalidData => format!("This archive cannot be read: {error}"),
        _ => format!("This folder cannot be read: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_only_files_are_never_looked_into_for_an_icon() {
        let own = |name: &str, attributes| entry(name.into(), attributes, 1, 0, false).unwrap().own_icon;
        assert!(own("setup.EXE", 0x20) && own("My Music", FOLDER | READ_ONLY));
        assert!(!own("notes.txt", 0x20) && !own("exe", 0x20) && !own("plain", FOLDER));
        for online in [0x1000, 0x4_0000, 0x40_0000] {
            assert!(!own("setup.exe", 0x20 | online) && !own("My Music", FOLDER | READ_ONLY | online));
        }
    }

    #[test]
    fn reads_names_sizes_and_dates_and_stops_when_overtaken() {
        let at = std::env::temp_dir().join(format!("mochi-files-read-{}", std::process::id()));
        std::fs::create_dir_all(at.join("folder")).unwrap();
        std::fs::write(at.join("zażółć 🍡.txt"), "12345").unwrap();
        let mut entries = folder(&at, false, &|| false, &mut |_| {}).unwrap();
        entries.sort_by_key(|e| e.folder);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!((entries[0].name.as_str(), entries[0].size), ("zażółć 🍡.txt", 5));
        assert!((now - entries[0].modified).abs() < 60);
        assert!(entries[1].folder && entries.len() == 2);
        assert!(folder(&at, false, &|| true, &mut |_| {}).unwrap().is_empty());
        std::fs::remove_dir_all(&at).unwrap();
        assert_eq!(words(&folder(&at, false, &|| false, &mut |_| {}).unwrap_err()), "This folder is gone");
    }
}
