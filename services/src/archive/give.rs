//! Files out of archives for other programs, which know no paths in one: unpacked into a folder of their own in `%TEMP%`, and only
//! once somebody wants them. `tidy` deletes them a day later.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use files_windows::change::exact;

use super::{Archive, source, taken_out};
use crate::copy::{Meter, Plan, Step, Trouble, erase, numbered};

pub(crate) struct Give {
    folder: PathBuf,
    /// Where each is now, and where it will be.
    files: Vec<(PathBuf, PathBuf)>,
}

impl Give {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        Self::into(paths, &taken_out())
    }

    fn into(paths: Vec<PathBuf>, root: &Path) -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let mut hash = DefaultHasher::new();
        (std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed), SystemTime::now()).hash(&mut hash);
        // Another one each time: nobody knows what was done with the last ones.
        let folder = root.join(format!("{:016x}", hash.finish()));
        let mut taken = HashSet::new();
        let place = |from: PathBuf| {
            // Those that a search has found may be called the same.
            let name = from.file_name().unwrap_or(OsStr::new("file"));
            let named = (1..).map(|i| numbered(name, i, false));
            let name = named.into_iter().find(|name| taken.insert(name.to_string_lossy().to_lowercase()));
            let to = folder.join(name.unwrap_or_default());
            (from, to)
        };
        let files = paths.into_iter().map(place).collect();
        Self { folder, files }
    }

    pub fn places(&self) -> Vec<PathBuf> {
        self.files.iter().map(|(_, to)| to.clone()).collect()
    }

    /// Unpacks them all, or none.
    pub fn make(&self, step: &dyn Fn(Step), stopped: &dyn Fn() -> bool) -> Result<(), String> {
        let done = self.unpack(step, stopped);
        done.map_err(|Trouble { path, error }| {
            let _ = erase(&self.folder);
            match error.kind() {
                std::io::ErrorKind::Interrupted => "Stopped: nothing was copied".into(),
                _ => format!("{} cannot be unpacked: {error}", path.file_name().unwrap_or_default().to_string_lossy()),
            }
        })
    }

    fn unpack(&self, step: &dyn Fn(Step), stopped: &dyn Fn() -> bool) -> Result<(), Trouble> {
        // Open until all of it is done, instead of once for each file.
        let _open = self.files.first().and_then(|(from, _)| source(from));
        let plans = self.files.iter().map(|(from, to)| Ok((Plan::new(from, stopped)?, to)));
        let plans: Vec<_> = plans.collect::<Result<_, _>>()?;
        fs::create_dir_all(&self.folder).map_err(crate::copy::at(&self.folder))?;
        let mut meter = Meter::new(plans.iter().map(|(plan, _)| plan.cost()).sum(), step, stopped);
        plans.iter().try_for_each(|(plan, to)| plan.run(to, false, false, &mut meter).map(drop))
    }
}

/// How many bytes these are when they are unpacked; None when one of them cannot be found.
pub(crate) fn size(paths: &[PathBuf]) -> Option<u64> {
    let _open: Option<std::io::Result<(std::sync::Arc<Archive>, PathBuf)>> =
        paths.first().and_then(|path| source(path));
    let size =
        |path: &PathBuf| Plan::new(path, &|| false).ok().map(|plan| plan.each().map(|(.., size)| size).sum::<u64>());
    paths.iter().map(size).sum()
}

/// Whether something in `folder` was written to since that was made: somebody's work, which must not go. What is unpacked has
/// the date that its archive gives it.
pub(super) fn is_used(folder: &Path) -> bool {
    let Ok(made) = fs::metadata(exact(folder)).and_then(|about| about.created()) else { return true };
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        for entry in fs::read_dir(exact(&folder)).into_iter().flatten().flatten() {
            let Ok(about) = entry.metadata() else { return true };
            if about.is_dir() {
                waiting.push(folder.join(entry.file_name()));
            } else if about.modified().is_ok_and(|at| at > made) && !about.permissions().readonly() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, make};
    use super::super::{STAY, tidy_in};
    use super::*;
    use std::time::Duration;

    #[test]
    fn they_come_whole_or_not_at_all_and_go_unless_somebody_wrote_into_them() {
        let at = Folder::new("give");
        let (zip, root) = (at.0.join("a.zip"), at.0.join("out"));
        make(&zip, &[("dir/letter.txt", "Dear"), ("dir/in/x", "xx"), ("letter.txt", "Other"), ("big", "12345")]);
        let paths = vec![zip.join("dir"), zip.join(r"dir\letter.txt"), zip.join("letter.txt")];
        assert_eq!(size(&paths), Some(6 + 4 + 5));
        assert_eq!(size(&[zip.join("gone")]), None);
        let give = Give::into(paths.clone(), &root);
        assert!(!root.exists(), "nothing until somebody wants them");
        give.make(&|_| {}, &|| false).unwrap();
        let [dir, first, second] = &give.places()[..] else { panic!() };
        assert_eq!(fs::read(dir.join(r"in\x")).unwrap(), b"xx");
        assert_eq!((fs::read(first).unwrap(), fs::read(second).unwrap()), (b"Dear".to_vec(), b"Other".to_vec()));
        assert!(second.ends_with("letter (2).txt") && !fs::metadata(first).unwrap().permissions().readonly());

        let stopped = Give::into(paths.clone(), &root);
        assert!(stopped.make(&|_| {}, &|| true).unwrap_err().contains("Stopped") && !stopped.folder.exists());
        let bad = Give::into(vec![zip.join("big"), zip.join("gone")], &root);
        assert!(bad.make(&|_| {}, &|| false).is_err() && !bad.folder.exists());

        let used = Give::into(paths, &root);
        used.make(&|_| {}, &|| false).unwrap();
        fs::write(used.places()[0].join("letter.txt"), "my own words").unwrap();
        tidy_in(&root, STAY);
        assert!(give.folder.exists());
        tidy_in(&root, Duration::ZERO);
        assert!(!give.folder.exists() && used.folder.exists(), "what somebody has written stays");
    }
}
