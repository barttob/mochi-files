//! Everything that changes files: each job on a thread of its own, with what it did kept on the `Board`, to undo it.
//!
//! The rules are in docs/decisions/0015-changing-files.md. Nothing is ever replaced without having asked.

mod admin;
mod board;
mod bring;
mod diary;
mod many;
mod merge;
#[cfg(test)]
mod names;
mod pack;
#[cfg(test)]
mod torn;
mod wire;

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use files_core::bin as recycle_bin;
use files_core::entry::Entry;
use files_windows::bin::{self, Fate};
use files_windows::change::{self, Id, Refused, exact};
use files_windows::holders::{self, Why};

pub use admin::ROLE;
pub(crate) use admin::{Talk, help, run as run_as_admin};
use board::Last;
pub(crate) use board::{Board, Turn};
use bring::Pair;
pub use bring::{Answer, Clash, Replace, Reply};
use diary::Diary;
pub(crate) use diary::count as unfinished;
use many::Named;
use merge::Emptied;
use pack::Packed;

use crate::copy::{Step, erase, numbered};
use crate::{archive, binned, read};

/// How often a free name is looked for.
const TRIES: u32 = 10_000;
/// How long a folder is tried again that this program itself held, by watching one below it.
const HELD: Duration = Duration::from_secs(1);

/// Said whenever somebody tries.
pub const CLOSED: &str = "Nothing can be changed in an archive. Copy out of it what you need";
/// The same of the Recycle Bin, where files wait under names of Windows' own.
pub const BINNED: &str = "Nothing can be changed in the Recycle Bin. Put back what you need";

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_NOT_SAME_DEVICE: i32 = 17;
const ERROR_FILE_TOO_LARGE: i32 = 223;
/// Windows' word for a copy that was told to stop.
const ERROR_REQUEST_ABORTED: i32 = 1235;
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
/// Said by the helper that puts files into the bin.
const ERROR_TIMEOUT: i32 = 1460;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Make a new one in this folder, with a name that is free.
    NewFolder(PathBuf),
    NewFile(PathBuf),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// Give each the second path, in the same folder as the first. They may change names with one another.
    RenameAll(Vec<(PathBuf, PathBuf)>),
    /// Into the Recycle Bin, or `for_good`: only when the user has said so in those words.
    Delete {
        paths: Vec<PathBuf>,
        for_good: bool,
    },
    /// The same for some of several files that are the same: only while `all` of those are as they were when they were
    /// compared, or the last one could go.
    DeleteCopies {
        paths: Vec<PathBuf>,
        for_good: bool,
        all: Vec<Stamp>,
    },
    /// Back out of the Recycle Bin, which has them at these paths, to where they were. Where a name is taken by now they get
    /// another.
    PutBack(Vec<PathBuf>),
    /// Into the folder `into`. Where a name is taken there, the user is asked.
    Copy {
        paths: Vec<PathBuf>,
        into: PathBuf,
    },
    Move {
        paths: Vec<PathBuf>,
        into: PathBuf,
        /// The number of the clipboard they were cut to, which is to forget them once they are there.
        cut: Option<u32>,
    },
    /// Unpack these archives, each beside itself under a name that is free.
    Unpack(Vec<PathBuf>),
    /// Make a ZIP file of these in the folder `into`, under a name that is free.
    Pack {
        paths: Vec<PathBuf>,
        into: PathBuf,
    },
    /// Undo the last job, and do the last one undone again.
    Undo,
    Redo,
    /// See to what jobs have left that were cut off.
    Finish,
    /// This one, by a helper with an administrator's rights, once the user has said yes to Windows.
    AsAdmin(Box<Job>),
}

impl Job {
    /// Whether it would change something in an archive, which nothing here does.
    fn is_closed(&self) -> bool {
        match self {
            Self::NewFolder(folder) | Self::NewFile(folder) => archive::is(folder),
            Self::Rename { from, .. } => archive::has(from),
            Self::RenameAll(pairs) => pairs.iter().any(|(from, _)| archive::has(from)),
            Self::Delete { paths, .. } | Self::DeleteCopies { paths, .. } => {
                paths.iter().any(|path| archive::has(path))
            }
            Self::Copy { into, .. } => archive::is(into),
            Self::Move { paths, into, .. } | Self::Pack { paths, into } => {
                archive::is(into) || paths.iter().any(|path| archive::has(path))
            }
            Self::AsAdmin(job) => job.is_closed(),
            Self::Unpack(_) | Self::PutBack(_) | Self::Undo | Self::Redo | Self::Finish => false,
        }
    }

    /// The same of the Recycle Bin, from which files can only go back, or for good.
    fn is_binned(&self) -> bool {
        let bin = |path: &Path| recycle_bin::is(path) || recycle_bin::holds(path);
        let any = |paths: &[PathBuf]| paths.iter().any(|path| bin(path));
        match self {
            Self::NewFolder(folder) | Self::NewFile(folder) => bin(folder),
            Self::Rename { from, .. } => bin(from),
            Self::RenameAll(pairs) => pairs.iter().any(|(from, _)| bin(from)),
            Self::Delete { paths, for_good } | Self::DeleteCopies { paths, for_good, .. } => !for_good && any(paths),
            Self::Copy { paths, into } | Self::Move { paths, into, .. } | Self::Pack { paths, into } => {
                bin(into) || any(paths)
            }
            Self::Unpack(paths) => any(paths),
            Self::AsAdmin(job) => job.is_binned(),
            Self::PutBack(_) | Self::Undo | Self::Redo | Self::Finish => false,
        }
    }

    /// What it does, whoever does it.
    pub fn inner(&self) -> &Self {
        match self {
            Self::AsAdmin(job) => job,
            job => job,
        }
    }
}

/// A file as it was when it was compared with others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since 1970-01-01 UTC.
    pub modified: i64,
}

impl Stamp {
    /// Whether it is still there and has not been written to.
    fn holds(&self) -> bool {
        fs::symlink_metadata(exact(&self.path)).is_ok_and(|data| {
            let now = (data.file_size(), read::seconds(data.last_write_time()));
            data.is_file() && now == (self.size, self.modified)
        })
    }
}

/// What came of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// There is a new file or folder. `fresh` when it is still to get its name.
    Made {
        path: PathBuf,
        entry: Entry,
        fresh: bool,
    },
    Removed(PathBuf),
    Renamed {
        from: PathBuf,
        to: PathBuf,
        entry: Entry,
    },
    /// `gone` are deleted. `no_bin` are still there, since they cannot go into the bin.
    Deleted {
        gone: Vec<PathBuf>,
        no_bin: Vec<PathBuf>,
        /// What they had replaced, which is there again.
        back: Vec<(PathBuf, Entry)>,
        problem: Option<String>,
    },
    /// These are back from the bin.
    Restored {
        back: Vec<(PathBuf, Entry)>,
        problem: Option<String>,
    },
    /// These were copied or moved, or got other names together.
    Brought {
        files: Vec<Brought>,
        problem: Option<String>,
    },
    /// It was stopped before it began.
    Stopped,
    /// Nothing was changed.
    Refused {
        job: Job,
        problem: String,
    },
}

/// A file or folder that was copied or moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    /// Where it was, when it is there no longer.
    pub from: Option<PathBuf>,
    pub to: PathBuf,
    pub entry: Entry,
}

/// A job that was done, with what is needed to undo it.
#[derive(Clone, Debug)]
enum Done {
    Made {
        path: PathBuf,
        folder: bool,
        id: Id,
    },
    Renamed {
        from: PathBuf,
        to: PathBuf,
        id: Id,
    },
    RenamedAll(Vec<Named>),
    Binned(Vec<Kept>),
    PutBack(Vec<Kept>),
    Copied(Vec<Pair>),
    Moved {
        all: Vec<Pair>,
        /// The folders they were in that are gone with them.
        emptied: Vec<Emptied>,
    },
    Packed(Packed),
}

/// A file in the bin, or one back from there.
#[derive(Clone, Debug)]
struct Kept {
    path: PathBuf,
    /// Where the bin has it.
    kept: PathBuf,
    id: Id,
}

impl Done {
    fn ids(&mut self) -> Vec<&mut Id> {
        match self {
            Self::Made { id, .. } | Self::Renamed { id, .. } => vec![id],
            Self::RenamedAll(all) => all.iter_mut().map(|named| &mut named.id).collect(),
            Self::Binned(all) | Self::PutBack(all) => all.iter_mut().map(|kept| &mut kept.id).collect(),
            Self::Copied(all) => all.iter_mut().flat_map(Pair::ids).collect(),
            Self::Moved { all, emptied } => {
                let folders = emptied.iter_mut().filter_map(|one| one.kept.as_mut()).map(|kept| &mut kept.id);
                all.iter_mut().flat_map(Pair::ids).chain(folders).collect()
            }
            Self::Packed(done) => vec![&mut done.id],
        }
    }

    /// Where the files are and were.
    fn paths(&self) -> Vec<&Path> {
        match self {
            Self::Made { path, .. } => vec![path],
            Self::Renamed { from, to, .. } => vec![from, to],
            Self::RenamedAll(all) => all.iter().flat_map(|named| [named.from.as_path(), &named.to]).collect(),
            Self::Binned(all) | Self::PutBack(all) => all.iter().map(|kept| kept.path.as_path()).collect(),
            Self::Copied(all) => all.iter().flat_map(|pair| [pair.from.as_path(), &pair.to]).collect(),
            Self::Moved { all, emptied } => {
                let folders = emptied.iter().flat_map(|one| &one.folders).map(PathBuf::as_path);
                all.iter().flat_map(|pair| [pair.from.as_path(), &pair.to]).chain(folders).collect()
            }
            Self::Packed(done) => done.paths.iter().chain([&done.to]).map(PathBuf::as_path).collect(),
        }
    }
}

/// Gives a file another path on the same drive, as `change::rename`.
type Rename = fn(&Path, &Path, Option<Id>) -> Result<Id, Refused>;

pub(crate) struct Changer<'a> {
    /// Puts files into the bin.
    bin: fn(&[PathBuf]) -> Vec<Fate>,
    rename: Rename,
    /// Hears how far a copy is.
    step: &'a dyn Fn(Step),
    /// Whether copies are to stop.
    stopped: &'a dyn Fn() -> bool,
    /// Asks the user, and waits for the answer: None when none of it is to be done after all.
    ask: &'a dyn Fn(Clash) -> Option<Reply>,
    /// Hears that there is so much to copy, between these files and folders, and waits until it is its turn.
    large: &'a dyn Fn(u64, &[&Path]) -> Turn,
    board: Arc<Board>,
    /// The number of the job, and of the one that it undoes or does again.
    at: u64,
    of: u64,
    /// What of the last job may go well when it is tried again.
    again: Option<Job>,
    /// This process has an administrator's rights, so that nobody can offer more.
    admin: bool,
    /// What went wrong did so for lack of rights.
    rights: bool,
    /// Where it is written down what to do if this is cut off.
    diary: Diary,
}

/// What went wrong with which file.
struct Problem {
    /// What else is to be said, before the reason.
    before: String,
    words: String,
    /// Whether it may go well another time.
    passing: bool,
    /// The user wanted it so.
    stopped: bool,
    /// Whether to find out who has this file open, or whose it is. That takes a moment, so only for what is said.
    look: Option<PathBuf>,
    /// An administrator could do it, as far as is known without looking.
    rights: bool,
}

/// A problem as it is told, and whether an administrator could do better.
struct Said {
    words: String,
    rights: bool,
}

impl Problem {
    fn new(words: impl Into<String>, passing: bool) -> Self {
        Self { before: String::new(), words: words.into(), passing, stopped: false, look: None, rights: false }
    }

    fn after(self, before: &str) -> Self {
        Self { before: format!("{before}{}", self.before), ..self }
    }

    /// The whole of it, for people.
    fn said(&self) -> Said {
        let why = self.look.as_deref().map(|path| (path, holders::why(path)));
        let rights = self.rights && !matches!(why, Some((_, Why::Open { .. })));
        let found = why.and_then(|(path, why)| because(path, why));
        Said { words: format!("{}{}", self.before, found.as_ref().unwrap_or(&self.words)), rights }
    }
}

/// Why the file or folder at `path` stays as it is, for people, when that is known.
fn because(path: &Path, why: Why) -> Option<String> {
    let name = |what: &Path| match what == path {
        true => shown(path),
        false => format!("{} in {}", shown(what), shown(path)),
    };
    Some(match why {
        Why::Open { what, by } => {
            let by = match &by[..] {
                [] => return None,
                [one] => one.clone(),
                [one, other] => format!("{one} and {other}"),
                [one, other, more @ ..] => format!("{one}, {other} and {} more", more.len()),
            };
            format!("{} is open in {by}", name(&what))
        }
        Why::NoRight { what, owner: Some(owner) } => {
            format!("{} belongs to {owner}, and you have no right to change it", name(&what))
        }
        Why::NoRight { what, owner: None } => format!("You have no right to change {}", name(&what)),
        Why::Unknown => return None,
    })
}

/// ", which belongs to …" when `path` is not the user's.
fn whose(path: &Path) -> String {
    files_windows::access::other_owner(path).map_or(String::new(), |owner| format!(", which belongs to {owner}"))
}

impl<'a> Changer<'a> {
    /// For the job after the one with the number `before`.
    #[expect(clippy::too_many_arguments, reason = "each is one thing that tests do in another way")]
    pub(crate) fn new(
        bin: fn(&[PathBuf]) -> Vec<Fate>,
        rename: Rename,
        step: &'a dyn Fn(Step),
        stopped: &'a dyn Fn() -> bool,
        ask: &'a dyn Fn(Clash) -> Option<Reply>,
        large: &'a dyn Fn(u64, &[&Path]) -> Turn,
        board: Arc<Board>,
        before: u64,
    ) -> Self {
        Self {
            bin,
            rename,
            step,
            stopped,
            ask,
            large,
            board,
            at: before,
            of: 0,
            again: None,
            admin: false,
            rights: false,
            diary: Diary::default(),
        }
    }

    /// `done` can be undone from now on.
    fn put_undo(&self, at: u64, done: Done) {
        self.board.history(|history| history.put_undo(at, done));
    }

    fn put_redo(&self, at: u64, done: Done) {
        self.board.history(|history| history.put_redo(at, done));
    }

    /// What of the last job did not go, but may when it is tried again, or tried with an administrator's rights.
    pub(crate) fn again(&mut self) -> Option<Job> {
        match self.again.take()? {
            // There is no more to be had.
            _ if self.rights && self.admin => None,
            job if self.rights => Some(Job::AsAdmin(Box::new(job))),
            job => Some(job),
        }
    }

    /// Writes down in `folder` what it does, for `Job::Finish`, which reads it there.
    pub(crate) fn writes_down(&mut self, folder: PathBuf) {
        self.diary = Diary::at(folder);
    }

    /// Whether this process has an administrator's rights.
    pub(crate) fn is_admin(&mut self, admin: bool) {
        self.admin = admin;
    }

    fn say(&mut self, said: Option<Said>) -> Option<String> {
        let Said { words, rights } = said?;
        self.rights = rights;
        Some(words)
    }

    /// Does `job`. `let_go` has the window stop watching what is below a folder, and says whether it did.
    pub(crate) fn run(&mut self, job: Job, let_go: &dyn Fn(&Path) -> bool) -> Told {
        self.at += 1;
        (self.again, self.rights) = (None, false);
        if job.is_closed() {
            return Told::Refused { job, problem: CLOSED.into() };
        }
        if job.is_binned() {
            return Told::Refused { job, problem: BINNED.into() };
        }
        let done = match &job {
            Job::NewFolder(folder) => self.new_one(folder, true),
            Job::NewFile(folder) => self.new_one(folder, false),
            Job::Rename { from, to } => self.name(from, to, let_go),
            Job::RenameAll(pairs) => Ok(self.rename_all(pairs, let_go)),
            Job::Delete { paths, for_good } => Ok(self.delete(paths, *for_good, let_go)),
            Job::DeleteCopies { paths, for_good, all } => match all.iter().find(|stamp| !stamp.holds()) {
                Some(Stamp { path, .. }) => {
                    let words =
                        "is gone, or was changed since it was compared, so nothing was deleted. F5 compares again";
                    Err(Problem::new(format!("{} {words}", shown(path)), false))
                }
                None => Ok(self.delete(paths, *for_good, let_go)),
            },
            Job::PutBack(paths) => {
                let (told, done) = self.out_of_bin(paths);
                if let Some(done) = done {
                    self.did(done);
                }
                Ok(told)
            }
            Job::Copy { paths, into } => Ok(self.bring_all(paths, into, false, let_go)),
            Job::Move { paths, into, cut } => {
                let told = self.bring_all(paths, into, true, let_go);
                if let Some(Job::Move { cut: again, .. }) = &mut self.again {
                    *again = *cut;
                }
                Ok(told)
            }
            Job::Unpack(paths) => Ok(self.unpack_all(paths, let_go)),
            Job::Pack { paths, into } => self.pack_all(paths, into),
            Job::Undo => self.undo(let_go),
            Job::Redo => self.redo(let_go),
            Job::Finish => Ok(self.finish(let_go)),
            // With what rights is not for this to say.
            Job::AsAdmin(job) => return self.run((**job).clone(), let_go),
        };
        done.unwrap_or_else(|problem| {
            let problem = self.say(Some(problem.said())).unwrap_or_default();
            // Another name is typed again; only somebody with more rights can do more about the same.
            if self.rights && matches!(job, Job::NewFolder(_) | Job::NewFile(_) | Job::Rename { .. }) {
                self.again = Some(job.clone());
            }
            Told::Refused { job, problem }
        })
    }

    fn delete(&mut self, paths: &[PathBuf], for_good: bool, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let told = if for_good {
            // What was undone before may have been about these.
            self.board.history(|history| history.clear_redo(self.at));
            self.erase_all(paths)
        } else {
            let (told, done) = self.recycle(paths.iter().map(|path| (path.clone(), None)).collect(), let_go);
            if let Some(done) = done {
                self.did(done);
            }
            told
        };
        self.again = still(paths, &told, for_good);
        told
    }

    fn became(&mut self, old: Id, new: Id) {
        self.board.history(|history| history.turn(old, new));
    }

    /// Puts files into the bin, and says what became of each. Folders that this program watches something in are let go of.
    fn bin_all(&self, paths: &[PathBuf], let_go: &dyn Fn(&Path) -> bool) -> Vec<Fate> {
        let mut fates = (self.bin)(paths);
        for (path, fate) in paths.iter().zip(&mut fates) {
            let held = |fate: &Fate| matches!(fate, Fate::Failed(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION));
            if held(fate) && entry(path).is_ok_and(|entry| entry.folder) && let_go(path) {
                let start = Instant::now();
                while held(fate) && start.elapsed() < HELD {
                    std::thread::sleep(Duration::from_millis(10));
                    *fate = (self.bin)(std::slice::from_ref(path)).pop().unwrap_or(Fate::NoBin);
                }
            }
        }
        fates
    }

    /// Puts files into the bin, those with an `Id` only when they are still that one.
    fn recycle(&mut self, files: Vec<(PathBuf, Option<Id>)>, let_go: &dyn Fn(&Path) -> bool) -> (Told, Option<Done>) {
        let count = files.len();
        let mut problems = Vec::new();
        let same =
            |(path, expected): &(PathBuf, Option<Id>)| expected.is_none_or(|id| change::id(path).ok() == Some(id));
        let (files, others): (Vec<_>, Vec<_>) = files.into_iter().partition(same);
        problems.extend(others.iter().map(|(path, _)| problem(path, None, Refused::Another)));
        let paths: Vec<PathBuf> = files.into_iter().map(|(path, _)| path).collect();
        let before: Vec<Option<Id>> = paths.iter().map(|path| change::id(path).ok()).collect();
        let fates = self.bin_all(&paths, let_go);
        let (mut gone, mut no_bin, mut all) = (Vec::new(), Vec::new(), Vec::new());
        for ((path, fate), before) in paths.into_iter().zip(fates).zip(before) {
            match fate {
                Fate::Binned(kept) => {
                    // One that cannot be told from others stays in the bin, and is not undone.
                    if let Ok(id) = change::id(&kept) {
                        if let Some(before) = before {
                            self.became(before, id);
                        }
                        self.board.history(|history| history.keeps(id, &kept));
                        all.push(Kept { path: path.clone(), kept, id });
                    }
                    gone.push(path);
                }
                Fate::NoBin => no_bin.push(path),
                Fate::Failed(code) => {
                    let error = io::Error::from_raw_os_error(code);
                    problems.push(problem(&path, None, error.into()));
                }
            }
        }
        let problem = self.say(several(count, &problems, "deleted"));
        let told = Told::Deleted { gone, no_bin, back: Vec::new(), problem };
        (told, (!all.is_empty()).then_some(Done::Binned(all)))
    }

    /// Brings back what was put into the bin together. What cannot come back now can be tried again.
    fn bring_back(&mut self, all: Vec<Kept>) -> Result<Told, Problem> {
        let count = all.len();
        let (mut back, mut done, mut left, mut problems) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for mut kept in all {
            let restored = bin::restore(&kept.kept, &kept.path, kept.id);
            match restored.map_err(|refused| from_bin_problem(&kept.path, refused)) {
                Ok((id, whole)) => {
                    self.became(kept.id, id);
                    kept.id = id;
                    if !whole {
                        let words = format!("{} is back, but may have lost permissions", shown(&kept.path));
                        problems.push(Problem::new(words, false));
                    }
                    if let Ok(entry) = entry(&kept.path) {
                        back.push((kept.path.clone(), entry));
                    }
                    done.push(kept);
                }
                Err(problem) => {
                    if problem.passing {
                        left.push(kept);
                    }
                    problems.push(problem);
                }
            }
        }
        if !left.is_empty() {
            self.put_undo(self.of, Done::Binned(left));
            self.again = Some(Job::Undo);
        }
        if !done.is_empty() {
            self.put_redo(self.at, Done::Binned(done));
        }
        Ok(Told::Restored { back, problem: self.say(several(count, &problems, "brought back whole")) })
    }

    /// Brings files back out of the bin, which has them at these paths, to where they were. A folder that is gone by now is made
    /// again, and nothing is replaced.
    fn out_of_bin(&mut self, files: &[PathBuf]) -> (Told, Option<Done>) {
        let (mut back, mut done, mut left, mut problems) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut others: Vec<(String, String)> = Vec::new();
        for kept in files {
            let words = "It is no longer in the Recycle Bin";
            let known = binned::origin(kept).and_then(|was| Some((was.path, change::id(kept).ok()?)));
            let Some((path, id)) = known else {
                problems.push(Problem::new(words, false));
                continue;
            };
            let folder = entry(kept).is_ok_and(|entry| entry.folder);
            match self.put_one_back(kept, &path, id, folder) {
                Ok((to, now, whole)) => {
                    self.became(id, now);
                    if to != path {
                        others.push((shown(&path), shown(&to)));
                    }
                    if !whole {
                        let words = format!("{} is back, but may have lost permissions", shown(&to));
                        problems.push(Problem::new(words, false));
                    }
                    if let Ok(entry) = entry(&to) {
                        back.push((to.clone(), entry));
                    }
                    done.push(Kept { path: to, kept: kept.clone(), id: now });
                }
                Err(problem) => {
                    if problem.passing {
                        left.push(kept.clone());
                    }
                    problems.push(problem);
                }
            }
        }
        self.again = (!left.is_empty()).then_some(Job::PutBack(left));
        let problem = self.say(several(files.len(), &problems, "put back whole")).or(match &others[..] {
            [] => None,
            [(old, new)] => Some(format!("There is another {old} by now, so it is back as {new}")),
            all => Some(format!("They are back, {} under other names, since theirs are taken by now", all.len())),
        });
        (Told::Restored { back, problem }, (!done.is_empty()).then_some(Done::PutBack(done)))
    }

    /// The same for one that was at `path`. Gives where it is, its number and whether it has its permissions again.
    fn put_one_back(&self, kept: &Path, path: &Path, id: Id, folder: bool) -> Result<(PathBuf, Id, bool), Problem> {
        let (into, name) = (path.parent().unwrap_or(path), path.file_name().unwrap_or_default());
        fs::create_dir_all(exact(into)).map_err(|error| problem(into, None, error.into()))?;
        for i in 1..=TRIES {
            let to = into.join(numbered(name, i, folder));
            match bin::restore(kept, &to, id) {
                Ok((id, whole)) => return Ok((to, id, whole)),
                Err(Refused::Windows(error)) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(refused) => return Err(from_bin_problem(path, refused)),
            }
        }
        Err(Problem::new(format!("There are too many called {} there", shown(path)), false))
    }

    /// Undoes the job `at`, which put these back. Never for good, whatever the bin says.
    fn recycle_again(&mut self, all: Vec<Kept>, at: u64, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let files = all.iter().map(|kept| (kept.path.clone(), Some(kept.id))).collect();
        let (told, done) = self.recycle(files, let_go);
        if let Some(Done::Binned(done)) = done {
            self.put_redo(self.at, Done::PutBack(done));
        }
        let Told::Deleted { gone, no_bin, back, problem } = told else { return told };
        let same = |kept: &Kept| change::id(&kept.path).ok() == Some(kept.id);
        let left: Vec<Kept> = all
            .into_iter()
            .filter(|kept| !gone.contains(&kept.path) && !no_bin.contains(&kept.path) && same(kept))
            .collect();
        if !left.is_empty() {
            self.put_undo(at, Done::PutBack(left));
            self.again = Some(Job::Undo);
        }
        let stays =
            no_bin.first().map(|path| format!("{} stays: Windows cannot put it into the Recycle Bin", shown(path)));
        Told::Deleted { gone, no_bin: Vec::new(), back, problem: problem.or(stays) }
    }

    /// Gives a file another path on its drive. A folder that this program watches something in is let go of first.
    fn shift(
        &self,
        from: &Path,
        to: &Path,
        expected: Option<Id>,
        let_go: &dyn Fn(&Path) -> bool,
    ) -> Result<Id, Refused> {
        let mut done = (self.rename)(from, to, expected);
        if denied(&done) && entry(from).is_ok_and(|entry| entry.folder) && let_go(from) {
            // Windows refuses while a folder below is watched, and the watch takes a moment to end.
            let start = Instant::now();
            while denied(&done) && start.elapsed() < HELD {
                std::thread::sleep(Duration::from_millis(10));
                done = (self.rename)(from, to, expected);
            }
        }
        done
    }

    fn did(&mut self, done: Done) {
        self.board.history(|history| {
            history.clear_redo(self.at);
            history.put_undo(self.at, done);
        });
    }

    fn new_one(&mut self, folder: &Path, is_folder: bool) -> Result<Told, Problem> {
        let (stem, extension) = if is_folder { ("New folder", "") } else { ("New file", ".txt") };
        for i in 1..=TRIES {
            let number = if i == 1 { String::new() } else { format!(" ({i})") };
            let path = folder.join(format!("{stem}{number}{extension}"));
            match make(&path, is_folder) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(Problem::new("This folder is gone", false));
                }
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    let folder = shown(folder) + &whose(folder);
                    let words = format!("Windows does not let you make anything in {folder}");
                    return Err(Problem { rights: true, ..Problem::new(words, true) });
                }
                Err(error) => return Err(problem(folder, None, error.into())),
                Ok(()) => {
                    // One that cannot be told from others stays, and is not undone.
                    if let Ok(id) = change::id(&path) {
                        self.did(Done::Made { path: path.clone(), folder: is_folder, id });
                    }
                    let entry = entry(&path).map_err(|error| problem(&path, None, error.into()))?;
                    return Ok(Told::Made { path, entry, fresh: true });
                }
            }
        }
        Err(Problem::new(format!("There are too many called {stem} here"), false))
    }

    fn name(&mut self, from: &Path, to: &Path, let_go: &dyn Fn(&Path) -> bool) -> Result<Told, Problem> {
        let before = change::id(from);
        let (told, id) = self.renamed(from, to, None, let_go)?;
        if let Ok(before) = before {
            self.became(before, id);
        }
        self.did(Done::Renamed { from: from.into(), to: to.into(), id });
        Ok(told)
    }

    fn renamed(
        &self,
        from: &Path,
        to: &Path,
        expected: Option<Id>,
        let_go: &dyn Fn(&Path) -> bool,
    ) -> Result<(Told, Id), Problem> {
        let done = self.shift(from, to, expected, let_go);
        let id = done.map_err(|refused| problem(from, Some(to), refused))?;
        let entry = entry(to).map_err(|error| problem(to, None, error.into()))?;
        Ok((Told::Renamed { from: from.into(), to: to.into(), entry }, id))
    }

    fn undo(&mut self, let_go: &dyn Fn(&Path) -> bool) -> Result<Told, Problem> {
        let nothing = || Problem::new("There is nothing to undo", false);
        let Last { at, done } = self.board.pop_undo(self.at).ok_or_else(nothing)?;
        self.of = at;
        let (before, undone) = match &done {
            Done::Binned(all) => return self.bring_back(all.clone()),
            Done::PutBack(all) => return Ok(self.recycle_again(all.clone(), at, let_go)),
            Done::RenamedAll(all) => return Ok(self.rename_again(all.clone(), true, let_go)),
            Done::Copied(all) => return Ok(self.uncopy(all.clone(), let_go)),
            Done::Moved { all, emptied } => return Ok(self.move_again(all.clone(), emptied, true, let_go)),
            Done::Packed(done) => return Ok(self.unpack_again(done.clone(), let_go)),
            Done::Made { path, folder, id } => {
                let undone = change::remove_empty(path, *id, *folder)
                    .map(|()| (Told::Removed(path.clone()), *id, done.clone()))
                    .map_err(|refused| problem(path, None, refused));
                (*id, undone)
            }
            Done::Renamed { from, to, id } => {
                let undone = self
                    .renamed(to, from, Some(*id), let_go)
                    .map(|(told, id)| (told, id, Done::Renamed { from: from.clone(), to: to.clone(), id }));
                (*id, undone)
            }
        };
        match undone {
            Ok((told, id, done)) => {
                self.became(before, id);
                self.put_redo(self.at, done);
                Ok(told)
            }
            Err(problem) => {
                // What can never be undone must not stand in the way of what was done before it.
                if problem.passing {
                    self.put_undo(at, done);
                    self.again = Some(Job::Undo);
                }
                Err(problem.after("Not undone: "))
            }
        }
    }

    fn redo(&mut self, let_go: &dyn Fn(&Path) -> bool) -> Result<Told, Problem> {
        let nothing = || Problem::new("There is nothing to do again", false);
        let Last { at, done } = self.board.pop_redo(self.at).ok_or_else(nothing)?;
        self.of = at;
        let (before, again) = match &done {
            Done::Binned(all) => {
                let files = all.iter().map(|kept| (kept.path.clone(), Some(kept.id))).collect();
                let (told, done) = self.recycle(files, let_go);
                // Not those that are others by now.
                let same = all.iter().filter(|kept| change::id(&kept.path).ok() == Some(kept.id));
                self.again = still(&same.map(|kept| kept.path.clone()).collect::<Vec<_>>(), &told, false);
                if let Some(done) = done {
                    self.put_undo(self.at, done);
                }
                return Ok(told);
            }
            Done::PutBack(all) => {
                let (told, done) = self.out_of_bin(&all.iter().map(|kept| kept.kept.clone()).collect::<Vec<_>>());
                if let Some(done) = done {
                    self.put_undo(self.at, done);
                }
                return Ok(told);
            }
            Done::RenamedAll(all) => return Ok(self.rename_again(all.clone(), false, let_go)),
            Done::Copied(all) => return Ok(self.copy_again(all.clone(), let_go)),
            Done::Moved { all, emptied } => return Ok(self.move_again(all.clone(), emptied, false, let_go)),
            Done::Packed(done) => return self.pack_again(done.clone()),
            Done::Made { path, folder, id } => {
                let again = make(path, *folder)
                    .and_then(|()| Ok((entry(path)?, change::id(path)?)))
                    .map(|(entry, id)| {
                        let told = Told::Made { path: path.clone(), entry, fresh: false };
                        (told, id, Done::Made { path: path.clone(), folder: *folder, id })
                    })
                    .map_err(|error| problem(path, Some(path), error.into()));
                (*id, again)
            }
            Done::Renamed { from, to, id } => {
                let again = self
                    .renamed(from, to, Some(*id), let_go)
                    .map(|(told, id)| (told, id, Done::Renamed { from: from.clone(), to: to.clone(), id }));
                (*id, again)
            }
        };
        match again {
            Ok((told, id, done)) => {
                self.became(before, id);
                self.put_undo(self.at, done);
                Ok(told)
            }
            Err(problem) => {
                if problem.passing {
                    self.put_redo(at, done);
                    self.again = Some(Job::Redo);
                }
                Err(problem.after("Not done again: "))
            }
        }
    }
}

/// Deleting those of `paths` that `told` says are not deleted and that are there, unless they are asked about.
fn still(paths: &[PathBuf], told: &Told, for_good: bool) -> Option<Job> {
    let Told::Deleted { gone, no_bin, problem: Some(_), .. } = told else { return None };
    let there = |path: &&PathBuf| !gone.contains(path) && !no_bin.contains(path) && entry(path).is_ok();
    let paths: Vec<PathBuf> = paths.iter().filter(there).cloned().collect();
    (!paths.is_empty()).then_some(Job::Delete { paths, for_good })
}

impl Changer<'_> {
    /// Deletes files for good, folders with all that is in them. Links go, not what they point to.
    fn erase_all(&mut self, paths: &[PathBuf]) -> Told {
        let (mut gone, mut problems) = (Vec::new(), Vec::new());
        for path in paths {
            match erase(path) {
                Ok(()) => {
                    binned::forget(path);
                    gone.push(path.clone());
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound && !fs::exists(exact(path)).unwrap_or(true) => {
                    gone.push(path.clone());
                }
                Err(error) => {
                    let problem = problem(path, None, error.into());
                    let folder = entry(path).is_ok_and(|entry| entry.folder);
                    // Some of what was in it is gone by now, and that must not go unsaid.
                    let before = if folder { format!("{} is not deleted whole. ", shown(path)) } else { String::new() };
                    problems.push(problem.after(&before));
                }
            }
        }
        let problem = self.say(several(paths.len(), &problems, "deleted"));
        Told::Deleted { gone, no_bin: Vec::new(), back: Vec::new(), problem }
    }
}

/// What to say when some of `count` files had `problems`.
fn several<'a>(count: usize, problems: impl IntoIterator<Item = &'a Problem>, done: &str) -> Option<Said> {
    let mut problems = problems.into_iter();
    let Said { words, rights } = problems.next()?.said();
    let words = if count == 1 { words } else { format!("{} of {count} are not {done}. {words}", 1 + problems.count()) };
    Some(Said { words, rights })
}

/// Makes a new, empty one. Never over one that is there.
fn make(path: &Path, folder: bool) -> io::Result<()> {
    if folder { fs::create_dir(exact(path)) } else { File::create_new(exact(path)).map(drop) }
}

fn denied(done: &Result<Id, Refused>) -> bool {
    matches!(done, Err(Refused::Windows(error)) if error.kind() == io::ErrorKind::PermissionDenied)
}

/// The entry for what is at `path`, as reading its folder would give it.
fn entry(path: &Path) -> io::Result<Entry> {
    let data = fs::symlink_metadata(exact(path))?;
    let name = path.file_name().unwrap_or_default().to_os_string();
    let entry = read::entry(name, data.file_attributes(), data.file_size(), data.last_write_time(), true);
    entry.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// The name of the file at `path`, for people: of one in the bin the one it had.
fn shown(path: &Path) -> String {
    if let Some(was) = binned::origin(path) {
        return shown(&was.path);
    }
    path.file_name().unwrap_or(OsStr::new(path)).to_string_lossy().into_owned()
}

/// Why `path` could not come back from the bin, for people.
fn from_bin_problem(path: &Path, refused: Refused) -> Problem {
    let name = shown(path);
    match refused {
        Refused::Windows(error) if error.kind() == io::ErrorKind::NotFound => {
            let gone = path.parent().is_some_and(|folder| !fs::exists(exact(folder)).unwrap_or(true));
            let words =
                if gone { format!("the folder of {name} is gone") } else { format!("{name} is no longer in the bin") };
            // It can still come back once there is such a folder again.
            Problem::new(words, gone)
        }
        refused => problem(path, Some(path), refused),
    }
}

/// Why `path` could not be changed, or get the name of `to`, for people.
fn problem(at: &Path, to: Option<&Path>, refused: Refused) -> Problem {
    let (path, to) = (shown(at), to.map(shown));
    let error = match refused {
        Refused::Another => {
            return Problem::new(format!("{path} is another file by now"), false);
        }
        Refused::NotEmpty => {
            return Problem::new(format!("there is something in {path} by now"), false);
        }
        Refused::Windows(error) => error,
    };
    let held = matches!(error.raw_os_error(), Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION));
    let look = (held || error.kind() == io::ErrorKind::PermissionDenied).then(|| at.to_path_buf());
    let (words, passing) = match (error.kind(), error.raw_os_error()) {
        (io::ErrorKind::AlreadyExists, _) => (format!("{} is here already", to.unwrap_or(path)), true),
        (io::ErrorKind::NotFound, _) => (format!("{path} is gone"), false),
        _ if held => (format!("{path} is open in another program"), true),
        (io::ErrorKind::PermissionDenied, _) => (
            format!(
                "Windows does not let you change {path}. A program may be using it, or it belongs to somebody else"
            ),
            true,
        ),
        (_, Some(ERROR_NOT_SAME_DEVICE)) => (format!("{path} is on another drive"), false),
        (io::ErrorKind::StorageFull, _) => ("The drive is full".into(), true),
        (io::ErrorKind::ReadOnlyFilesystem, _) => ("Nothing can be changed on this drive".into(), true),
        (_, Some(ERROR_TIMEOUT)) => {
            (format!("{path} is still here: Windows does not answer about its Recycle Bin just now"), true)
        }
        // One of the shell's own, for which Windows has no words.
        (_, Some(code)) if code < 0 => (format!("{path} cannot be changed. Windows says only 0x{code:08X}"), true),
        _ => (format!("{path} cannot be changed: {error}"), true),
    };
    let rights = !held && look.is_some();
    Problem { look, rights, ..Problem::new(words, passing) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use files_windows::watch::{Stop, Watch};
    use std::cell::RefCell;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    pub(super) struct Folder(pub PathBuf);

    impl Folder {
        pub(super) fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-job-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub(super) fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        pub(super) fn names(&self) -> String {
            names(&self.0)
        }
    }

    /// The folder that files go to in tests: in `MOCHI_OTHER`, on another drive, or on this one as if it were one.
    pub(super) struct Other(Folder);

    impl Other {
        pub(super) fn new(name: &str) -> Self {
            let Some(other) = std::env::var_os("MOCHI_OTHER").map(PathBuf::from) else {
                return Self(Folder::new(&format!("{name}-other")));
            };
            let drive = |path: &Path| path.ancestors().last().map(Path::to_path_buf);
            assert_ne!(drive(&other), drive(&std::env::temp_dir()), "it is on the same drive");
            let path = other.join(format!("mochi-files-job-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(Folder(path))
        }

        pub(super) fn at(&self, name: &str) -> PathBuf {
            self.0.at(name)
        }
    }

    /// One for moving to `Other`.
    pub(super) fn across() -> Changer<'static> {
        if std::env::var_os("MOCHI_OTHER").is_some() { changer() } else { far() }
    }

    fn names(folder: &Path) -> String {
        let found = fs::read_dir(folder).unwrap().map(|found| found.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = found.collect();
        names.sort();
        names.join(", ")
    }

    impl Drop for Folder {
        /// Takes out of the user's bin too what came there from this folder, and nothing else.
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(exact(&self.0));
            for (kept, note) in in_bin(&self.0) {
                let _ = erase(&kept);
                let _ = erase(&note);
            }
        }
    }

    /// What is in the user's bin from below `folder`, each with its note.
    pub(super) fn in_bin(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
        use std::os::windows::ffi::OsStrExt;
        // The notes have no short names, as the folder for tests has on some PCs. The folder itself may be gone.
        let temp = std::env::temp_dir();
        let whole = fs::canonicalize(&temp).unwrap();
        let whole = whole.to_str().and_then(|whole| whole.strip_prefix(r"\\?\")).map_or(temp.as_path(), Path::new);
        let folder = &folder.strip_prefix(&temp).map_or(folder.to_path_buf(), |below| whole.join(below));
        let ours: Vec<u8> =
            folder.as_os_str().encode_wide().chain([u16::from(b'\\')]).flat_map(u16::to_le_bytes).collect();
        let mut out = Vec::new();
        let Some(drive) = folder.ancestors().last() else { return out };
        for bin in fs::read_dir(drive.join("$Recycle.Bin")).into_iter().flatten().flatten() {
            for note in fs::read_dir(bin.path()).into_iter().flatten().flatten() {
                let name = note.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix("$I") else { continue };
                let what = fs::read(note.path()).unwrap_or_default();
                if what.windows(ours.len()).any(|part| part == ours) {
                    out.push((bin.path().join(format!("$R{rest}")), note.path()));
                }
            }
        }
        out
    }

    /// Tests that put much into the bin hold this meanwhile. At the same time they make Explorer lock its list of recent folders,
    /// for which everybody with something for the bin then waits minutes.
    pub(super) fn turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn never(_: &Path) -> bool {
        false
    }

    /// With the bin of this process, since a test is no helper. Skips where a name is taken.
    pub(super) fn changer() -> Changer<'static> {
        let bin = |paths: &[PathBuf]| bin::Bin::start().take(paths);
        let ask = &|_| Some(Reply { answer: Answer::Skip, all: false });
        Changer::new(bin, change::rename, &|_| {}, &|| false, ask, &|_, _| Turn::Now, Arc::default(), 0)
    }

    /// The same where every folder is on a drive of its own.
    pub(super) fn far() -> Changer<'static> {
        let rename: Rename = |from, to, id| match from.parent() == to.parent() {
            true => change::rename(from, to, id),
            false => Err(io::Error::from_raw_os_error(ERROR_NOT_SAME_DEVICE).into()),
        };
        Changer { rename, ..changer() }
    }

    pub(super) fn brought(told: Told) -> (Vec<(bool, String)>, Option<String>) {
        match told {
            Told::Brought { files, problem } => {
                (files.into_iter().map(|file| (file.from.is_some(), shown(&file.to))).collect(), problem)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn copies_get_a_free_name_and_go_into_the_bin_when_undone() {
        let folder = Folder::new("copies");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        fs::create_dir_all(folder.at("dir").join("in")).unwrap();
        fs::write(folder.at("dir").join("x"), "x").unwrap();
        fs::write(folder.at("a.txt"), "a").unwrap();
        let paths = vec![folder.at("a.txt"), folder.at("dir")];
        let copy = Job::Copy { paths: paths.clone(), into: folder.0.clone() };
        let (files, problem) = brought(run(copy.clone()));
        assert_eq!((files, problem), (vec![(false, "a (2).txt".into()), (false, "dir (2)".into())], None));
        run(Job::Rename { from: folder.at("a (2).txt"), to: folder.at("b") });
        run(Job::Undo);
        fs::write(folder.at("a (2).txt"), "worked on since").unwrap();
        assert_eq!(deleted(run(Job::Undo)), (2, 0, None));
        assert_eq!(folder.names(), "a.txt, dir");
        let (files, problem) = brought(run(Job::Redo));
        assert_eq!((files.len(), problem), (2, None));
        assert!(matches!(run(Job::Redo), Told::Renamed { .. }), "the next step is about the new copy");
        assert_eq!(folder.names(), "a.txt, b, dir, dir (2)");
        let into = Job::Copy { paths: vec![folder.at("dir"), folder.at("gone")], into: folder.at("dir").join("in") };
        let (files, problem) = brought(run(into));
        assert!(files.is_empty());
        assert_eq!(problem.as_deref(), Some("2 of 2 are not copied. dir cannot go into itself"));
        let (_, problem) = brought(run(Job::Copy { paths, into: folder.at("never") }));
        assert_eq!(problem.as_deref(), Some("The folder never is gone, or cannot be reached"));
    }

    #[test]
    fn copies_are_deleted_only_while_the_others_are_as_they_were() {
        let folder = Folder::new("duplicates");
        let write = || ["a", "b", "c"].map(|name| fs::write(folder.at(name), "same").unwrap());
        let stamps = || {
            let stamp = |name: &str| {
                let entry = entry(&folder.at(name)).unwrap();
                Stamp { path: folder.at(name), size: entry.size, modified: entry.modified }
            };
            vec![stamp("a"), stamp("b"), stamp("c")]
        };
        for for_good in [false, true] {
            let mut all = changer();
            write();
            let paths = vec![folder.at("b"), folder.at("c")];
            let job = Job::DeleteCopies { paths, for_good, all: stamps() };
            // The one to be kept is gone, or is something else by now.
            fs::remove_file(folder.at("a")).unwrap();
            let refused =
                |told: Told| matches!(told, Told::Refused { problem, .. } if problem.starts_with("a is gone"));
            assert!(refused(all.run(job.clone(), &never)));
            fs::write(folder.at("a"), "other").unwrap();
            assert!(refused(all.run(job.clone(), &never)) && all.again().is_none());
            assert_eq!(folder.names(), "a, b, c");
            write();
            let job = Job::DeleteCopies { paths: vec![folder.at("b"), folder.at("c")], for_good, all: stamps() };
            assert_eq!(deleted(all.run(job, &never)), (2, 0, None));
            assert_eq!(folder.names(), "a");
            let undone = all.run(Job::Undo, &never);
            assert_eq!(matches!(undone, Told::Restored { .. }), !for_good, "{undone:?}");
        }
    }

    #[test]
    fn what_is_moved_is_whole_at_one_end_and_comes_back() {
        for (kind, mut all) in [("near", changer()), ("far", far())] {
            let folder = Folder::new(kind);
            let mut run = |job: Job| all.run(job, &never);
            fs::create_dir(folder.at("to")).unwrap();
            fs::create_dir(folder.at("dir")).unwrap();
            for (name, content) in [("dot.", "dot"), ("dot", "another")] {
                fs::write(exact(&folder.at("dir").join(name)), content).unwrap();
            }
            fs::write(folder.at("a"), "mine").unwrap();
            fs::write(folder.at("to").join("a"), "theirs").unwrap();
            let paths = vec![folder.at("a"), folder.at("dir")];
            let there = Job::Move { paths: paths.clone(), into: folder.at("to"), cut: None };
            let (files, problem) = brought(run(there));
            assert_eq!(files, [(true, "dir".into())], "{kind}");
            assert_eq!(problem, None);
            assert_eq!((folder.names(), names(&folder.at("to"))), ("a, to".into(), "a, dir".into()));
            let dot = |at: &Path| fs::read_to_string(exact(&at.join("dir").join("dot."))).unwrap();
            assert_eq!(dot(&folder.at("to")), "dot");
            assert_eq!(fs::read(folder.at("to").join("a")).unwrap(), b"theirs");
            for _ in 0..2 {
                assert_eq!(brought(run(Job::Undo)), (vec![(true, "dir".into())], None), "{kind}");
                assert_eq!((folder.names(), dot(&folder.0)), ("a, dir, to".into(), "dot".into()));
                assert_eq!(brought(run(Job::Redo)), (vec![(true, "dir".into())], None), "{kind}");
            }
            // Its old name is taken for a while.
            fs::write(folder.at("dir"), "").unwrap();
            let (files, problem) = brought(run(Job::Undo));
            assert_eq!((files.len(), problem.as_deref()), (0, Some("dir is here already")), "{kind}");
            fs::remove_file(folder.at("dir")).unwrap();
            assert_eq!(brought(run(Job::Undo)).0.len(), 1);
            let (_, problem) =
                brought(run(Job::Move { paths: vec![folder.at("gone")], into: folder.0.clone(), cut: None }));
            assert_eq!(problem.as_deref(), Some("gone is gone"), "{kind}");
            for (to, words) in [("dir", "dir cannot go into itself"), ("", "dir is in this folder already")] {
                let into = if to.is_empty() { folder.0.clone() } else { folder.at(to) };
                let (_, problem) = brought(run(Job::Move { paths: vec![folder.at("dir")], into, cut: None }));
                assert_eq!(problem.as_deref(), Some(words), "{kind}");
            }
        }
    }

    #[test]
    fn an_original_that_will_not_go_stays_beside_its_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("stays");
        fs::create_dir(folder.at("to")).unwrap();
        fs::write(folder.at("a"), "a").unwrap();
        // It may be read, but not deleted.
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(folder.at("a")).unwrap();
        let mut all = far();
        let there = Job::Move { paths: vec![folder.at("a")], into: folder.at("to"), cut: None };
        let (files, problem) = brought(all.run(there, &never));
        assert_eq!(files, [(false, "a".into())]);
        assert!(problem.is_some_and(|words| words.contains("could not be deleted")));
        drop(open);
        assert_eq!((folder.names(), names(&folder.at("to"))), ("a, to".into(), "a".into()));
        assert_eq!(deleted(all.run(Job::Undo, &never)), (1, 0, None), "undoing takes the copy");
        assert_eq!(folder.names(), "a, to");
    }

    #[test]
    fn moved_files_take_the_permissions_of_their_new_folder() {
        let folder = Folder::new("rights");
        let icacls = |path: &Path, with: &[&str]| {
            let out = std::process::Command::new("icacls").arg(path).args(with).output().unwrap();
            assert!(out.status.success());
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        fs::create_dir(folder.at("to")).unwrap();
        // Everybody may read what is in there.
        icacls(&folder.at("to"), &["/grant", "*S-1-1-0:(OI)(CI)(R)"]);
        fs::create_dir(folder.at("dir")).unwrap();
        fs::write(folder.at("dir").join("in it"), "x").unwrap();
        // On some PCs what is new in the folder for tests takes none from there.
        icacls(&folder.at("dir"), &["/reset", "/T"]);
        let before = icacls(&folder.at("dir").join("in it"), &[]);
        let mut all = changer();
        all.run(Job::Move { paths: vec![folder.at("dir")], into: folder.at("to"), cut: None }, &never);
        let after = [folder.at("to"), folder.at("to").join("dir"), folder.at("to").join("dir").join("in it")];
        let after = after.map(|path| icacls(&path, &[]));
        assert!(after[2].contains("(I)(R)"), "{after:?}");
        all.run(Job::Undo, &never);
        assert_eq!(icacls(&folder.at("dir").join("in it"), &[]), before);
    }

    fn delete(paths: &[PathBuf], for_good: bool) -> Job {
        Job::Delete { paths: paths.to_vec(), for_good }
    }

    pub(super) fn deleted(told: Told) -> (usize, usize, Option<String>) {
        match told {
            Told::Deleted { gone, no_bin, problem, .. } => (gone.len(), no_bin.len(), problem),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn deleted_files_come_back_and_go_again() {
        let folder = Folder::new("bin");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        run(Job::NewFile(folder.0.clone()));
        run(Job::Rename { from: folder.at("New file.txt"), to: folder.at("a") });
        fs::create_dir(folder.at("tree")).unwrap();
        fs::write(folder.at("tree").join("in it"), "x").unwrap();
        assert_eq!(deleted(run(delete(&[folder.at("a"), folder.at("tree")], false))), (2, 0, None));
        assert_eq!(folder.names(), "");
        let Told::Restored { back, problem: None } = run(Job::Undo) else { panic!() };
        assert_eq!((back.len(), folder.names().as_str()), (2, "a, tree"));
        assert_eq!(fs::read(folder.at("tree").join("in it")).unwrap(), b"x");
        assert_eq!(deleted(run(Job::Redo)), (2, 0, None));
        run(Job::Undo);
        // The steps before it are still about the same files.
        assert!(matches!(run(Job::Undo), Told::Renamed { .. }) && matches!(run(Job::Undo), Told::Removed(_)));
        assert_eq!(folder.names(), "tree");
        run(delete(&[folder.at("tree")], true));
    }

    /// Where the bin has what was at `path`.
    fn kept(folder: &Folder, path: &Path) -> PathBuf {
        let mut found = in_bin(&folder.0).into_iter().map(|(kept, _)| kept);
        found.find(|kept| binned::origin(kept).unwrap().path.file_name() == path.file_name()).expect("it is in the bin")
    }

    #[test]
    fn what_is_put_back_is_where_it_was_and_replaces_nothing() {
        let folder = Folder::new("put-back");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        let (dir, a) = (folder.at("dir"), folder.at("dir").join("a.txt"));
        let tree = folder.at("tree");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("in it"), "x").unwrap();
        fs::write(&a, "old").unwrap();
        run(delete(&[a.clone(), tree.clone()], false));
        let paths = [kept(&folder, &a), kept(&folder, &tree)];
        // The folder it was in is gone too by now.
        fs::remove_dir(&dir).unwrap();
        let Told::Restored { back, problem: None } = run(Job::PutBack(paths.to_vec())) else { panic!() };
        assert_eq!((back.len(), fs::read(&a).unwrap()), (2, b"old".to_vec()));
        assert_eq!(fs::read(tree.join("in it")).unwrap(), b"x");
        assert!(in_bin(&folder.0).is_empty(), "no note is left there");
        // Undone, it is in the bin again and never gone for good, and done again, back.
        assert_eq!(deleted(run(Job::Undo)), (2, 0, None));
        assert_eq!((names(&dir), in_bin(&folder.0).len()), (String::new(), 2));
        // The steps before and after it know where the bin has them now.
        assert!(matches!(run(Job::Undo), Told::Restored { problem: None, .. }));
        assert_eq!(deleted(run(Job::Redo)), (2, 0, None));
        fs::write(&a, "new").unwrap();
        let Told::Restored { problem, .. } = run(Job::Redo) else { panic!() };
        assert_eq!(problem.as_deref(), Some("There is another a.txt by now, so it is back as a (2).txt"));
        assert_eq!(names(&dir), "a (2).txt, a.txt");
        assert_eq!((fs::read(&a).unwrap(), fs::read(dir.join("a (2).txt")).unwrap()), (b"new".into(), b"old".into()));
        let Told::Restored { back, problem: Some(problem) } = run(Job::PutBack(paths[..1].to_vec())) else { panic!() };
        assert!(back.is_empty() && problem.contains("no longer"), "{problem}");
    }

    #[test]
    fn in_the_bin_files_go_back_or_for_good_and_nothing_else_happens() {
        let folder = Folder::new("in-bin");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        for name in ["a", "b"] {
            fs::write(folder.at(name), name).unwrap();
        }
        run(delete(&[folder.at("a"), folder.at("b")], false));
        let (a, b) = (kept(&folder, &folder.at("a")), kept(&folder, &folder.at("b")));
        let place = PathBuf::from(recycle_bin::PLACE);
        for job in [
            Job::NewFolder(place.clone()),
            Job::NewFile(a.parent().unwrap().into()),
            Job::Rename { from: a.clone(), to: a.with_file_name("c") },
            Job::Copy { paths: vec![a.clone()], into: folder.0.clone() },
            Job::Move { paths: vec![folder.0.clone()], into: place, cut: None },
            Job::Move { paths: vec![a.clone()], into: folder.0.clone(), cut: None },
            delete(std::slice::from_ref(&a), false),
        ] {
            let told = run(job.clone());
            assert!(matches!(&told, Told::Refused { problem, .. } if problem == BINNED), "{job:?}: {told:?}");
        }
        assert_eq!((folder.names().as_str(), in_bin(&folder.0).len()), ("", 2));
        assert_eq!(deleted(run(delete(std::slice::from_ref(&a), true))), (1, 0, None));
        assert_eq!(
            in_bin(&folder.0),
            [(b.clone(), b.with_file_name(b.file_name().unwrap().to_str().unwrap().replace("$R", "$I")))]
        );
        // What was deleted here can still be undone, as far as it is there.
        let Told::Restored { back, problem } = run(Job::Undo) else { panic!() };
        assert_eq!((back.len(), folder.names().as_str(), problem.is_some()), (1, "b", true));
    }

    #[test]
    fn what_cannot_come_back_now_can_later_and_nothing_is_replaced() {
        let folder = Folder::new("back");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        fs::create_dir(folder.at("dir")).unwrap();
        let paths = ["a", "b"].map(|name| folder.at("dir").join(name));
        paths.iter().for_each(|path| fs::write(path, "old").unwrap());
        run(delete(&paths, false));
        fs::write(&paths[0], "new").unwrap();
        let Told::Restored { back, problem } = run(Job::Undo) else { panic!() };
        assert_eq!((back.len(), problem.as_deref()), (1, Some("1 of 2 are not brought back whole. a is here already")));
        assert_eq!(fs::read(&paths[0]).unwrap(), b"new");
        fs::remove_dir_all(folder.at("dir")).unwrap();
        let Told::Restored { problem, .. } = run(Job::Undo) else { panic!() };
        assert_eq!(problem.as_deref(), Some("the folder of a is gone"));
        fs::create_dir(folder.at("dir")).unwrap();
        assert!(matches!(run(Job::Undo), Told::Restored { problem: None, .. }));
        assert_eq!(fs::read(&paths[0]).unwrap(), b"old");
        // Another file with the name by now is not the one that was deleted.
        fs::remove_file(&paths[0]).unwrap();
        fs::write(&paths[0], "another").unwrap();
        assert_eq!(deleted(run(Job::Redo)), (0, 0, Some("a is another file by now".into())));
        assert_eq!(fs::read(&paths[0]).unwrap(), b"another");
    }

    #[test]
    fn for_good_takes_whole_trees_and_no_more() {
        let folder = Folder::new("good");
        let mut all = changer();
        fs::create_dir(folder.at("target")).unwrap();
        fs::write(folder.at("target").join("kept"), "x").unwrap();
        let deep = folder.at("tree").join("d".repeat(200)).join("e".repeat(100));
        fs::create_dir_all(exact(&deep)).unwrap();
        fs::write(exact(&deep.join("dot.")), "x").unwrap();
        for link in [folder.at("link"), folder.at("tree").join("link")] {
            let mut make = std::process::Command::new("cmd");
            make.args(["/c", "mklink", "/J"]).arg(&link).arg(folder.at("target"));
            assert!(make.output().unwrap().status.success());
        }
        fs::write(folder.at("locked"), "x").unwrap();
        let mut rights = fs::metadata(folder.at("locked")).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(folder.at("locked"), rights).unwrap();
        // Two names that Windows would take for the same.
        fs::write(folder.at("dot"), "stays").unwrap();
        fs::write(exact(&folder.at("dot.")), "goes").unwrap();
        let paths = ["tree", "link", "locked", "dot.", "never there"].map(|name| folder.at(name));
        assert_eq!(deleted(all.run(delete(&paths, true), &never)), (5, 0, None));
        assert_eq!(folder.names(), "dot, target");
        assert!(folder.at("target").join("kept").exists());
        assert_eq!(refused(all.run(Job::Undo, &never)), "There is nothing to undo");

        fs::create_dir(folder.at("half")).unwrap();
        fs::write(folder.at("half").join("open"), "x").unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::OpenOptions::new().read(true).share_mode(0).open(folder.at("half").join("open")).unwrap();
        let (gone, _, problem) = deleted(all.run(delete(&[folder.at("half")], true), &never));
        assert!(gone == 0 && problem.is_some_and(|words| words.starts_with("half is not deleted whole.")));
        drop(open);
    }

    #[test]
    fn a_folder_goes_into_the_bin_although_this_program_watches_one_in_it() {
        let folder = Folder::new("watched-bin");
        fs::create_dir_all(folder.at("a").join("b")).unwrap();
        let stop = Stop::new().unwrap();
        let (ready, started) = std::sync::mpsc::channel();
        let (below, until) = (folder.at("a").join("b"), stop.clone());
        let watching = std::thread::spawn(move || {
            let mut watch = Watch::start(&below, &until).unwrap();
            ready.send(()).unwrap();
            watch.wait();
        });
        started.recv().unwrap();
        let mut all = changer();
        let told = all.run(delete(&[folder.at("a")], false), &|_| {
            stop.set();
            true
        });
        assert_eq!(deleted(told), (1, 0, None));
        stop.set();
        watching.join().unwrap();
        assert!(matches!(all.run(Job::Undo, &never), Told::Restored { problem: None, .. }));
        assert!(folder.at("a").join("b").is_dir());
    }

    fn refused(told: Told) -> String {
        match told {
            Told::Refused { problem, .. } => problem,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn new_ones_take_a_free_name_and_go_back_and_forth() {
        let folder = Folder::new("new");
        let mut all = changer();
        let board = all.board.clone();
        let mut run = |job: Job| all.run(job, &never);
        fs::write(folder.at("new FOLDER"), "a file of the user's").unwrap();
        let Told::Made { path, entry, fresh } = run(Job::NewFolder(folder.0.clone())) else { panic!() };
        assert_eq!(
            (path, entry.name.as_str(), entry.folder, fresh),
            (folder.at("New folder (2)"), "New folder (2)", true, true)
        );
        run(Job::NewFile(folder.0.clone()));
        run(Job::NewFile(folder.0.clone()));
        run(Job::Rename { from: folder.at("New file (2).txt"), to: folder.at("mine.txt") });
        assert_eq!(folder.names(), "New file.txt, New folder (2), mine.txt, new FOLDER");
        for _ in 0..4 {
            assert!(!matches!(run(Job::Undo), Told::Refused { .. }));
        }
        assert_eq!(folder.names(), "new FOLDER");
        assert_eq!(refused(run(Job::Undo)), "There is nothing to undo");
        assert_eq!(board.steps(), (false, true));
        for _ in 0..4 {
            assert!(!matches!(run(Job::Redo), Told::Refused { .. }));
        }
        assert_eq!(folder.names(), "New file.txt, New folder (2), mine.txt, new FOLDER");
        assert_eq!(refused(run(Job::Redo)), "There is nothing to do again");
        assert_eq!(board.steps(), (true, false));
        run(Job::Undo);
        run(Job::NewFolder(folder.0.clone()));
        assert_eq!(refused(run(Job::Redo)), "There is nothing to do again", "something else was done since");
        assert_eq!(fs::read(folder.at("new FOLDER")).unwrap(), b"a file of the user's");
        assert_eq!(refused(run(Job::NewFile(folder.at("gone")))), "This folder is gone");
    }

    #[test]
    fn what_was_changed_since_is_not_undone_and_not_in_the_way() {
        let folder = Folder::new("since");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        run(Job::NewFolder(folder.0.clone()));
        run(Job::NewFile(folder.0.clone()));
        fs::write(folder.at("New file.txt"), "a day's work").unwrap();
        assert_eq!(refused(run(Job::Undo)), "Not undone: there is something in New file.txt by now");
        assert_eq!(run(Job::Undo), Told::Removed(folder.at("New folder")), "the one before it");
        assert_eq!(folder.names(), "New file.txt");

        fs::write(folder.at("a"), "1").unwrap();
        run(Job::Rename { from: folder.at("a"), to: folder.at("b") });
        fs::write(folder.at("a"), "2").unwrap();
        assert_eq!(refused(run(Job::Undo)), "Not undone: a is here already");
        fs::remove_file(folder.at("a")).unwrap();
        assert!(matches!(run(Job::Undo), Told::Renamed { .. }), "that has passed");
        run(Job::Redo);
        fs::remove_file(folder.at("b")).unwrap();
        fs::write(folder.at("b"), "3").unwrap();
        assert_eq!(refused(run(Job::Undo)), "Not undone: b is another file by now");
        assert_eq!(fs::read(folder.at("b")).unwrap(), b"3");
    }

    #[test]
    fn a_clash_or_a_file_in_use_changes_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("clash");
        let mut all = changer();
        let mut run = |from: &str, to: &str| all.run(Job::Rename { from: folder.at(from), to: folder.at(to) }, &never);
        fs::write(folder.at("a"), "1").unwrap();
        fs::write(folder.at("b"), "2").unwrap();
        assert_eq!(refused(run("a", "B")), "B is here already");
        assert_eq!(refused(run("x", "y")), "x is gone");
        let open = fs::OpenOptions::new().read(true).share_mode(0).open(folder.at("a")).unwrap();
        assert_eq!(refused(run("a", "c")), "a is open in another program");
        drop(open);
        assert!(matches!(run("a", "A"), Told::Renamed { entry, .. } if entry.name == "A"));
        assert_eq!((folder.names().as_str(), fs::read(folder.at("b")).unwrap()), ("A, b", b"2".to_vec()));
    }

    #[test]
    fn what_another_program_holds_is_said_with_its_name_and_goes_another_time() {
        use std::io::Read;
        use std::process::{Command, Stdio};
        let folder = Folder::new("holder");
        fs::create_dir(folder.at("dir")).unwrap();
        fs::create_dir(folder.at("to")).unwrap();
        let file = folder.at("dir").join("held.txt");
        fs::write(&file, "x").unwrap();
        fs::write(folder.at("free.txt"), "x").unwrap();
        let mut all = changer();
        let paths = vec![folder.at("dir"), folder.at("free.txt")];
        let jobs = [
            (Job::Move { paths: paths.clone(), into: folder.at("to"), cut: Some(7) }, "moved"),
            (Job::Delete { paths: paths.clone(), for_good: false }, "deleted"),
        ];
        for (job, done) in jobs {
            let open = format!("$f=[IO.File]::Open('{}','Open','Read','None');'o';Read-Host", file.display());
            let mut other = Command::new("powershell");
            other.args(["-NoProfile", "-Command", &open]).stdin(Stdio::piped()).stdout(Stdio::piped());
            let mut other = other.spawn().unwrap();
            other.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
            let told = all.run(job.clone(), &never);
            let _ = other.kill();
            let _ = other.wait();
            let (Told::Brought { problem, .. } | Told::Deleted { problem, .. }) = told else { panic!("{told:?}") };
            let problem = problem.unwrap();
            assert!(problem.starts_with(&format!("1 of 2 are not {done}. held.txt in dir is open in ")), "{problem}");
            assert!(problem.contains("PowerShell"), "{problem}");
            let again = all.again().unwrap();
            match (&again, &job) {
                (Job::Move { paths, cut, .. }, Job::Move { .. }) => assert_eq!((paths.len(), *cut), (1, Some(7))),
                (Job::Delete { paths, for_good: false }, Job::Delete { .. }) => assert_eq!(paths, &[folder.at("dir")]),
                other => panic!("{other:?}"),
            }
            all.run(again, &never);
            assert_eq!((folder.names().as_str(), all.again()), ("to", None), "{done}");
            all.run(Job::Undo, &never);
            all.run(Job::Undo, &never);
            assert_eq!(folder.names(), "dir, free.txt, to");
        }
    }

    #[test]
    fn what_fails_for_lack_of_rights_is_offered_to_an_administrator() {
        if mochi_windows::elevation::current().is_ok_and(|ours| ours.elevated) {
            // Nothing fails for that then.
            return;
        }
        let folder = Folder::new("locked-out");
        let locked = folder.at("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("a"), "x").unwrap();
        fs::write(folder.at("b"), "x").unwrap();
        let access = |arguments: &[&str]| {
            let mut icacls = std::process::Command::new("icacls");
            assert!(icacls.arg(&locked).args(arguments).output().unwrap().status.success());
        };
        let user = std::env::var("USERNAME").unwrap();
        access(&["/grant", &format!("{user}:(OI)(CI)(RX)")]);
        access(&["/inheritance:r"]);
        let jobs = [
            Job::NewFolder(locked.clone()),
            Job::Rename { from: locked.join("a"), to: locked.join("c") },
            Job::Delete { paths: vec![locked.join("a")], for_good: false },
            Job::Delete { paths: vec![locked.join("a")], for_good: true },
            Job::Copy { paths: vec![folder.at("b")], into: locked.clone() },
            Job::Move { paths: vec![folder.at("b")], into: locked.clone(), cut: Some(3) },
            Job::Copy { paths: vec![folder.at("a")], into: locked.clone() },
        ];
        fs::write(folder.at("a"), "new").unwrap();
        let replace = |clash: Clash| {
            assert_eq!(clash.replace, Replace::ToBin, "whether it can be is for the user to find out");
            Some(Reply { answer: Answer::Replace, all: true })
        };
        let mut offered = Vec::new();
        for admin in [false, true] {
            let mut all = Changer { ask: &replace, admin, ..changer() };
            for job in &jobs {
                let told = all.run(job.clone(), &never);
                offered.push((job.clone(), all.again(), told));
            }
        }
        access(&["/reset", "/T"]);
        for (i, (job, again, told)) in offered.into_iter().enumerate() {
            let wanted = (i < jobs.len()).then(|| Job::AsAdmin(Box::new(job)));
            assert_eq!(again, wanted, "{told:?}");
        }
        assert_eq!((names(&locked), folder.names()), ("a".into(), "a, b, locked".into()));
        assert_eq!(fs::read(locked.join("a")).unwrap(), b"x");
    }

    #[test]
    fn files_come_out_of_an_archive_and_never_into_one() {
        let folder = Folder::new("archive");
        let zip = folder.at("Pack.zip");
        archive::tests::make(&zip, &[("a.txt", "from the archive"), ("dir/in/b.txt", "b"), ("dir/empty/", "")]);
        let before = fs::read(&zip).unwrap();
        fs::create_dir(folder.at("to")).unwrap();
        fs::write(folder.at("to").join("a.txt"), "mine").unwrap();
        let both = |_: Clash| Some(Reply { answer: Answer::KeepBoth, all: true });
        let mut all = Changer { ask: &both, ..changer() };
        let mut run = |job: Job| all.run(job, &never);
        let inside = [zip.join("a.txt"), zip.join("dir")].to_vec();
        run(Job::Copy { paths: inside.clone(), into: folder.at("to") });
        let to = |name: &str| folder.at("to").join(name);
        assert_eq!(names(&folder.at("to")), "a (2).txt, a.txt, dir");
        assert_eq!(fs::read(to("a (2).txt")).unwrap(), b"from the archive");
        assert_eq!((fs::read(to("a.txt")).unwrap(), names(&to("dir"))), (b"mine".to_vec(), "empty, in".into()));
        assert_eq!(fs::read(to(r"dir\in\b.txt")).unwrap(), b"b");
        // 2026-05-17 12:30:10 by the clock here, for what the archive dates.
        let date = |path: PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(date(to("a (2).txt")), date(to(r"dir\empty")));
        assert_eq!(deleted(run(Job::Undo)), (2, 0, None));
        assert_eq!(names(&folder.at("to")), "a.txt");
        run(Job::Redo);
        assert_eq!(names(&folder.at("to")), "a (2).txt, a.txt, dir");

        for job in [
            Job::Copy { paths: vec![to("a.txt")], into: zip.clone() },
            Job::Move { paths: vec![to("a.txt")], into: zip.join("dir"), cut: None },
            Job::Move { paths: inside.clone(), into: folder.at("to"), cut: None },
            Job::Delete { paths: inside.clone(), for_good: true },
            Job::Delete { paths: inside, for_good: false },
            Job::NewFolder(zip.clone()),
            Job::NewFile(zip.join("dir")),
            Job::Rename { from: zip.join("a.txt"), to: zip.join("b.txt") },
        ] {
            assert_eq!(refused(run(job)), CLOSED);
        }
        assert_eq!((fs::read(&zip).unwrap(), fs::read(to("a.txt")).unwrap()), (before, b"mine".to_vec()));
    }

    #[test]
    fn an_archive_is_unpacked_beside_itself_whole_or_not_at_all() {
        let folder = Folder::new("unpack");
        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        archive::tests::make(&folder.at("Pack.zip"), &[("a", "1"), ("b", "2")]);
        fs::write(folder.at("broken.zip"), "PK").unwrap();
        fs::write(folder.at("Pack"), "a file of the user's").unwrap();
        let both = Job::Unpack(vec![folder.at("Pack.zip"), folder.at("broken.zip")]);
        let (files, problem) = brought(run(both));
        assert_eq!(files, [(false, "Pack (2)".into())]);
        assert!(problem.is_some_and(|words| words.contains("broken.zip cannot be unpacked: ")));
        assert_eq!(names(&folder.at("Pack (2)")), "a, b");
        for _ in 0..2 {
            assert_eq!(deleted(run(Job::Undo)), (1, 0, None));
            assert_eq!(folder.names(), "Pack, Pack.zip, broken.zip");
            run(Job::Redo);
            assert_eq!(names(&folder.at("Pack (2)")), "a, b", "unpacked again, and not the archive copied");
        }
        // One damaged byte in the second file: nothing of the first stays.
        let mut bytes = fs::read(folder.at("Pack.zip")).unwrap();
        let at = bytes.windows(4).rposition(|four| four == b"???2").unwrap() + 3;
        bytes[at] = b'3';
        fs::write(folder.at("Pack.zip"), bytes).unwrap();
        let (files, problem) = brought(run(Job::Unpack(vec![folder.at("Pack.zip")])));
        assert!(files.is_empty() && problem.is_some_and(|words| words == "b cannot be unpacked: it is damaged"));
        assert_eq!(folder.names(), "Pack, Pack (2), Pack.zip, broken.zip");
    }

    #[test]
    fn files_and_folders_are_packed_and_come_out_the_same() {
        let folder = Folder::new("pack");
        let deep = folder.at(r"Żółć 🍡\deep");
        fs::create_dir_all(deep.join("empty")).unwrap();
        fs::write(deep.join("a.txt"), "mochi ".repeat(1000)).unwrap();
        // Several parts, some of which cannot be packed smaller.
        let mut state = 5u32;
        let large: Vec<u8> = (0..1_700_000u32)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if i / 300_000 % 2 == 0 { (state >> 20) as u8 } else { (i / 9) as u8 }
            })
            .collect();
        fs::write(deep.join("large.bin"), &large).unwrap();
        fs::write(folder.at("nothing"), "").unwrap();
        let mut link = std::process::Command::new("cmd");
        link.args(["/c", "mklink", "/J"]).arg(deep.join("back")).arg(&folder.0);
        assert!(link.output().unwrap().status.success());
        fs::write(folder.at("Żółć 🍡.zip"), "the user's").unwrap();

        let mut all = changer();
        let mut run = |job: Job| all.run(job, &never);
        let one = Job::Pack { paths: vec![folder.at("Żółć 🍡")], into: folder.0.clone() };
        let (files, problem) = brought(run(one));
        assert_eq!(files, [(false, "Żółć 🍡 (2).zip".into())]);
        assert!(problem.is_some_and(|words| words.starts_with("A link was left out")));
        assert_eq!(fs::read(folder.at("Żółć 🍡.zip")).unwrap(), b"the user's");
        let zip = folder.at("Żółć 🍡 (2).zip");
        assert!(fs::metadata(&zip).unwrap().len() < 1_300_000);
        assert_eq!(deleted(run(Job::Undo)), (1, 0, None));
        assert!(!zip.exists());
        run(Job::Redo);
        run(Job::Copy { paths: vec![zip.join("Żółć 🍡")], into: zip.clone() });
        fs::create_dir(folder.at("out")).unwrap();
        run(Job::Copy { paths: vec![zip.join("Żółć 🍡")], into: folder.at("out") });
        let out = folder.at(r"out\Żółć 🍡\deep");
        assert_eq!(names(&out), "a.txt, empty, large.bin");
        assert!(fs::read(out.join("large.bin")).unwrap() == large);
        let date = |path: PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        let apart = date(out.join("a.txt")).duration_since(date(deep.join("a.txt")));
        assert!(apart.unwrap_or_else(|apart| apart.duration()) < Duration::from_secs(1));

        // Two of one name from different folders, as a search finds them.
        fs::write(folder.at(r"out\nothing"), "something").unwrap();
        let paths = vec![folder.at("nothing"), folder.at(r"out\nothing")];
        let (files, problem) = brought(run(Job::Pack { paths, into: folder.0.clone() }));
        let zip = folder.at(&files[0].1);
        assert_eq!((files[0].1.starts_with("mochi-files-job-pack-"), problem), (true, None));
        assert_eq!(archive::size(&zip).unwrap().unwrap(), 9);
        let inside = Job::Pack { paths: vec![zip.join("nothing")], into: folder.0.clone() };
        assert_eq!(refused(run(inside)), CLOSED);
    }

    #[test]
    fn a_pack_that_is_stopped_or_cannot_read_leaves_nothing_behind() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("pack-stop");
        fs::create_dir(folder.at("dir")).unwrap();
        for i in 0..5 {
            fs::write(folder.at("dir").join(format!("{i}")), vec![i; 900_000]).unwrap();
        }
        let job = Job::Pack { paths: vec![folder.at("dir")], into: folder.0.clone() };
        for after in [0, 1, 4, 9, 14] {
            let count = std::cell::Cell::new(0);
            let stopped = || {
                count.set(count.get() + 1);
                count.get() > after
            };
            let mut all = Changer { stopped: &stopped, ..changer() };
            let words = refused(all.run(job.clone(), &never));
            assert!(words.contains("was stopped") && all.again().is_none(), "{words}");
            assert_eq!(folder.names(), "dir", "after {after}");
        }
        let mut open = fs::OpenOptions::new();
        let held = open.write(true).share_mode(0).open(folder.at(r"dir\3")).unwrap();
        let mut all = changer();
        let words = refused(all.run(job.clone(), &never));
        assert!(words.starts_with("3 is open"), "{words}");
        assert_eq!((folder.names(), all.again()), ("dir".into(), Some(job.clone())));
        drop(held);
        all.run(job, &never);
        assert_eq!(folder.names(), "dir, dir.zip");
    }

    #[test]
    fn why_is_said_in_words() {
        let dir = Path::new(r"C:\x\dir");
        let open = |by: &[&str]| Why::Open { what: dir.join("a"), by: by.iter().map(|by| by.to_string()).collect() };
        let right = |owner: Option<&str>| Why::NoRight { what: dir.into(), owner: owner.map(Into::into) };
        for (why, words) in [
            (open(&["Word"]), Some("a in dir is open in Word")),
            (open(&["Word", "Paint"]), Some("a in dir is open in Word and Paint")),
            (open(&["Word", "Paint", "x", "y"]), Some("a in dir is open in Word, Paint and 2 more")),
            (open(&[]), None),
            (right(Some("SYSTEM")), Some("dir belongs to SYSTEM, and you have no right to change it")),
            (right(None), Some("You have no right to change dir")),
        ] {
            assert_eq!(because(dir, why).as_deref(), words);
        }
    }

    #[test]
    fn a_folder_is_renamed_although_this_program_watches_one_in_it() {
        let folder = Folder::new("watched");
        fs::create_dir_all(folder.at("a").join("b")).unwrap();
        let stop = Stop::new().unwrap();
        let (ready, started) = std::sync::mpsc::channel();
        let (below, until) = (folder.at("a").join("b"), stop.clone());
        let watching = std::thread::spawn(move || {
            let mut watch = Watch::start(&below, &until).unwrap();
            ready.send(()).unwrap();
            watch.wait();
        });
        started.recv().unwrap();
        let mut all = changer();
        let job = Job::Rename { from: folder.at("a"), to: folder.at("c") };
        assert!(refused(all.run(job.clone(), &never)).starts_with("Windows does not let you change a"));
        let asked = RefCell::new(None);
        let told = all.run(job, &|below| {
            *asked.borrow_mut() = Some(below.to_path_buf());
            stop.set();
            true
        });
        assert!(matches!(told, Told::Renamed { .. }), "{told:?}");
        assert_eq!(asked.into_inner(), Some(folder.at("a")));
        watching.join().unwrap();
        assert!(folder.at("c").join("b").is_dir());
    }
}
