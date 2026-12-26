//! Looking through a folder and everything below it for what a search asks. Only names, sizes, dates and marks are looked at,
//! which Windows gives with the list of a folder: no file is opened, and nothing is written down.

use std::collections::VecDeque;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use files_core::entry::{Entry, Order, sort};
use files_core::search::{self, Clock, Filter, Query};
use files_windows::change::exact;
use files_windows::dates;

use crate::{archive, read};

/// More are of no use to anybody, and each takes room for the way to it.
pub const MOST: usize = 50_000;
/// Threads that look through folders at the same time: most of it is waiting for the disk or a server.
const THREADS: usize = 8;
/// Entries between two looks at whether anybody still wants them.
const LOOK_UP: usize = 512;
/// When the first ones are told, when it is told that there are none so far, and how long it is until the next.
const FIRST: Duration = Duration::from_millis(60);
const NONE_YET: Duration = Duration::from_millis(300);
const NEXT: Duration = Duration::from_millis(100);
/// So much longer for each one there is already, since the whole list is gone through again.
const EACH: Duration = Duration::from_micros(2);
/// RECALL_ON_OPEN on a folder: what is in it is not known on this PC.
pub(crate) const FOLDER_ONLINE: u32 = 0x4_0000;

/// What there is to tell of a search.
#[derive(Debug)]
pub(crate) enum Told {
    /// The first ones, in order, or that there are none so far.
    First(Vec<Entry>),
    /// Others, in order.
    More(Vec<Entry>),
    Done(Searched),
}

/// How a search ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Searched {
    /// So many folders could not be looked into.
    pub missed: usize,
    /// There are more than are shown.
    pub more: bool,
}

/// What one folder had.
#[derive(Default)]
struct Had {
    found: Vec<Entry>,
    missed: bool,
}

/// The folders still to be looked through, by their way from the first, and how many are being looked through.
#[derive(Default)]
struct Waiting {
    folders: VecDeque<PathBuf>,
    busy: usize,
}

struct Search<'a> {
    root: &'a Path,
    filter: Filter,
    hidden: bool,
    waiting: Mutex<Waiting>,
    /// Something is in there, or nothing will ever be.
    news: Condvar,
    ended: AtomicBool,
}

impl Search<'_> {
    fn end(&self) {
        // Under the lock, or a thread about to wait would not hear of it.
        let _waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        self.ended.store(true, Ordering::Relaxed);
        self.news.notify_all();
    }

    /// The next folder, those near the first before those further down; None once there is none and will be none.
    fn next(&self) -> Option<PathBuf> {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if self.ended.load(Ordering::Relaxed) || (waiting.folders.is_empty() && waiting.busy == 0) {
                return None;
            }
            if let Some(folder) = waiting.folders.pop_front() {
                waiting.busy += 1;
                return Some(folder);
            }
            waiting = self.news.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn done(&self, below: Vec<PathBuf>) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.busy -= 1;
        waiting.folders.extend(below);
        self.news.notify_all();
    }

    fn look(&self, folder: &Path) -> (Had, Vec<PathBuf>) {
        let (mut had, mut below) = (Had::default(), Vec::new());
        // With an empty way it would get a separator at its end.
        let at = if folder.as_os_str().is_empty() { self.root.to_path_buf() } else { self.root.join(folder) };
        let Ok(entries) = std::fs::read_dir(exact(&at)) else {
            had.missed = true;
            return (had, below);
        };
        for (i, entry) in entries.enumerate() {
            if i % LOOK_UP == 0 && self.ended.load(Ordering::Relaxed) {
                break;
            }
            let Ok((entry, data)) = entry.and_then(|entry| entry.metadata().map(|data| (entry, data))) else {
                had.missed = true;
                continue;
            };
            let marks = data.file_attributes();
            let shown = read::entry(entry.file_name(), marks, data.file_size(), data.last_write_time(), self.hidden);
            let Some(found) = shown else { continue };
            // A link leads elsewhere, or to a folder that is looked through already.
            if data.is_dir() {
                if marks & FOLDER_ONLINE == 0 {
                    below.push(folder.join(entry.file_name()));
                } else {
                    had.missed = true;
                }
            }
            if self.filter.has(&(&found).into()) {
                had.found.push(found.below(folder));
            }
        }
        (had, below)
    }

    fn work(&self, tell: &Sender<Had>) {
        while let Some(folder) = self.next() {
            let (had, below) = self.look(&folder);
            self.done(below);
            if (had.missed || !had.found.is_empty()) && tell.send(had).is_err() {
                return;
            }
        }
    }
}

/// What is told and when.
struct Teller<'a> {
    tell: &'a dyn Fn(Told),
    order: Order,
    start: Instant,
    /// When something was told last; nothing was yet.
    last: Option<Instant>,
    count: usize,
    new: Vec<Entry>,
}

impl Teller<'_> {
    /// Tells what is new, if it is time for that, or `now`.
    fn on(&mut self, now: bool) {
        let due = match self.last {
            Some(last) => !self.new.is_empty() && last.elapsed() >= NEXT + EACH * self.count as u32,
            None => self.start.elapsed() >= if self.new.is_empty() { NONE_YET } else { FIRST },
        };
        if !(due || now) {
            return;
        }
        let mut new = std::mem::take(&mut self.new);
        self.count += new.len();
        sort(&mut new, self.order);
        if self.last.replace(Instant::now()).is_none() {
            (self.tell)(Told::First(new));
        } else if !new.is_empty() {
            (self.tell)(Told::More(new));
        }
    }
}

/// `query` by the clock where the user is.
pub(crate) fn filter(query: Query) -> Filter {
    let (year, month, day) = dates::today();
    let today = search::day(year, month, day).unwrap_or(0);
    let begins = |day| dates::begins(search::date(day)).unwrap_or(day * 86_400);
    query.by(&Clock { today, begins: &begins })
}

/// The same in an archive, in order; None when `root` is not in one.
pub(crate) fn in_archive(root: &Path, query: &Query, hidden: bool, order: Order) -> Option<(Vec<Entry>, Searched)> {
    let Ok(all) = archive::everything(root, hidden)? else {
        return Some((Vec::new(), Searched { missed: 1, more: false }));
    };
    let filter = filter(query.clone());
    let found = all.into_iter().filter(|(_, entry)| filter.has(&entry.into()));
    let mut found: Vec<Entry> = found.map(|(folder, entry)| entry.below(&folder)).collect();
    sort(&mut found, order);
    let more = found.len() > MOST;
    found.truncate(MOST);
    Some((found, Searched { missed: 0, more }))
}

/// Finds what `query` asks for in `root` and below, until it is `overtaken`. Hidden files count only when they are shown.
pub(crate) fn run(
    root: &Path,
    query: Query,
    hidden: bool,
    order: Order,
    overtaken: &dyn Fn() -> bool,
    tell: &dyn Fn(Told),
) {
    let filter = filter(query);
    let first = Waiting { folders: [PathBuf::new()].into(), busy: 0 };
    let (waiting, news, ended) = (Mutex::new(first), Condvar::new(), AtomicBool::new(false));
    let search = &Search { root, filter, hidden, waiting, news, ended };
    let mut teller = Teller { tell, order, start: Instant::now(), last: None, count: 0, new: Vec::new() };
    let mut end = Searched::default();
    std::thread::scope(|scope| {
        let (tx, had) = channel();
        for _ in 0..THREADS {
            let tx = tx.clone();
            let thread = std::thread::Builder::new().name("files-search".into());
            // With fewer threads it only takes longer.
            let _ = thread.spawn_scoped(scope, move || search.work(&tx));
        }
        drop(tx);
        loop {
            match had.recv_timeout(FIRST / 4) {
                Ok(had) => {
                    end.missed += usize::from(had.missed);
                    teller.new.extend(had.found);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let room = MOST - teller.count;
            if teller.new.len() > room {
                teller.new.truncate(room);
                end.more = true;
                break;
            }
            if overtaken() {
                break;
            }
            teller.on(false);
        }
        search.end();
    });
    if !overtaken() {
        teller.on(true);
        tell(Told::Done(end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::changes::merge;
    use std::cell::RefCell;
    use std::process::Command;

    fn search(root: &Path, text: &str, hidden: bool) -> (Vec<String>, Searched) {
        let (all, end) = (RefCell::new(None::<Vec<Entry>>), RefCell::new(None));
        let order = Order::default();
        run(root, Query::parse(text).unwrap(), hidden, order, &|| false, &|told| match told {
            Told::First(entries) => assert!(all.replace(Some(entries)).is_none()),
            Told::More(more) => merge(all.borrow_mut().as_mut().unwrap(), more, order, &mut []),
            Told::Done(searched) => *end.borrow_mut() = Some(searched),
        });
        let path = |entry: &Entry| entry.file_name().to_string_lossy().into_owned();
        (all.take().unwrap().iter().map(path).collect(), end.take().unwrap())
    }

    #[test]
    fn finds_files_and_folders_below_by_their_way_and_ends_with_links_in_circles() {
        let at = std::env::temp_dir().join(format!("mochi-files-search-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"a\notes\deep")).unwrap();
        std::fs::create_dir_all(at.join("secret")).unwrap();
        for (path, size) in
            [("notes.txt", 1), (r"a\notes\deep\My Notes.md", 2000), (r"a\other", 1), (r"secret\notes", 1)]
        {
            std::fs::write(at.join(path), vec![0; size]).unwrap();
        }
        // Names that Windows would tidy into others.
        let dots = exact(&at.join("a")).join("dots.");
        std::fs::create_dir(&dots).unwrap();
        std::fs::write(dots.join("notes "), "").unwrap();
        assert!(Command::new("attrib").arg("+h").arg(at.join("secret")).status().unwrap().success());
        let mut link = Command::new("cmd");
        link.args(["/c", "mklink", "/J"]).arg(at.join(r"a\up notes")).arg(&at);
        assert!(link.output().unwrap().status.success());

        let (found, end) = search(&at, "notes", false);
        let all = [r"a\notes", r"a\up notes", r"a\notes\deep\My Notes.md", r"a\dots.\notes ", "notes.txt"];
        assert_eq!((&found[..], end), (&all.map(String::from)[..], Searched::default()));
        assert!(search(&at, "notes", true).0.contains(&r"secret\notes".to_string()));
        assert_eq!(search(&at, "notes size:1kb date:today", false).0, [r"a\notes\deep\My Notes.md"]);
        assert_eq!(search(&at, "nothing", false), (vec![], Searched::default()));
        let gone = search(&at.join("nope"), "x", false);
        assert_eq!(gone, (vec![], Searched { missed: 1, more: false }));
        let told = RefCell::new(0);
        run(&at, Query::default(), true, Order::default(), &|| true, &|_| *told.borrow_mut() += 1);
        assert_eq!(told.take(), 0, "nobody waits for it any more");

        std::fs::remove_dir(at.join(r"a\up notes")).unwrap();
        std::fs::remove_dir_all(exact(&at)).unwrap();
    }

    /// Run with `--release --ignored --nocapture`, a folder in `MOCHI_MEASURE` and what to look for in `MOCHI_QUERY`.
    #[test]
    #[ignore = "measures"]
    fn measure_a_search() {
        let folder = PathBuf::from(std::env::var_os("MOCHI_MEASURE").expect("a folder to look through"));
        let query = std::env::var("MOCHI_QUERY").unwrap_or_default();
        for _ in 0..3 {
            let (start, count) = (Instant::now(), RefCell::new(0));
            run(&folder, Query::parse(&query).unwrap(), true, Order::default(), &|| false, &|told| match told {
                Told::First(entries) => {
                    println!("{:?}: first {}", start.elapsed(), entries.len());
                    *count.borrow_mut() += entries.len();
                }
                Told::More(more) => *count.borrow_mut() += more.len(),
                Told::Done(end) => println!("{:?}: all {}, {end:?}", start.elapsed(), count.borrow()),
            });
        }
    }
}
