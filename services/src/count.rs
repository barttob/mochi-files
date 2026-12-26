//! How much is in a folder and all below it.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::archive;

/// How often to say how far it is.
const BEAT: Duration = Duration::from_millis(200);

/// What was found so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub bytes: u64,
    /// Some of it could not be looked at, so there may be more.
    pub missed: bool,
}

/// Adds up the files in `folder` and below, or None once `overtaken`. Links are not followed: what they lead to is
/// elsewhere, or is this folder again.
pub(crate) fn folder(folder: &Path, overtaken: &dyn Fn() -> bool, so_far: &dyn Fn(Count)) -> Option<Count> {
    if let Some(size) = archive::size(folder) {
        return Some(size.map_or(Count { bytes: 0, missed: true }, |bytes| Count { bytes, missed: false }));
    }
    let mut count = Count::default();
    let mut waiting: Vec<PathBuf> = vec![folder.to_path_buf()];
    let mut said = Instant::now();
    while let Some(folder) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            count.missed = true;
            continue;
        };
        for (i, entry) in entries.enumerate() {
            if i % 256 == 0 {
                if overtaken() {
                    return None;
                }
                if said.elapsed() >= BEAT {
                    so_far(count);
                    said = Instant::now();
                }
            }
            // Both come with the name, so no file is opened.
            let known = entry.and_then(|entry| Ok((entry.file_type()?, entry.metadata()?, entry)));
            match known {
                Ok((kind, _, entry)) if kind.is_dir() => waiting.push(entry.path()),
                Ok((kind, data, _)) if kind.is_file() => count.bytes += data.len(),
                Ok(_) => {}
                Err(_) => count.missed = true,
            }
        }
    }
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_everything_below_once() {
        let at = std::env::temp_dir().join(format!("mochi-files-count-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"a\b\c")).unwrap();
        for (path, size) in [("one", 1), (r"a\ten", 10), (r"a\b\c\hundred", 100)] {
            std::fs::write(at.join(path), vec![0; size]).unwrap();
        }
        // Leads back up, which would never end.
        let mut link = std::process::Command::new("cmd");
        link.args(["/c", "mklink", "/J"]).arg(at.join(r"a\up")).arg(&at);
        assert!(link.output().unwrap().status.success());
        let count = |path: &Path| folder(path, &|| false, &|_| {});
        assert_eq!(count(&at), Some(Count { bytes: 111, missed: false }));
        assert_eq!(count(&at.join("nope")), Some(Count { bytes: 0, missed: true }));
        assert_eq!(folder(&at, &|| true, &|_| {}), None);
        std::fs::remove_dir(at.join(r"a\up")).unwrap();
        std::fs::remove_dir_all(&at).unwrap();
    }
}
