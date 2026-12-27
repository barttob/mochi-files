//! Looking through a folder and everything below it for what a search asks. Only names, sizes, dates and marks are looked at,
//! which Windows gives with the list of a folder. A file is opened only when it has all of that and words are to be in it too, or
//! it is to be there more than once.
//! Nothing is written down.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use files_core::entry::{Entry, Order, sort};
use files_core::search::{self, Clock, Filter, Query};
use files_windows::change::exact;
use files_windows::dates;
use files_windows::spin::spins;

use crate::inside::{self, Look};
use crate::pool::{Pool, THREADS};
use crate::same::{self, Candidate, Found};
use crate::{archive, binned, read};

/// More are of no use to anybody, and each takes room for the way to it.
pub const MOST: usize = 50_000;
/// Entries between two looks at whether anybody still wants them.
const LOOK_UP: usize = 512;
/// When the first ones are told, when it is told that there are none so far, and how long it is until the next.
const FIRST: Duration = Duration::from_millis(60);
const NONE_YET: Duration = Duration::from_millis(300);
const NEXT: Duration = Duration::from_millis(100);
/// So much longer for each one there is already, since the whole list is gone through again.
const EACH: Duration = Duration::from_micros(2);
/// How long the user has to have stopped typing before files are read for it.
const PAUSE: Duration = Duration::from_millis(250);
/// Files that one thread reads before it looks for other work.
const SHARE: usize = 16;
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
    /// So many files are only online, or could not be read.
    pub closed: usize,
}

/// What one folder had.
#[derive(Default)]
struct Had {
    found: Vec<Entry>,
    missed: bool,
    closed: usize,
}

/// What a thread has to do next. Folders are given by their way from the first.
enum Work {
    Folder(PathBuf),
    /// Read these for the words that are to be in them.
    Files(Vec<Entry>),
}

struct Search<'a> {
    root: &'a Path,
    filter: Filter,
    hidden: bool,
    pool: Pool<Work>,
}

impl Search<'_> {
    /// Looks through a folder. What is to be read in it comes before the next folders, or there would soon be a great many.
    fn look(&self, folder: &Path) -> (Had, Vec<Work>) {
        let (mut had, mut below) = (Had::default(), Vec::new());
        let reads = !self.filter.texts().is_empty();
        let same = self.filter.finds_same();
        let mut files = Vec::new();
        // With an empty way it would get a separator at its end.
        let at = if folder.as_os_str().is_empty() { self.root.to_path_buf() } else { self.root.join(folder) };
        let Ok(entries) = std::fs::read_dir(exact(&at)) else {
            had.missed = true;
            return (had, below);
        };
        for (i, entry) in entries.enumerate() {
            if i % LOOK_UP == 0 && self.pool.is_ended() {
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
                    below.push(Work::Folder(folder.join(entry.file_name())));
                } else {
                    had.missed = true;
                }
            }
            if !self.filter.has(&(&found).into()) {
                continue;
            }
            if !reads && !same {
                had.found.push(found.below(folder));
            } else if data.is_file() && !(same && found.size == 0) {
                // All empty files are the same, which helps nobody.
                match marks & read::ONLINE_ONLY == 0 {
                    false => had.closed += 1,
                    true if reads => files.push(found.below(folder)),
                    true => had.found.push(found.below(folder)),
                }
            }
        }
        let mut shares = Vec::new();
        while !files.is_empty() {
            shares.push(Work::Files(files.split_off(files.len().saturating_sub(SHARE))));
        }
        self.pool.first(shares);
        (had, below)
    }

    /// Those of `files` with the words in them.
    fn read(&self, files: Vec<Entry>) -> Had {
        let mut had = Had::default();
        for file in files {
            if self.pool.is_ended() {
                break;
            }
            match inside::look(&self.root.join(file.file_name()), self.filter.texts(), &|| self.pool.is_ended()) {
                Look::Has => had.found.push(file),
                Look::Not => {}
                Look::Closed => had.closed += 1,
            }
        }
        had
    }

    fn work(&self, tell: &Sender<Had>) {
        while let Some(work) = self.pool.next() {
            let (had, below) = match work {
                Work::Folder(folder) => self.look(&folder),
                Work::Files(files) => (self.read(files), Vec::new()),
            };
            self.pool.done(below);
            if (had.missed || had.closed > 0 || !had.found.is_empty()) && tell.send(had).is_err() {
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
pub fn filter(query: Query) -> Filter {
    let (year, month, day) = dates::today();
    let today = search::day(year, month, day).unwrap_or(0);
    let begins = |day| dates::begins(search::date(day)).unwrap_or(day * 86_400);
    query.by(&Clock { today, begins: &begins })
}

/// The same in an archive, in order; None when `root` is not in one.
pub(crate) fn in_archive(root: &Path, query: &Query, hidden: bool, order: Order) -> Option<(Vec<Entry>, Searched)> {
    let Ok(all) = archive::everything(root, hidden)? else {
        return Some((Vec::new(), Searched { missed: 1, ..Searched::default() }));
    };
    if query.looks_inside() {
        // The window says that this cannot be done.
        return Some((Vec::new(), Searched::default()));
    }
    let filter = filter(query.clone());
    let found = all.into_iter().filter(|(_, entry)| filter.has(&entry.into()));
    let mut found: Vec<Entry> = found.map(|(folder, entry)| entry.below(&folder)).collect();
    sort(&mut found, order);
    let more = found.len() > MOST;
    found.truncate(MOST);
    Some((found, Searched { more, ..Searched::default() }))
}

/// The same in the Recycle Bin, not in the folders that are in it.
pub(crate) fn in_bin(query: &Query, order: Order, overtaken: &dyn Fn() -> bool) -> (Vec<Entry>, Searched) {
    let filter = filter(query.clone());
    let mut end = Searched::default();
    let mut found: Vec<Entry> = binned::all().into_iter().filter(|entry| filter.has(&entry.into())).collect();
    if query.looks_inside() {
        found.retain(|entry| {
            // There its whole path is its name.
            let look = || inside::look(Path::new(entry.file_name()), filter.texts(), overtaken);
            let look = if entry.folder || overtaken() { Look::Not } else { look() };
            end.closed += usize::from(look == Look::Closed);
            look == Look::Has
        });
    }
    sort(&mut found, order);
    (found, end)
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
    let same = filter.finds_same();
    let reads = same || !filter.texts().is_empty();
    if reads {
        // Every letter begins another search.
        std::thread::sleep(PAUSE);
        if overtaken() {
            return;
        }
    }
    // A disk that spins is slower with several files at once.
    let threads = if reads && spins(root) == Some(true) { 1 } else { THREADS };
    let search = &Search { root, filter, hidden, pool: Pool::new(Work::Folder(PathBuf::new())) };
    let mut teller = Teller { tell, order, start: Instant::now(), last: None, count: 0, new: Vec::new() };
    let mut end = Searched::default();
    let mut candidates = Vec::new();
    std::thread::scope(|scope| {
        let (tx, had) = channel();
        for _ in 0..threads {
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
                    end.closed += had.closed;
                    if same {
                        candidates.extend(had.found.into_iter().map(Candidate::from));
                    } else {
                        teller.new.extend(had.found);
                    }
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
        search.pool.end();
    });
    if same && !overtaken() {
        same::compare(root, candidates, threads, &mut |found| {
            let Found { entries, closed } = found.unwrap_or_default();
            end.closed += closed;
            // A part of a group would look like all of it.
            if teller.count + teller.new.len() + entries.len() > MOST {
                end.more = true;
                return false;
            }
            teller.new.extend(entries);
            teller.on(false);
            !overtaken()
        });
    }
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
        assert_eq!(gone, (vec![], Searched { missed: 1, ..Searched::default() }));
        let told = RefCell::new(0);
        run(&at, Query::default(), true, Order::default(), &|| true, &|_| *told.borrow_mut() += 1);
        assert_eq!(told.take(), 0, "nobody waits for it any more");

        std::fs::remove_dir(at.join(r"a\up notes")).unwrap();
        std::fs::remove_dir_all(exact(&at)).unwrap();
    }

    #[test]
    fn words_in_files_are_found_and_what_cannot_be_read_is_counted() {
        use std::os::windows::fs::OpenOptionsExt;
        let at = std::env::temp_dir().join(format!("mochi-files-search-inside-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"a\needle in a name")).unwrap();
        let files =
            [("one.txt", "a Needle"), ("two.md", "a needle"), ("three.txt", "needles and pins"), ("no.txt", "x")];
        files.iter().for_each(|(name, what)| std::fs::write(at.join("a").join(name), what).unwrap());
        // More than one thread takes at a time.
        for i in 0..50 {
            std::fs::write(at.join(format!("many {i:02}.log")), if i % 2 == 0 { "needle" } else { "pin" }).unwrap();
        }
        let held = at.join("held.txt");
        std::fs::write(&held, "needle").unwrap();
        let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
        // As the programs for cloud drives mark theirs. It has the word, and must not be opened to find that out.
        let online = at.join("online.txt");
        std::fs::write(&online, "needle").unwrap();
        assert!(Command::new("attrib").arg("+o").arg(&online).status().unwrap().success());

        let (found, end) = search(&at, "text:needle", false);
        assert_eq!((found.len(), end), (28, Searched { closed: 2, ..Searched::default() }), "{found:?}");
        assert!(found.contains(&r"a\one.txt".into()) && !found.contains(&r"a\needle in a name".into()));
        assert_eq!(search(&at, "*.txt text:needle text:pins", false).0, [r"a\three.txt"]);
        assert_eq!(search(&at, "text:\"a needle\"", false).0, [r"a\one.txt", r"a\two.md"]);
        drop(open);
        assert_eq!(search(&at, "held text:needle", false), (vec!["held.txt".into()], Searched::default()));
        std::fs::remove_dir_all(&at).unwrap();
    }

    fn groups(root: &Path, text: &str) -> (Vec<Vec<String>>, Searched) {
        let (all, end) = (RefCell::new(None::<Vec<Entry>>), RefCell::new(None));
        let order = Order::default();
        run(root, Query::parse(text).unwrap(), false, order, &|| false, &|told| match told {
            Told::First(entries) => assert!(all.replace(Some(entries)).is_none()),
            Told::More(more) => merge(all.borrow_mut().as_mut().unwrap(), more, order, &mut []),
            Told::Done(searched) => *end.borrow_mut() = Some(searched),
        });
        let all = all.take().unwrap();
        assert!(all.iter().all(|entry| entry.same > 0));
        let name = |entry: &Entry| entry.file_name().to_string_lossy().into_owned();
        let groups = all.chunk_by(|a, b| a.same == b.same).map(|same| same.iter().map(name).collect());
        (groups.collect(), end.take().unwrap())
    }

    #[test]
    fn duplicates_are_those_with_the_same_contents_and_nothing_else() {
        use std::os::windows::fs::OpenOptionsExt;
        let at = std::env::temp_dir().join(format!("mochi-files-search-same-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"a\zażółć 🍡")).unwrap();
        // Larger than what is read first, and than what is read at a time.
        let large = |last: u8| [vec![7; (1 << 20) + 50_000], vec![last]].concat();
        let files: [(&str, Vec<u8>); 13] = [
            ("large.jpg", large(1)),
            (r"a\another name.jpg", large(1)),
            (r"a\zażółć 🍡\large.jpg", large(1)),
            ("differs at the end.jpg", large(2)),
            ("small.txt", b"small".into()),
            (r"a\small (2).txt", b"small".into()),
            ("as long.txt", b"smalk".into()),
            ("alone.txt", b"alone, and longer".into()),
            ("empty 1", vec![]),
            ("empty 2", vec![]),
            ("held 1", b"held.".into()),
            ("held 2", b"held.".into()),
            ("online", b"small".into()),
        ];
        files.iter().for_each(|(name, what)| std::fs::write(at.join(name), what).unwrap());
        // Another name of the same file takes no room.
        std::fs::hard_link(at.join("alone.txt"), at.join(r"a\linked.txt")).unwrap();
        // As the programs for cloud drives mark theirs: it must not be opened.
        assert!(Command::new("attrib").arg("+o").arg(at.join("online")).status().unwrap().success());
        let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(at.join("held 1")).unwrap();

        let (found, end) = groups(&at, "is:duplicate");
        let larges = ["another name.jpg", "large.jpg", r"zażółć 🍡\large.jpg"];
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].len() == 3 && larges.iter().all(|name| found[0].iter().any(|path| path.ends_with(name))));
        assert_eq!(found[1], [r"a\small (2).txt", "small.txt"]);
        assert_eq!(end, Searched { closed: 2, ..Searched::default() }, "one is held, and one online");
        drop(open);
        assert_eq!(groups(&at, "is:duplicate held").0, [["held 1", "held 2"]]);
        assert_eq!(groups(&at, "is:duplicate type:txt").0, [[r"a\small (2).txt", "small.txt"]]);
        assert_eq!(groups(&at, "is:duplicate text:small type:txt").0.len(), 1);
        assert_eq!(groups(&at, "is:duplicate alone").0.len(), 0);
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn nobody_compares_what_is_not_wanted_any_more() {
        let at = std::env::temp_dir().join(format!("mochi-files-search-stop-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        for i in 0..40 {
            std::fs::write(at.join(i.to_string()), vec![1; 200_000]).unwrap();
        }
        let (start, done) = (Instant::now(), RefCell::new(false));
        let query = Query::parse("is:duplicate").unwrap();
        let overtaken = || start.elapsed() > PAUSE + Duration::from_millis(5);
        run(&at, query, false, Order::default(), &overtaken, &|told| {
            *done.borrow_mut() |= matches!(told, Told::Done(_));
        });
        assert!(!done.take() && start.elapsed() < Duration::from_secs(5));
        std::fs::remove_dir_all(&at).unwrap();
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
