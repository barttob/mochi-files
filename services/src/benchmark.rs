//! What `mochi-files benchmark` does with folders: makes a large one of its own, and has it read and looked through by the same
//! code as the window.

use std::cell::{Cell, OnceCell};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use files_core::entry::{Entry, Order};
use files_core::search::Query;

use crate::copy::erase;
use crate::follow::{self, Follow};
use crate::search;

/// Names as people have them, with numbers that sort as numbers.
const NAMES: [(&str, &str); 8] = [
    ("IMG_", ".jpg"),
    ("Holiday in Kyoto ", ".mp4"),
    ("report ", ".docx"),
    ("Invoice 2026-", ".pdf"),
    ("zażółć ", ".txt"),
    ("backup.", ".tar.gz"),
    ("Mochi Shell ", ".exe"),
    ("notes ", ".md"),
];
const THREADS: usize = 8;

/// A folder of its own in `%TEMP%`, which goes with this.
pub struct Files {
    root: PathBuf,
    pub folder: PathBuf,
    /// Settings with every default.
    pub config: PathBuf,
}

impl Drop for Files {
    fn drop(&mut self) {
        // Only what was made here, in a folder that was not there before.
        let _ = erase(&self.root);
    }
}

impl Files {
    /// With `count` empty files.
    pub fn make(count: usize) -> io::Result<Self> {
        let root = std::env::temp_dir().join(format!("mochi-files-benchmark-{}", std::process::id()));
        fs::create_dir(&root)?;
        let files = Self { folder: root.join("files"), config: root.join("files.toml"), root };
        fs::create_dir(&files.folder)?;
        File::create_new(&files.config)?;
        let made = |thread: usize| {
            (thread..count).step_by(THREADS).try_for_each(|i| {
                let (stem, extension) = NAMES[i % NAMES.len()];
                File::create_new(files.folder.join(format!("{stem}{}{extension}", i / NAMES.len()))).map(drop)
            })
        };
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..THREADS).map(|thread| scope.spawn(move || made(thread))).collect();
            threads.into_iter().try_for_each(|thread| thread.join().unwrap_or(Err(io::ErrorKind::Other.into())))
        })?;
        Ok(files)
    }
}

/// How long it took from asking for a folder.
pub struct Read {
    /// Until there was something to show.
    pub first: Duration,
    /// Until everything was there, in order.
    pub all: Duration,
    pub entries: Vec<Entry>,
}

/// Reads `folder` as a window does that shows nothing of it yet.
pub fn read(folder: &Path) -> Result<Read, String> {
    let (order, rule) = (Order::default(), OnceCell::new());
    let follow = Follow {
        folder: folder.into(),
        hidden: false,
        order,
        parts: true,
        stop: None,
        rules: None,
        ordered: true,
        rule,
    };
    let (start, first, all) = (Instant::now(), Cell::new(None), Cell::new(None));
    follow.run(&|| false, &|told| {
        let passed = start.elapsed();
        first.set(first.get().or(Some(passed)));
        if let follow::Told::All(entries, _) = told {
            all.set(Some((passed, entries)));
        }
    });
    let (all, entries) = all.take().ok_or("nothing was read")?;
    Ok(Read { first: first.get().unwrap_or(all), all, entries: entries? })
}

/// How long Windows takes to list `folder`, with nothing done to what it says: nobody can be quicker.
pub fn list(folder: &Path) -> io::Result<Duration> {
    let start = Instant::now();
    let count = fs::read_dir(folder)?.flatten().count();
    std::hint::black_box(count);
    Ok(start.elapsed())
}

/// Finds what `text` asks for in `folder` and below, without an index. How long that takes, and how many there are.
pub fn find(folder: &Path, text: &str) -> Result<(Duration, usize), String> {
    let query = Query::parse(text).map_err(|_| "that is nothing to look for")?;
    let (start, count) = (Instant::now(), Cell::new(0));
    search::run(folder, query, false, Order::default(), &|| false, &|told| {
        if let search::Told::First(found) | search::Told::More(found) = told {
            count.set(count.get() + found.len());
        }
    });
    Ok((start.elapsed(), count.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_made_read_looked_through_and_gone_again() {
        let files = Files::make(1000).unwrap();
        let read = read(&files.folder).unwrap();
        assert!(read.entries.len() == 1000 && read.first <= read.all);
        assert_eq!(find(&files.folder, "kyoto").unwrap().1, 125);
        assert!(list(&files.folder).is_ok() && Files::make(1).is_err(), "never into one that is there");
        let root = files.root.clone();
        assert!(root.exists());
        drop(files);
        assert!(!root.exists());
    }
}
