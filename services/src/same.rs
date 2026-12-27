//! Files that are there more than once. Only files of the same size are opened; of those the beginning is read first, and all of a
//! file only where that is the same too. What is the same as a whole has the same SHA-256.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::Read;
use std::ops::Range;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use files_core::entry::Entry;
use files_windows::change;
use files_windows::digest::Digest;

use crate::{inside, read};

/// So much of the beginning tells most files apart.
const HEAD: u64 = 16 << 10;
/// So much is read at a time.
const PIECE: usize = 1 << 20;
/// How often it is asked whether anybody still wants to know.
const BEAT: Duration = Duration::from_millis(15);

type Sum = [u8; 32];

/// A file that may be there more than once. There can be a million, so it has only what is needed to make its entry again.
pub(crate) struct Candidate {
    way: Box<OsStr>,
    size: u64,
    modified: i64,
    hidden: bool,
    own_icon: bool,
    pictured: bool,
}

impl From<Entry> for Candidate {
    fn from(entry: Entry) -> Self {
        let Entry { size, modified, hidden, own_icon, pictured, .. } = entry;
        Self { way: entry.file_name().into(), size, modified, hidden, own_icon, pictured }
    }
}

impl Candidate {
    fn entry(&self, same: u32) -> Entry {
        let way = Path::new(&self.way);
        let name = way.file_name().unwrap_or(&self.way).to_os_string();
        let mut entry = Entry::new(name, false, self.size, self.modified, self.hidden);
        (entry.own_icon, entry.pictured) = (self.own_icon, self.pictured);
        entry.same = same;
        entry.below(way.parent().unwrap_or(Path::new("")))
    }
}

/// What came of files of one size.
#[derive(Default)]
pub(crate) struct Found {
    /// Those with others like them, whole groups.
    pub entries: Vec<Entry>,
    /// So many could not be read.
    pub closed: usize,
}

/// Compares `files`, which are below `root`, the largest first. `tell` hears what was found, or None when there is nothing new for a
/// while, and says whether to go on.
pub(crate) fn compare(
    root: &Path,
    mut files: Vec<Candidate>,
    threads: usize,
    tell: &mut dyn FnMut(Option<Found>) -> bool,
) {
    files.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.way.cmp(&b.way)));
    let mut at = 0;
    let sizes = files.chunk_by(|a, b| a.size == b.size).map(|like| {
        at += like.len();
        at - like.len()..at
    });
    let sizes: Vec<Range<usize>> = sizes.filter(|like| like.len() > 1).collect();
    let (next, ended) = (AtomicUsize::new(0), AtomicBool::new(false));
    let one = Compare { root, files: &files, ended: &ended };
    std::thread::scope(|scope| {
        let (tx, found) = channel();
        for _ in 0..threads {
            let (tx, one, next, sizes) = (tx.clone(), &one, &next, &sizes);
            let thread = std::thread::Builder::new().name("files-same".into());
            // With fewer threads it only takes longer.
            let _ = thread.spawn_scoped(scope, move || {
                while let Some(like) = sizes.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = one.size(like.clone());
                    if one.is_ended() || ((!found.entries.is_empty() || found.closed > 0) && tx.send(found).is_err()) {
                        return;
                    }
                }
            });
        }
        drop(tx);
        loop {
            let found = match found.recv_timeout(BEAT) {
                Ok(found) => Some(found),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if !tell(found) {
                break;
            }
        }
        ended.store(true, Ordering::Relaxed);
    });
}

struct Compare<'a> {
    root: &'a Path,
    files: &'a [Candidate],
    ended: &'a AtomicBool,
}

impl Compare<'_> {
    fn is_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// Which of these, all of one size, are the same.
    fn size(&self, like: Range<usize>) -> Found {
        let mut out = Found::default();
        let size = self.files[like.start].size;
        for mut heads in self.alike(like, HEAD, &mut out.closed) {
            // Two names of one file are no copies: without one of them there would be no more room.
            let mut known = HashSet::new();
            heads.retain(|&i| {
                let id = change::id(&self.path(i));
                id.is_ok_and(|id| known.insert(id.parts()))
            });
            let whole = match heads.len() {
                0 | 1 => continue,
                _ if size <= HEAD => vec![heads],
                _ => self.alike(heads, u64::MAX, &mut out.closed),
            };
            for same in whole {
                // Larger files have smaller numbers, so they come first.
                let number = same[0] as u32 + 1;
                out.entries.extend(same.into_iter().map(|i| self.files[i].entry(number)));
            }
        }
        out
    }

    fn path(&self, i: usize) -> std::path::PathBuf {
        self.root.join(Path::new(&self.files[i].way))
    }

    /// Those that are the same in their first `most` bytes, where there are several, each group in order.
    fn alike(&self, files: impl IntoIterator<Item = usize>, most: u64, closed: &mut usize) -> Vec<Vec<usize>> {
        let mut sums: HashMap<Sum, Vec<usize>> = HashMap::new();
        for i in files {
            if self.is_ended() {
                return Vec::new();
            }
            match self.sum(i, most) {
                Some(sum) => sums.entry(sum).or_default().push(i),
                None => *closed += 1,
            }
        }
        sums.into_values().filter(|same| same.len() > 1).collect()
    }

    /// None when it cannot be read, or is not as it was when its folder was looked into.
    fn sum(&self, i: usize, most: u64) -> Option<Sum> {
        let known = &self.files[i];
        let file = inside::open(&self.path(i))?;
        let still = || {
            file.metadata().is_ok_and(|data| {
                (data.file_size(), read::seconds(data.last_write_time())) == (known.size, known.modified)
            })
        };
        let mut digest = Digest::new().ok()?;
        let wanted = known.size.min(most);
        let mut piece = Vec::with_capacity(wanted.min(PIECE as u64) as usize);
        let mut left = wanted;
        while left > 0 && !self.is_ended() {
            piece.clear();
            let read = (&file).take(left.min(PIECE as u64)).read_to_end(&mut piece).ok()?;
            if read == 0 {
                return None;
            }
            digest.add(&piece).ok()?;
            left -= read as u64;
        }
        // After reading, so that what was written meanwhile is noticed.
        still().then(|| digest.end().ok()).flatten()
    }
}
