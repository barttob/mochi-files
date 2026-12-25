//! Everything that changes files: one job after another on a thread of its own, which also keeps what it did, to undo it.
//!
//! The rules are in docs/decisions/0015-changing-files.md. Nothing is ever replaced.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use files_core::entry::Entry;
use files_windows::access;
use files_windows::bin::{self, Fate};
use files_windows::change::{self, Id, Refused, exact};

use crate::copy::{Meter, Plan, Trouble, erase};
use crate::read;

/// Steps that can be undone.
const MOST: usize = 100;
/// How often a free name is looked for.
const TRIES: u32 = 10_000;
/// How long a folder is tried again that this program itself held, by watching one below it.
const HELD: Duration = Duration::from_secs(1);

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_NOT_SAME_DEVICE: i32 = 17;
const ERROR_FILE_TOO_LARGE: i32 = 223;
/// Windows' word for a copy that was told to stop.
const ERROR_REQUEST_ABORTED: i32 = 1235;
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Make a new one in this folder, with a name that is free.
    NewFolder(PathBuf),
    NewFile(PathBuf),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// Into the Recycle Bin, or `for_good`: only when the user has said so in those words.
    Delete {
        paths: Vec<PathBuf>,
        for_good: bool,
    },
    /// Into the folder `into`. Copies get a free name there; what is moved keeps its own.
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
    /// Undo the last job, and do the last one undone again.
    Undo,
    Redo,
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
        problem: Option<String>,
    },
    /// These are back from the bin.
    Restored {
        back: Vec<(PathBuf, Entry)>,
        problem: Option<String>,
    },
    /// These were copied or moved.
    Brought {
        files: Vec<Brought>,
        problem: Option<String>,
    },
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
    Made { path: PathBuf, folder: bool, id: Id },
    Renamed { from: PathBuf, to: PathBuf, id: Id },
    Binned(Vec<Kept>),
    Copied(Vec<Pair>),
    Moved(Vec<Pair>),
}

/// A file at `to` that was at `from`, or is a copy of the one there.
#[derive(Clone, Debug)]
struct Pair {
    from: PathBuf,
    to: PathBuf,
    /// Of the one at `to`.
    id: Id,
}

/// What to copy or move where, and which file it has to be.
type Wanted = (PathBuf, PathBuf, Option<Id>);

/// What came of copying or moving.
#[derive(Default)]
struct Passed {
    copied: Vec<Pair>,
    moved: Vec<Pair>,
    files: Vec<Brought>,
    /// Each with the place of what it is about among those wanted.
    problems: Vec<(usize, Problem)>,
    /// What else there is to say, when all went well.
    remark: Option<String>,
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
            Self::Binned(all) => all.iter_mut().map(|kept| &mut kept.id).collect(),
            Self::Copied(all) | Self::Moved(all) => all.iter_mut().map(|pair| &mut pair.id).collect(),
        }
    }
}

/// Gives a file another path on the same drive, as `change::rename`.
type Rename = fn(&Path, &Path, Option<Id>) -> Result<Id, Refused>;

pub(crate) struct Changer<'a> {
    /// Puts files into the bin.
    bin: fn(&[PathBuf]) -> Vec<Fate>,
    rename: Rename,
    /// Hears how much of a copy is done, in hundredths.
    step: &'a dyn Fn(u32),
    /// Whether copies are to stop.
    stopped: &'a dyn Fn() -> bool,
    /// The last is the last one done, or undone.
    undo: Vec<Done>,
    redo: Vec<Done>,
}

/// What went wrong with which file, and whether it may go well another time.
struct Problem {
    words: String,
    passing: bool,
}

impl<'a> Changer<'a> {
    pub(crate) fn new(
        bin: fn(&[PathBuf]) -> Vec<Fate>,
        rename: Rename,
        step: &'a dyn Fn(u32),
        stopped: &'a dyn Fn() -> bool,
    ) -> Self {
        Self { bin, rename, step, stopped, undo: Vec::new(), redo: Vec::new() }
    }

    /// Does `job`. `let_go` has the window stop watching what is below a folder, and says whether it did.
    pub(crate) fn run(&mut self, job: Job, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let done = match &job {
            Job::NewFolder(folder) => self.new_one(folder, true),
            Job::NewFile(folder) => self.new_one(folder, false),
            Job::Rename { from, to } => self.name(from, to, let_go),
            Job::Delete { paths, for_good: false } => {
                let (told, done) = self.recycle(paths.iter().map(|path| (path.clone(), None)).collect(), let_go);
                if let Some(done) = done {
                    self.did(done);
                }
                Ok(told)
            }
            Job::Delete { paths, for_good: true } => {
                // What was undone before may have been about these.
                self.redo.clear();
                Ok(erase_all(paths))
            }
            Job::Copy { paths, into } => Ok(self.bring_all(paths, into, false, let_go)),
            Job::Move { paths, into, .. } => Ok(self.bring_all(paths, into, true, let_go)),
            Job::Undo => self.undo(let_go),
            Job::Redo => self.redo(let_go),
        };
        done.unwrap_or_else(|problem| Told::Refused { job, problem: problem.words })
    }

    /// The file that was `old` is `new`: made again, or numbered anew by its drive. All steps that are about it are now
    /// about that.
    fn became(&mut self, old: Id, new: Id) {
        for id in self.undo.iter_mut().chain(&mut self.redo).flat_map(Done::ids) {
            if *id == old {
                *id = new;
            }
        }
    }

    /// Puts files into the bin, those with an `Id` only when they are still that one.
    fn recycle(&mut self, files: Vec<(PathBuf, Option<Id>)>, let_go: &dyn Fn(&Path) -> bool) -> (Told, Option<Done>) {
        let count = files.len();
        let mut problems = Vec::new();
        let same =
            |(path, expected): &(PathBuf, Option<Id>)| expected.is_none_or(|id| change::id(path).ok() == Some(id));
        let (files, others): (Vec<_>, Vec<_>) = files.into_iter().partition(same);
        problems.extend(others.iter().map(|(path, _)| problem(path, None, Refused::Another).words));
        let paths: Vec<PathBuf> = files.into_iter().map(|(path, _)| path).collect();
        let before: Vec<Option<Id>> = paths.iter().map(|path| change::id(path).ok()).collect();
        let mut fates = (self.bin)(&paths);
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
        let (mut gone, mut no_bin, mut all) = (Vec::new(), Vec::new(), Vec::new());
        for ((path, fate), before) in paths.into_iter().zip(fates).zip(before) {
            match fate {
                Fate::Binned(kept) => {
                    // One that cannot be told from others stays in the bin, and is not undone.
                    if let Ok(id) = change::id(&kept) {
                        if let Some(before) = before {
                            self.became(before, id);
                        }
                        all.push(Kept { path: path.clone(), kept, id });
                    }
                    gone.push(path);
                }
                Fate::NoBin => no_bin.push(path),
                Fate::Failed(code) => {
                    let error = io::Error::from_raw_os_error(code);
                    problems.push(problem(&path, None, error.into()).words);
                }
            }
        }
        let problem = several(count, problems, "deleted");
        (Told::Deleted { gone, no_bin, problem }, (!all.is_empty()).then_some(Done::Binned(all)))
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
                        problems.push(format!("{} is back, but may have lost permissions", shown(&kept.path)));
                    }
                    if let Ok(entry) = entry(&kept.path) {
                        back.push((kept.path.clone(), entry));
                    }
                    done.push(kept);
                }
                Err(problem) => {
                    problems.push(problem.words);
                    if problem.passing {
                        left.push(kept);
                    }
                }
            }
        }
        if !left.is_empty() {
            self.undo.push(Done::Binned(left));
        }
        if !done.is_empty() {
            self.redo.push(Done::Binned(done));
        }
        Ok(Told::Restored { back, problem: several(count, problems, "brought back whole") })
    }

    fn bring_all(&mut self, paths: &[PathBuf], into: &Path, moves: bool, let_go: &dyn Fn(&Path) -> bool) -> Told {
        if fs::metadata(exact(into)).is_err() {
            let problem = Some(format!("The folder {} is gone, or cannot be reached", shown(into)));
            return Told::Brought { files: Vec::new(), problem };
        }
        let to = |path: &PathBuf| (path.clone(), into.join(path.file_name().unwrap_or_default()), None);
        let passed = self.bring(paths.iter().map(to).collect(), moves, !moves, let_go);
        // Something can only be copied of what was to be moved when the original would not go.
        if !passed.copied.is_empty() {
            self.did(Done::Copied(passed.copied));
        }
        if !passed.moved.is_empty() {
            self.did(Done::Moved(passed.moved));
        }
        let words = passed.problems.into_iter().map(|(_, problem)| problem.words).collect();
        Told::Brought {
            files: passed.files,
            problem: several(paths.len(), words, if moves { "moved" } else { "copied" }).or(passed.remark),
        }
    }

    /// Copies or moves files, to the next free name when `free`. On the same drive they only get another path; to another
    /// one they are copied, and the original goes when that is whole.
    fn bring(&mut self, wanted: Vec<Wanted>, moves: bool, free: bool, let_go: &dyn Fn(&Path) -> bool) -> Passed {
        let mut out = Passed::default();
        let mut plans = Vec::new();
        for (i, (from, to, expected)) in wanted.into_iter().enumerate() {
            let id = change::id(&from).ok();
            if expected.is_some() && id != expected {
                out.problems.push((i, problem(&from, None, Refused::Another)));
                continue;
            }
            if let Some(words) = nowhere(&from, &to, moves) {
                out.problems.push((i, Problem { words, passing: false }));
                continue;
            }
            if moves {
                let refused = match self.shift(&from, &to, expected, let_go) {
                    Ok(new) => {
                        if let Some(old) = id {
                            self.became(old, new);
                        }
                        // It keeps its own permissions, and has those of its new folder beside them.
                        let alike = from.parent().zip(to.parent()).is_some_and(|(a, b)| access::same(a, b));
                        if !alike && access::inherit(&to).is_err() {
                            let words = format!("{} still has the permissions of its old folder", shown(&to));
                            out.remark = Some(words);
                        }
                        out.passed(from, to, new, true);
                        continue;
                    }
                    Err(refused) => refused,
                };
                let far =
                    matches!(&refused, Refused::Windows(error) if error.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE));
                if !far {
                    out.problems.push((i, problem(&from, Some(&to), refused)));
                    continue;
                }
            }
            match Plan::new(&from, self.stopped) {
                Ok(plan) => plans.push((i, from, to, id, plan)),
                Err(trouble) => out.problems.push((i, copy_problem(&from, &to, trouble))),
            }
        }
        let mut meter = Meter::new(plans.iter().map(|(.., plan)| plan.cost()).sum(), self.step, self.stopped);
        for (i, from, to, id, plan) in plans {
            let (to, new) = match plan.run(&to, free, moves, &mut meter) {
                Ok(done) => done,
                Err(trouble) => {
                    out.problems.push((i, copy_problem(&from, &to, trouble)));
                    continue;
                }
            };
            let gone = if !moves {
                false
            } else if !plan.still(self.stopped) {
                let words = format!("{} was changed meanwhile: there is a copy, and the original stays", shown(&from));
                out.problems.push((i, Problem { words, passing: false }));
                false
            } else if let Err(error) = erase(&from) {
                let why = problem(&from, None, error.into()).words;
                let words = format!("{} is copied whole, but the original could not be deleted. {why}", shown(&from));
                out.problems.push((i, Problem { words, passing: false }));
                false
            } else {
                true
            };
            if let Some(old) = id.filter(|_| gone) {
                self.became(old, new);
            }
            out.passed(from, to, new, gone);
        }
        out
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

    /// Moves files back to where they were (`back`), or there again.
    fn move_again(&mut self, all: Vec<Pair>, back: bool, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let wanted = all.iter().map(|pair| {
            let (from, to) = (pair.from.clone(), pair.to.clone());
            if back { (to, from, Some(pair.id)) } else { (from, to, Some(pair.id)) }
        });
        let passed = self.bring(wanted.collect(), true, false, let_go);
        let turned = |pair: Pair| if back { Pair { from: pair.to, to: pair.from, ..pair } } else { pair };
        let moved: Vec<Pair> = passed.moved.into_iter().map(turned).collect();
        // What can never be moved must not stand in the way of what was done before it.
        let passing = passed.problems.iter().filter(|(_, problem)| problem.passing);
        let left: Vec<Pair> = passing.map(|(i, _)| all[*i].clone()).collect();
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if !left.is_empty() {
            from.push(Done::Moved(left));
        }
        if !moved.is_empty() {
            to.push(Done::Moved(moved));
        }
        if !passed.copied.is_empty() {
            self.undo.push(Done::Copied(passed.copied));
        }
        let words = passed.problems.into_iter().map(|(_, problem)| problem.words).collect();
        Told::Brought { files: passed.files, problem: several(all.len(), words, "moved").or(passed.remark) }
    }

    /// Takes copies away again: into the bin, since something may have been done with them since.
    fn uncopy(&mut self, all: Vec<Pair>, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let (told, _) = self.recycle(all.iter().map(|pair| (pair.to.clone(), Some(pair.id))).collect(), let_go);
        if let Told::Deleted { gone, no_bin, .. } = &told {
            let (away, left): (Vec<_>, Vec<_>) = all.into_iter().partition(|pair| gone.contains(&pair.to));
            // Those that no bin takes are asked about, and those that are others by now stay.
            let same = |pair: &Pair| !no_bin.contains(&pair.to) && change::id(&pair.to).ok() == Some(pair.id);
            let left: Vec<Pair> = left.into_iter().filter(same).collect();
            if !left.is_empty() {
                self.undo.push(Done::Copied(left));
            }
            if !away.is_empty() {
                self.redo.push(Done::Copied(away));
            }
        }
        told
    }

    fn copy_again(&mut self, all: Vec<Pair>, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let wanted = all.iter().map(|pair| (pair.from.clone(), pair.to.clone(), None)).collect();
        let passed = self.bring(wanted, false, false, let_go);
        for pair in &passed.copied {
            // Steps after it may be about the copy that was taken away.
            if let Some(old) = all.iter().find(|old| old.to == pair.to) {
                self.became(old.id, pair.id);
            }
        }
        let passing = passed.problems.iter().filter(|(_, problem)| problem.passing);
        let left: Vec<Pair> = passing.map(|(i, _)| all[*i].clone()).collect();
        if !left.is_empty() {
            self.redo.push(Done::Copied(left));
        }
        if !passed.copied.is_empty() {
            self.undo.push(Done::Copied(passed.copied));
        }
        let words = passed.problems.into_iter().map(|(_, problem)| problem.words).collect();
        Told::Brought { files: passed.files, problem: several(all.len(), words, "copied") }
    }

    fn did(&mut self, done: Done) {
        self.redo.clear();
        if self.undo.len() == MOST {
            self.undo.remove(0);
        }
        self.undo.push(done);
    }

    fn new_one(&mut self, folder: &Path, is_folder: bool) -> Result<Told, Problem> {
        let (stem, extension) = if is_folder { ("New folder", "") } else { ("New file", ".txt") };
        for i in 1..=TRIES {
            let number = if i == 1 { String::new() } else { format!(" ({i})") };
            let path = folder.join(format!("{stem}{number}{extension}"));
            match make(&path, is_folder) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(Problem { words: "This folder is gone".into(), passing: false });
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
        Err(Problem { words: format!("There are too many called {stem} here"), passing: false })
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
        let nothing = || Problem { words: "There is nothing to undo".into(), passing: false };
        let done = self.undo.pop().ok_or_else(nothing)?;
        let (before, undone) = match &done {
            Done::Binned(all) => return self.bring_back(all.clone()),
            Done::Copied(all) => return Ok(self.uncopy(all.clone(), let_go)),
            Done::Moved(all) => return Ok(self.move_again(all.clone(), true, let_go)),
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
                self.redo.push(done);
                Ok(told)
            }
            Err(problem) => {
                // What can never be undone must not stand in the way of what was done before it.
                if problem.passing {
                    self.undo.push(done);
                }
                Err(Problem { words: format!("Not undone: {}", problem.words), ..problem })
            }
        }
    }

    fn redo(&mut self, let_go: &dyn Fn(&Path) -> bool) -> Result<Told, Problem> {
        let nothing = || Problem { words: "There is nothing to do again".into(), passing: false };
        let done = self.redo.pop().ok_or_else(nothing)?;
        let (before, again) = match &done {
            Done::Binned(all) => {
                let files = all.iter().map(|kept| (kept.path.clone(), Some(kept.id))).collect();
                let (told, done) = self.recycle(files, let_go);
                self.undo.extend(done);
                return Ok(told);
            }
            Done::Copied(all) => return Ok(self.copy_again(all.clone(), let_go)),
            Done::Moved(all) => return Ok(self.move_again(all.clone(), false, let_go)),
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
                self.undo.push(done);
                Ok(told)
            }
            Err(problem) => {
                if problem.passing {
                    self.redo.push(done);
                }
                Err(Problem { words: format!("Not done again: {}", problem.words), ..problem })
            }
        }
    }
}

impl Passed {
    fn passed(&mut self, from: PathBuf, to: PathBuf, id: Id, gone: bool) {
        if let Ok(entry) = entry(&to) {
            self.files.push(Brought { from: gone.then(|| from.clone()), to: to.clone(), entry });
        }
        let list = if gone { &mut self.moved } else { &mut self.copied };
        list.push(Pair { from, to, id });
    }
}

/// Why it makes no sense to copy or move `from` to `to`.
fn nowhere(from: &Path, to: &Path, moves: bool) -> Option<String> {
    let real = |path: &Path| fs::canonicalize(exact(path)).ok();
    let into = to.parent().and_then(real)?;
    // One that is gone is told so later.
    let data = fs::symlink_metadata(exact(from)).ok()?;
    if moves && from.parent().and_then(real).as_ref() == Some(&into) {
        return Some(format!("{} is in this folder already", shown(from)));
    }
    let inside = data.is_dir() && !data.is_symlink() && into.starts_with(real(from)?);
    inside.then(|| format!("{} cannot go into itself", shown(from)))
}

/// Deletes files for good, folders with all that is in them. Links go, not what they point to.
fn erase_all(paths: &[PathBuf]) -> Told {
    let (mut gone, mut problems) = (Vec::new(), Vec::new());
    for path in paths {
        match erase(path) {
            Ok(()) => gone.push(path.clone()),
            Err(error) if error.kind() == io::ErrorKind::NotFound && !fs::exists(exact(path)).unwrap_or(true) => {
                gone.push(path.clone());
            }
            Err(error) => {
                let folder = entry(path).is_ok_and(|entry| entry.folder);
                let words = problem(path, None, error.into()).words;
                // Some of what was in it is gone by now, and that must not go unsaid.
                problems.push(if folder { format!("{} is not deleted whole. {words}", shown(path)) } else { words });
            }
        }
    }
    let problem = several(paths.len(), problems, "deleted");
    Told::Deleted { gone, no_bin: Vec::new(), problem }
}

/// What to say when some of `count` files had `problems`.
fn several(count: usize, problems: Vec<String>, done: &str) -> Option<String> {
    let first = problems.first()?;
    Some(if count == 1 { first.clone() } else { format!("{} of {count} are not {done}. {first}", problems.len()) })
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

/// The name of the file at `path`, for people.
fn shown(path: &Path) -> String {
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
            Problem { words, passing: gone }
        }
        refused => problem(path, Some(path), refused),
    }
}

/// Why `from` could not be copied to `to`, for people.
fn copy_problem(from: &Path, to: &Path, trouble: Trouble) -> Problem {
    let Trouble { path, error } = trouble;
    let name = shown(&path);
    let into = to.parent().unwrap_or(to);
    let (words, passing) = match (error.kind(), error.raw_os_error()) {
        (io::ErrorKind::Interrupted, _) | (_, Some(ERROR_REQUEST_ABORTED)) => {
            (format!("{} was stopped on its way", shown(from)), true)
        }
        (io::ErrorKind::NotFound, _) if fs::metadata(exact(into)).is_err() => {
            (format!("the folder {} is gone", shown(into)), true)
        }
        (io::ErrorKind::UnexpectedEof, _) => (format!("{name} was changed while it was copied"), true),
        (_, Some(ERROR_FILE_TOO_LARGE)) => (format!("{name} is too large for this drive"), false),
        (_, Some(ERROR_PRIVILEGE_NOT_HELD)) => {
            (format!("{name} is a link that Windows lets only administrators make"), false)
        }
        (io::ErrorKind::PermissionDenied, Some(ERROR_ACCESS_DENIED)) => {
            (format!("Windows does not let you read {name}, or write into {}", shown(into)), true)
        }
        _ => return problem(&path, Some(to), error.into()),
    };
    Problem { words, passing }
}

/// Why `path` could not be changed, or get the name of `to`, for people.
fn problem(path: &Path, to: Option<&Path>, refused: Refused) -> Problem {
    let (path, to) = (shown(path), to.map(shown));
    let error = match refused {
        Refused::Another => {
            return Problem { words: format!("{path} is another file by now"), passing: false };
        }
        Refused::NotEmpty => {
            return Problem { words: format!("there is something in {path} by now"), passing: false };
        }
        Refused::Windows(error) => error,
    };
    let (words, passing) = match (error.kind(), error.raw_os_error()) {
        (io::ErrorKind::AlreadyExists, _) => (format!("{} is here already", to.unwrap_or(path)), true),
        (io::ErrorKind::NotFound, _) => (format!("{path} is gone"), false),
        (_, Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)) => {
            (format!("{path} is open in another program"), true)
        }
        (io::ErrorKind::PermissionDenied, _) => (
            format!(
                "Windows does not let you change {path}. A program may be using it, or it belongs to somebody else"
            ),
            true,
        ),
        (_, Some(ERROR_NOT_SAME_DEVICE)) => (format!("{path} is on another drive"), false),
        (io::ErrorKind::StorageFull, _) => ("The drive is full".into(), true),
        (io::ErrorKind::ReadOnlyFilesystem, _) => ("Nothing can be changed on this drive".into(), true),
        _ => (format!("{path} cannot be changed: {error}"), true),
    };
    Problem { words, passing }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_windows::watch::{Stop, Watch};
    use std::cell::RefCell;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-job-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn names(&self) -> String {
            names(&self.0)
        }
    }

    fn names(folder: &Path) -> String {
        let found = fs::read_dir(folder).unwrap().map(|found| found.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = found.collect();
        names.sort();
        names.join(", ")
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn never(_: &Path) -> bool {
        false
    }

    /// With the bin of this process, since a test is no helper.
    fn changer() -> Changer<'static> {
        Changer::new(|paths| bin::Bin::start().take(paths), change::rename, &|_| {}, &|| false)
    }

    /// Takes files into the bin and out of there for good, for tests that bring none back: nothing is to be left there.
    fn gone(paths: &[PathBuf]) -> Vec<Fate> {
        let fates = bin::Bin::start().take(paths);
        for fate in &fates {
            let Fate::Binned(kept) = fate else { continue };
            erase(kept).unwrap();
            erase(&kept.with_file_name(shown(kept).replacen("$R", "$I", 1))).unwrap();
        }
        fates
    }

    /// The same where everything is on another drive.
    fn far() -> Changer<'static> {
        Changer { rename: |_, _, _| Err(io::Error::from_raw_os_error(ERROR_NOT_SAME_DEVICE).into()), ..changer() }
    }

    fn brought(told: Told) -> (Vec<(bool, String)>, Option<String>) {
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
        let mut all = Changer { bin: gone, ..changer() };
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
            assert_eq!(problem.as_deref(), Some("1 of 2 are not moved. a is here already"));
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
        let mut all = Changer { bin: gone, ..far() };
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
        let before = icacls(&folder.at("dir").join("in it"), &[]);
        let mut all = changer();
        all.run(Job::Move { paths: vec![folder.at("dir")], into: folder.at("to"), cut: None }, &never);
        assert!(icacls(&folder.at("to").join("dir").join("in it"), &[]).contains("(I)(R)"));
        all.run(Job::Undo, &never);
        assert_eq!(icacls(&folder.at("dir").join("in it"), &[]), before);
    }

    fn delete(paths: &[PathBuf], for_good: bool) -> Job {
        Job::Delete { paths: paths.to_vec(), for_good }
    }

    fn deleted(told: Told) -> (usize, usize, Option<String>) {
        match told {
            Told::Deleted { gone, no_bin, problem } => (gone.len(), no_bin.len(), problem),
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
        for _ in 0..4 {
            assert!(!matches!(run(Job::Redo), Told::Refused { .. }));
        }
        assert_eq!(folder.names(), "New file.txt, New folder (2), mine.txt, new FOLDER");
        assert_eq!(refused(run(Job::Redo)), "There is nothing to do again");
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
