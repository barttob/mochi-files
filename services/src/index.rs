//! An index of the names on the drives, for a search that need not read every folder. A helper keeps it: this program again, which
//! ends with the window. What it knows goes into a file for each drive, and the next time it looks up in the drive's own journal
//! what has changed since. A drive without a journal has no index, and is searched as if there were none.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use files_core::entry::Entry;
use files_core::index::{self, Item, Listing, Names};
use files_core::search::{Filter, Query};
use files_windows::journal::{Journal, Place};
use files_windows::list::{self, Folder};

use crate::helper::Helper;
use crate::pipe::{read, read_path, read_upto, write, write_path};
use crate::read::seconds;
use crate::search::{FOLDER_ONLINE, MOST, Searched, filter};
use crate::{keep, read};

/// The first argument that makes this program the helper; the folder for its files comes after it.
pub const ROLE: &str = "index-helper";
/// How long an answer may take. A drive that was not looked at for weeks has much to catch up with.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether the answer is still wanted.
const LOOK: Duration = Duration::from_millis(5);
/// Helpers that may fail one after the other before there are no more.
const STRIKES: usize = 3;
/// How often it catches up while nobody asks, so that there is never much to do.
const BEAT: Duration = Duration::from_secs(5 * 60);
/// After so many folders were read again the file is written anew.
const WORTH: usize = 2000;
/// Folders read before they are taken over together.
const BATCH: usize = 2000;
/// Threads that read folders, in the background and for somebody who waits; and that look through the names.
const THREADS: [usize; 2] = [3, 8];
/// Names a thread looks through at a time.
const SHARE: usize = 1 << 14;
/// The longest answer in bytes: more is nothing of ours.
const LONGEST: u32 = 1 << 30;
/// The start of a file, with the number of its form.
const MARK: u32 = 0x3149_464D;

/// A question: what `text` finds in `folder` and below.
struct Question {
    folder: PathBuf,
    text: String,
    hidden: bool,
}

/// What was found; None when that folder is in no index, or not yet.
type Answer = Option<(Vec<Entry>, Searched)>;

/// One drive.
struct Drive {
    letter: char,
    /// Its first folder.
    root: PathBuf,
    /// The number of its file system.
    number: u32,
    names: Names,
    /// So far the journal is known.
    place: Place,
    /// Folders read again since the file was written.
    since: usize,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How the folder of this number at `path` is now. None when it is not there any more: what held it is told of too.
fn listing(path: &Path, number: u64) -> Option<Listing> {
    let refused = |modified| Some(Listing { folder: number, modified, items: None });
    let folder = match Folder::open(path) {
        Ok(folder) => folder,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return refused(0),
        Err(_) => return None,
    };
    // Another may have its name by now.
    let about = folder.about().ok().filter(|about| about.number == number)?;
    let Ok(items) = folder.items() else { return refused(seconds(about.written)) };
    let item = |item: list::Item| {
        let is_folder = item.attributes & read::FOLDER != 0;
        // What is marked as Windows' own never shows, nor what is in there.
        let entry = read::entry(item.name, item.attributes, item.size, item.written, true)?;
        let folder = (is_folder && !item.link).then_some(item.number);
        Some(Item { entry, folder, missed: folder.is_some() && item.attributes & FOLDER_ONLINE != 0 })
    };
    let items = items.into_iter().filter_map(item).collect();
    Some(Listing { folder: number, modified: seconds(about.written), items: Some(items) })
}

impl Drive {
    /// The drive with this letter, from its file or read anew. An error when it has no journal.
    fn start(letter: char, file: Option<&Path>) -> io::Result<Self> {
        Self::at(letter, format!(r"{letter}:\").into(), file)
    }

    /// The same for only what is in `root`.
    fn at(letter: char, root: PathBuf, file: Option<&Path>) -> io::Result<Self> {
        let journal = Journal::open(letter)?;
        let about = Folder::open(&root)?.about()?;
        let known =
            file.and_then(|file| fs::read(file).ok()).and_then(|bytes| Self::from_bytes(&bytes, letter, root.clone()));
        if let Some((mut drive, again)) = known.filter(|(drive, _)| drive.number == about.drive) {
            drive.look(again, true);
            if drive.catch_up(true).is_ok() {
                return Ok(drive);
            }
        }
        // The place first: what changes meanwhile is looked at again.
        let place = journal.end()?;
        drop(journal);
        let names = Names::new(about.number);
        let mut drive = Self { letter, root, number: about.drive, names, place, since: WORTH };
        drive.look(vec![about.number], true);
        drive.catch_up(true)?;
        Ok(drive)
    }

    /// Reads these folders, and all that are new in them.
    fn look(&mut self, folders: Vec<u64>, background: bool) {
        let mut waiting = folders;
        // Not where they were. What held them tells where they are now, if they are anywhere.
        let mut away: Vec<(PathBuf, u64)> = Vec::new();
        loop {
            if waiting.is_empty() {
                // Those whose place is still not known stay in line: one of the others may hold them.
                let elsewhere = |(path, number): &(PathBuf, u64)| {
                    self.names.path(*number).is_some_and(|now| self.root.join(now) != *path)
                };
                let (moved, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut away).into_iter().partition(elsewhere);
                away = rest;
                waiting.extend(moved.into_iter().map(|(_, number)| number));
                if waiting.is_empty() {
                    return;
                }
            }
            let batch = waiting.split_off(waiting.len().saturating_sub(BATCH));
            self.since += batch.len();
            let mut there: Vec<(PathBuf, u64)> = Vec::with_capacity(batch.len());
            for number in batch {
                match self.names.path(number) {
                    Some(path) => there.push((self.root.join(path), number)),
                    None => away.push((PathBuf::new(), number)),
                }
            }
            let next = AtomicUsize::new(0);
            let found = Mutex::new((Vec::with_capacity(there.len()), Vec::new()));
            std::thread::scope(|scope| {
                for _ in 0..THREADS[usize::from(!background)].min(there.len()) {
                    scope.spawn(|| {
                        if background {
                            list::step_back();
                        }
                        while let Some((path, number)) = there.get(next.fetch_add(1, Ordering::Relaxed)) {
                            match listing(path, *number) {
                                Some(listing) => lock(&found).0.push(listing),
                                None => lock(&found).1.push((path.clone(), *number)),
                            }
                        }
                    });
                }
            });
            let (listings, missing) = found.into_inner().unwrap_or_else(PoisonError::into_inner);
            away.extend(missing);
            waiting.extend(self.names.update(listings));
        }
    }

    /// Looks again where something has changed since the last time. An error when that is not known any more.
    fn catch_up(&mut self, background: bool) -> io::Result<()> {
        let mut changed = HashSet::new();
        // Open only for this moment, or the drive could not be ejected.
        let journal = Journal::open(self.letter)?;
        let place = journal.since(self.place, &mut |folder| _ = changed.insert(folder))?;
        drop(journal);
        self.place = place.ok_or(io::ErrorKind::NotFound)?;
        self.look(changed.into_iter().filter(|&folder| self.names.knows(folder)).collect(), background);
        Ok(())
    }

    fn find(&self, folder: u64, filter: &Filter, hidden: bool) -> Answer {
        let reach = self.names.below(folder, hidden)?;
        let rows = self.names.rows();
        let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let look = || {
            let (mut entries, mut missed) = (Vec::new(), 0);
            loop {
                let from = next.fetch_add(SHARE, Ordering::Relaxed);
                if from >= rows.end || count.load(Ordering::Relaxed) > MOST {
                    return (entries, missed);
                }
                let share = from..(from + SHARE).min(rows.end);
                let found = self.names.find(share, &reach, filter, &|found| found > MOST);
                count.fetch_add(found.entries.len(), Ordering::Relaxed);
                entries.extend(found.entries);
                missed += found.missed;
            }
        };
        let (mut entries, mut end) = (Vec::new(), Searched::default());
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..THREADS[1]).map(|_| scope.spawn(look)).collect();
            for (found, missed) in threads.into_iter().filter_map(|thread| thread.join().ok()) {
                entries.extend(found);
                end.missed += missed;
            }
        });
        end.more = entries.len() > MOST;
        entries.truncate(MOST);
        Some((entries, end))
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(MARK.to_le_bytes());
        out.extend(self.number.to_le_bytes());
        out.extend(self.place.journal.to_le_bytes());
        out.extend(self.place.next.to_le_bytes());
        self.names.write(&mut out);
        out
    }

    fn from_bytes(bytes: &[u8], letter: char, root: PathBuf) -> Option<(Self, Vec<u64>)> {
        let (mut head, names) = bytes.split_at_checked(24)?;
        if read(&mut head).ok()? != MARK {
            return None;
        }
        let number = read(&mut head).ok()?;
        let (journal, next) = head.split_at_checked(8)?;
        let place = Place {
            journal: u64::from_le_bytes(journal.try_into().ok()?),
            next: i64::from_le_bytes(next.try_into().ok()?),
        };
        let (names, again) = Names::read(names)?;
        Some((Self { letter, root, number, names, place, since: 0 }, again))
    }
}

/// The file of a drive.
fn file(folder: &Path, letter: char) -> PathBuf {
    folder.join(format!("{letter}.names"))
}

/// Has every drive that can have an index get one, and keeps them up to date.
fn gather(drives: &Mutex<Vec<Drive>>, folder: Option<&Path>) {
    list::step_back();
    loop {
        let known: Vec<char> = lock(drives).iter().map(|drive| drive.letter).collect();
        for letter in list::drives().into_iter().filter(|letter| !known.contains(letter)) {
            let file = folder.map(|folder| file(folder, letter));
            if let Ok(drive) = Drive::start(letter, file.as_deref()) {
                lock(drives).push(drive);
            }
        }
        // One whose journal was begun anew is read again the next time.
        lock(drives).retain_mut(|drive| drive.catch_up(true).is_ok());
        for letter in list::drives() {
            let bytes =
                lock(drives).iter_mut().find(|drive| drive.letter == letter && drive.since >= WORTH).map(|drive| {
                    drive.since = 0;
                    drive.bytes()
                });
            if let (Some(folder), Some(bytes)) = (folder, bytes) {
                // Without one it takes longer the next time.
                let _ = keep::write(&file(folder, letter), &bytes);
            }
        }
        std::thread::sleep(BEAT);
    }
}

fn answer(drives: &Mutex<Vec<Drive>>, question: &Question) -> Answer {
    let query = Query::parse(&question.text).ok()?;
    // By its number and not its path, which may lead through a link.
    let about = Folder::open(&question.folder).ok()?.about().ok()?;
    let mut drives = lock(drives);
    let at = drives.iter().position(|drive| drive.number == about.drive)?;
    if drives[at].catch_up(false).is_err() {
        drives.remove(at);
        return None;
    }
    drives[at].find(about.number, &filter(query), question.hidden)
}

fn ask(question: &Question) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    write_path(&mut out, &question.folder)?;
    write_path(&mut out, Path::new(&question.text))?;
    write(&mut out, question.hidden.into())?;
    Ok(out)
}

fn hear_question(from: &mut impl Read) -> io::Result<Question> {
    let folder = read_path(from)?;
    let text = read_path(from)?.into_os_string().into_string().map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(Question { folder, text, hidden: read_upto(from, 1)? == 1 })
}

/// As one piece, since many small ones take long through a pipe.
fn say(answer: &Answer) -> io::Result<Vec<u8>> {
    let mut out = vec![0; 4];
    write(&mut out, answer.is_some().into())?;
    if let Some((entries, end)) = answer {
        write(&mut out, end.missed as u32)?;
        write(&mut out, end.more.into())?;
        write(&mut out, entries.len() as u32)?;
        for entry in entries {
            write_path(&mut out, index::folder_of(entry))?;
            write_path(&mut out, Path::new(Path::new(entry.file_name()).file_name().unwrap_or_default()))?;
            out.extend(entry.size.to_le_bytes());
            out.extend(entry.modified.to_le_bytes());
            let marks = [entry.folder, entry.hidden, entry.own_icon, entry.pictured];
            write(&mut out, marks.iter().rev().fold(0, |all, &mark| all << 1 | u32::from(mark)))?;
        }
    }
    let length = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&length.to_le_bytes());
    Ok(out)
}

fn hear(from: &mut impl Read) -> io::Result<Answer> {
    let mut bytes = vec![0; read_upto(from, LONGEST)? as usize];
    from.read_exact(&mut bytes)?;
    let from = &mut &bytes[..];
    if read_upto(from, 1)? == 0 {
        return Ok(None);
    }
    let end = Searched { missed: read(from)? as usize, more: read_upto(from, 1)? == 1, closed: 0 };
    let mut entries = Vec::new();
    for _ in 0..read_upto(from, MOST as u32)? {
        let (folder, name) = (read_path(from)?, read_path(from)?);
        let mut long = || {
            let mut number = [0; 8];
            from.read_exact(&mut number).map(|()| u64::from_le_bytes(number))
        };
        let (size, modified) = (long()?, long()? as i64);
        let marks = read_upto(from, 15)?;
        let is = |bit: u32| marks & 1 << bit != 0;
        let mut entry = Entry::new(name.into_os_string(), is(0), size, modified, is(1)).below(&folder);
        (entry.own_icon, entry.pictured) = (is(2), is(3));
        entries.push(entry);
    }
    Ok(Some((entries, end)))
}

/// The helper's whole life. Its files are in `folder`.
pub fn help(folder: Option<PathBuf>) -> io::Result<()> {
    let drives = Arc::new(Mutex::new(Vec::new()));
    let gathered = drives.clone();
    let gather = move || gather(&gathered, folder.as_deref());
    std::thread::Builder::new().name("files-index".into()).spawn(gather)?;
    let (mut from, mut out) = (io::stdin().lock(), io::stdout().lock());
    loop {
        let question = match hear_question(&mut from) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            question => question?,
        };
        out.write_all(&say(&answer(&drives, &question))?)?;
        out.flush()?;
    }
}

/// The index as the window has it.
#[derive(Default)]
pub(crate) struct Index(Mutex<State>);

#[derive(Default)]
struct State {
    /// None when there is to be none; else the folder for its files, if they may be kept.
    wanted: Option<Option<PathBuf>>,
    helper: Option<Helper<Answer>>,
    /// An answer that nobody waited for is still to come.
    owed: bool,
    strikes: usize,
}

impl State {
    fn start(&mut self) {
        let Some(folder) = self.wanted.clone().filter(|_| self.helper.is_none() && self.strikes < STRIKES) else {
            return;
        };
        self.strikes += 1;
        self.owed = false;
        self.helper = std::env::current_exe().and_then(|exe| begin(Command::new(exe), folder.as_deref())).ok();
    }

    fn ask(&mut self, question: &Question, overtaken: &dyn Fn() -> bool) -> io::Result<Answer> {
        self.start();
        let Some(helper) = &mut self.helper else { return Ok(None) };
        let start = Instant::now();
        let wait = |helper: &Helper<Answer>| {
            loop {
                if let Some(answer) = helper.wait(LOOK)? {
                    return Ok(Some(answer));
                }
                if overtaken() {
                    return Ok(None);
                }
                if start.elapsed() > PATIENCE {
                    return Err(io::Error::from(io::ErrorKind::TimedOut));
                }
            }
        };
        if self.owed && wait(helper)?.is_none() {
            return Ok(None);
        }
        helper.ask(&ask(question)?)?;
        self.owed = true;
        let Some(answer) = wait(helper)? else { return Ok(None) };
        (self.owed, self.strikes) = (false, 0);
        Ok(answer)
    }
}

fn begin(mut command: Command, folder: Option<&Path>) -> io::Result<Helper<Answer>> {
    command.arg(ROLE).args(folder);
    Helper::start(command, |from: &mut ChildStdout| hear(from))
}

impl Index {
    /// Whether there is to be one, with its files in `folder`. Without it there is no helper, and there are no files.
    pub(crate) fn set(&self, wanted: bool, folder: Option<PathBuf>) {
        let mut state = lock(&self.0);
        if wanted {
            state.wanted = Some(folder);
            state.strikes = 0;
            state.start();
            return;
        }
        (state.wanted, state.helper) = (None, None);
        for file in folder.iter().flat_map(|folder| fs::read_dir(folder).into_iter().flatten().flatten()) {
            // Also one that was being written.
            if file.path().file_stem().is_some_and(|stem| stem.len() == 1) {
                let _ = fs::remove_file(file.path());
            }
        }
        let _ = folder.map(fs::remove_dir);
    }

    /// What `text` finds in `folder` and below; None without an index of it, or once `overtaken`.
    pub(crate) fn find(&self, folder: &Path, text: &str, hidden: bool, overtaken: &dyn Fn() -> bool) -> Answer {
        let question = Question { folder: folder.into(), text: text.into(), hidden };
        let mut state = lock(&self.0);
        state.ask(&question, overtaken).unwrap_or_else(|_| {
            state.helper = None;
            None
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::entry::{Order, sort};
    use std::cell::RefCell;

    #[test]
    fn questions_and_answers_arrive_as_they_were_sent() {
        let question = Question { folder: r"C:\a.".into(), text: "żółw size:1".into(), hidden: true };
        let heard = hear_question(&mut &ask(&question).unwrap()[..]).unwrap();
        assert_eq!((heard.folder, heard.text, heard.hidden), (question.folder, question.text, true));
        let mut entry = Entry::new("żółw.exe".into(), false, 5 << 40, -3, true).below(Path::new(r"a\b"));
        entry.own_icon = true;
        let plain = Entry::new("x".into(), true, 0, 7, false);
        let answer = Some((vec![entry, plain], Searched { missed: 3, more: true, closed: 0 }));
        let bytes = say(&answer).unwrap();
        assert_eq!(hear(&mut &bytes[..]).unwrap(), answer);
        assert_eq!(hear(&mut &say(&None).unwrap()[..]).unwrap(), None);
        for cut in 0..bytes.len() {
            assert!(hear(&mut &bytes[..cut]).is_err());
        }
    }

    #[test]
    fn it_catches_up_with_what_changed_also_while_it_was_away() {
        let at = std::env::temp_dir().join(format!("mochi-files-index-{}", std::process::id()));
        let letter = at.to_str().unwrap().chars().next().unwrap();
        // Not every drive has a journal.
        if Journal::open(letter).is_err() {
            return;
        }
        let (root, file) = (at.join("root"), at.join("x.names"));
        std::fs::create_dir_all(root.join(r"a\b\c")).unwrap();
        std::fs::create_dir(files_windows::change::exact(&root).join("dot.")).unwrap();
        std::fs::write(files_windows::change::exact(&root).join("dot.").join("in dot."), "x").unwrap();
        std::fs::write(root.join(r"a\b\c\one.txt"), "1").unwrap();
        let same = |drive: &Drive, after: &str| {
            let walked = RefCell::new(Vec::new());
            let order = Order::default();
            crate::search::run(&root, Query::default(), true, order, &|| false, &|told| match told {
                crate::search::Told::First(entries) | crate::search::Told::More(entries) => {
                    walked.borrow_mut().extend(entries);
                }
                crate::search::Told::Done(_) => {}
            });
            let mut walked = walked.take();
            let number = Folder::open(&root).unwrap().about().unwrap().number;
            let (mut found, _) = drive.find(number, &filter(Query::default()), true).unwrap();
            sort(&mut found, order);
            sort(&mut walked, order);
            for (found, walked) in found.iter().zip(&walked) {
                assert_eq!(found, walked, "{after}");
            }
            assert_eq!(found.len(), walked.len(), "{after}");
        };
        let mut drive = Drive::at(letter, root.clone(), None).unwrap();
        same(&drive, "reading it");
        std::fs::rename(root.join(r"a\b"), root.join("moved")).unwrap();
        std::fs::write(root.join(r"moved\c\one.txt"), "longer").unwrap();
        std::fs::create_dir_all(root.join(r"new\deep")).unwrap();
        std::fs::write(root.join(r"new\deep\two.txt"), "2").unwrap();
        // Out of a folder that goes itself, and changed.
        std::fs::create_dir_all(root.join(r"going\stays")).unwrap();
        drive.catch_up(false).unwrap();
        same(&drive, "changes");
        std::fs::rename(root.join(r"going\stays"), root.join(r"new\stays")).unwrap();
        std::fs::write(root.join(r"new\stays\five"), "5").unwrap();
        std::fs::remove_dir(root.join("going")).unwrap();
        std::fs::rename(root.join("new"), root.join(r"a\new")).unwrap();
        drive.catch_up(false).unwrap();
        same(&drive, "folders moved in folders that moved");
        std::fs::rename(root.join(r"a\new"), root.join("new")).unwrap();
        drive.catch_up(false).unwrap();
        keep::write(&file, &drive.bytes()).unwrap();
        drop(drive);
        std::fs::remove_dir_all(root.join("new")).unwrap();
        std::fs::rename(root.join(r"moved\c"), root.join(r"a\C")).unwrap();
        std::fs::write(root.join(r"a\C\three.txt"), "3").unwrap();
        let mut drive = Drive::at(letter, root.clone(), Some(&file)).unwrap();
        assert!(drive.since < 20, "only what has changed is read: {}", drive.since);
        same(&drive, "changes while it was away");
        std::fs::write(root.join("four"), "4").unwrap();
        drive.catch_up(false).unwrap();
        same(&drive, "going on from its file");
        std::fs::write(&file, "something else").unwrap();
        same(&Drive::at(letter, root.clone(), Some(&file)).unwrap(), "a file that is none");
        std::fs::remove_dir_all(files_windows::change::exact(&at)).unwrap();
    }

    /// Run with `--release --ignored --nocapture`, a drive's letter in `MOCHI_MEASURE` and what to look for in `MOCHI_QUERY`.
    #[test]
    #[ignore = "measures"]
    fn measure_a_drive() {
        let letter = std::env::var("MOCHI_MEASURE").expect("a letter").chars().next().unwrap();
        let text = std::env::var("MOCHI_QUERY").unwrap_or_default();
        let start = Instant::now();
        let mut drive = Drive::start(letter, None).unwrap();
        println!("{:?}: read {} names", start.elapsed(), drive.names.count());
        let start = Instant::now();
        let bytes = drive.bytes();
        println!("{:?}: {} MB as bytes", start.elapsed(), bytes.len() >> 20);
        let start = Instant::now();
        assert!(Drive::from_bytes(&bytes, letter, drive.root.clone()).is_some());
        println!("{:?}: from bytes", start.elapsed());
        let root = Folder::open(&drive.root).unwrap().about().unwrap().number;
        for _ in 0..3 {
            let start = Instant::now();
            drive.catch_up(false).unwrap();
            let caught = start.elapsed();
            let (entries, end) = drive.find(root, &filter(Query::parse(&text).unwrap()), true).unwrap();
            println!("{:?}: caught up after {caught:?}, {} found, {end:?}", start.elapsed(), entries.len());
        }
        let walked = RefCell::new(Vec::new());
        crate::search::run(&drive.root, Query::parse(&text).unwrap(), true, Order::default(), &|| false, &|told| {
            match told {
                crate::search::Told::First(entries) | crate::search::Told::More(entries) => {
                    walked.borrow_mut().extend(entries)
                }
                crate::search::Told::Done(end) => println!("read from the drive: {end:?}"),
            }
        });
        drive.catch_up(false).unwrap();
        let (mut entries, _) = drive.find(root, &filter(Query::parse(&text).unwrap()), true).unwrap();
        let mut walked = walked.take();
        sort(&mut entries, Order::default());
        sort(&mut walked, Order::default());
        let names = |all: &[Entry]| all.iter().map(|e| e.file_name().to_os_string()).collect::<HashSet<_>>();
        let (index, drive) = (names(&entries), names(&walked));
        println!("index {} drive {}", index.len(), drive.len());
        println!("only in the index: {:?}", index.difference(&drive).take(10).collect::<Vec<_>>());
        println!("only on the drive: {:?}", drive.difference(&index).take(10).collect::<Vec<_>>());
    }
}
