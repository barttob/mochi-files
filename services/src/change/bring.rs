//! Copying and moving files, and what the user wants done where a name is taken.
//!
//! All questions that can be asked before come before anything is changed. What is replaced goes into the bin, and only once
//! what replaces it is whole and beside it (docs/decisions/0018-taken-names.md).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use files_core::entry::Entry;
use files_windows::access;
use files_windows::bin::{self, Fate};
use files_windows::change::{self, Id, Refused, exact};

use super::{
    Brought, Changer, Done, ERROR_ACCESS_DENIED, ERROR_FILE_TOO_LARGE, ERROR_NOT_SAME_DEVICE, ERROR_PRIVILEGE_NOT_HELD,
    ERROR_REQUEST_ABORTED, Job, Kept, Problem, Told, Turn, entry, from_bin_problem, problem, several, shown, whose,
};
use crate::archive;
use crate::copy::{self, Meter, Plan, Trouble, erase};

/// There is one with the name of a file that is to be copied or moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub here: Entry,
    pub comes: Entry,
    pub moves: bool,
    /// How many more names are taken, as far as that is known.
    pub others: usize,
    pub replace: Replace,
}

/// What replacing does with the one that is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replace {
    ToBin,
    /// Windows has no bin for it.
    ForGood,
    /// It is not possible: what comes is in it, or Windows does not let it go.
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    KeepBoth,
    Replace,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub answer: Answer,
    /// The same for the others.
    pub all: bool,
}

/// A file at `to` that was at `from`, or is a copy of the one there.
#[derive(Clone, Debug)]
pub(super) struct Pair {
    pub from: PathBuf,
    pub to: PathBuf,
    /// Of the one at `to`.
    pub id: Id,
    /// What was at `to` before.
    pub replaced: Option<Kept>,
}

/// What to do when the name is taken.
#[derive(Clone, Copy, Debug)]
enum Name {
    /// Leave the file where it is, and say so.
    Only,
    /// Take the next free one.
    Free,
    /// Replace this one, and no other.
    Replace(Id),
}

struct Wanted {
    from: PathBuf,
    to: PathBuf,
    /// Which file it has to be.
    expected: Option<Id>,
    name: Name,
}

/// What came of it. The numbers say which of those wanted it is about.
#[derive(Default)]
struct Passed {
    copied: Vec<(usize, Pair)>,
    moved: Vec<(usize, Pair)>,
    files: Vec<Brought>,
    problems: Vec<(usize, Problem)>,
    /// What else there is to say, when all went well.
    remark: Option<String>,
    /// The answer for all others that no bin takes.
    for_good: Option<Answer>,
    /// The user has stopped it in a question.
    off: bool,
}

/// Why a file did not get its place.
enum Not {
    Problem(Problem),
    /// The user has seen to that.
    Skipped,
    /// It is on another drive, and has to be copied.
    Far,
}

/// Where what was at a place is while another one takes that.
enum Room {
    Binned(Kept),
    /// In the bin, but nobody can say where.
    Gone,
    /// There is no bin: under this name beside it, until it can go.
    Aside(PathBuf, Id),
}

type LetGo<'a> = &'a dyn Fn(&Path) -> bool;

impl Changer<'_> {
    pub(super) fn bring_all(&mut self, paths: &[PathBuf], into: &Path, moves: bool, let_go: LetGo) -> Told {
        if fs::metadata(exact(into)).is_err() {
            let problem = Some(format!("The folder {} is gone, or cannot be reached", shown(into)));
            return Told::Brought { files: Vec::new(), problem };
        }
        let Some(wanted) = self.ask_first(paths, into, moves) else {
            return Told::Brought { files: Vec::new(), problem: None };
        };
        let froms: Vec<PathBuf> = wanted.iter().map(|one| one.from.clone()).collect();
        let mut passed = self.bring(wanted, moves, let_go);
        let problem = passed.problem(self, paths.len(), if moves { "moved" } else { "copied" });
        if passed.may_go() {
            let (paths, into) = (passed.left(&froms), into.to_path_buf());
            self.again = Some(if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } });
        }
        self.brought(passed, problem)
    }

    /// Unpacks archives, each beside itself.
    pub(super) fn unpack_all(&mut self, paths: &[PathBuf], let_go: LetGo) -> Told {
        let (mut wanted, mut froms, mut problems) = (Vec::new(), Vec::new(), Vec::new());
        for path in paths {
            match archive::to_unpack(path) {
                Ok((from, name)) => {
                    wanted.push(Wanted { from, to: path.with_file_name(name), expected: None, name: Name::Free });
                    froms.push(path.clone());
                }
                // They come after all others.
                Err(error) => {
                    let trouble = Trouble { path: path.clone(), error };
                    problems.push((paths.len(), copy_problem(path, path, trouble)));
                }
            }
        }
        let mut passed = self.bring(wanted, false, let_go);
        let may_go = passed.may_go();
        if may_go {
            self.again = Some(Job::Unpack(passed.left(&froms)));
        }
        passed.problems.extend(problems);
        let problem = passed.problem(self, paths.len(), "unpacked");
        self.brought(passed, problem)
    }

    /// Keeps what was done, to be undone, and tells of it.
    fn brought(&mut self, passed: Passed, problem: Option<String>) -> Told {
        // Something can only be copied of what was to be moved when the original would not go.
        for (list, done) in [(passed.copied, Done::Copied as fn(_) -> _), (passed.moved, Done::Moved)] {
            if !list.is_empty() {
                self.did(done(list.into_iter().map(|(_, pair)| pair).collect()));
            }
        }
        Told::Brought { files: passed.files, problem }
    }

    /// Asks about all names that are taken, before anything is changed. None when the user wants none of it after all.
    fn ask_first(&mut self, paths: &[PathBuf], into: &Path, moves: bool) -> Option<Vec<Wanted>> {
        let _open = paths.first().and_then(|path| archive::source(path));
        let mut wanted = Vec::new();
        let mut clashes = Vec::new();
        for from in paths {
            let to = into.join(from.file_name().unwrap_or_default());
            // A copy beside its original gets another name, without a word.
            let beside = real(from.parent()).is_some_and(|folder| real(to.parent()) == Some(folder));
            if !beside
                && nowhere(from, &to, moves).is_none()
                && let (Ok(comes), Ok(here)) = (archive::entry(from).unwrap_or_else(|| entry(from)), entry(&to))
            {
                clashes.push((wanted.len(), comes, here));
            }
            let name = if moves { Name::Only } else { Name::Free };
            wanted.push(Wanted { from: from.clone(), to, expected: None, name });
        }
        let mut skipped = Vec::new();
        let mut all: Option<Answer> = None;
        let count = clashes.len();
        for (n, (i, comes, here)) in clashes.into_iter().enumerate() {
            let Wanted { from, to, name, .. } = &mut wanted[i];
            let inside = real(Some(from)).zip(real(Some(to))).is_some_and(|(from, to)| from.starts_with(to));
            let id = change::id(to).ok().filter(|_| !inside);
            let replace = if id.is_some() { Replace::ToBin } else { Replace::Never };
            let known = all.filter(|answer| *answer != Answer::Replace || id.is_some());
            let answer = match known {
                Some(answer) => answer,
                None => {
                    let reply = (self.ask)(Clash { here, comes, moves, others: count - n - 1, replace })?;
                    all = all.or(reply.all.then_some(reply.answer));
                    reply.answer
                }
            };
            match (answer, id) {
                (Answer::KeepBoth, _) => *name = Name::Free,
                (Answer::Replace, Some(id)) => *name = Name::Replace(id),
                (Answer::Replace, None) => *name = Name::Only,
                (Answer::Skip, _) => skipped.push(i),
            }
        }
        let mut i = 0;
        wanted.retain(|_| {
            i += 1;
            !skipped.contains(&(i - 1))
        });
        Some(wanted)
    }

    /// Copies or moves files. On the same drive they only get another path; to another one they are copied, and the original
    /// goes when that is whole.
    fn bring(&mut self, wanted: Vec<Wanted>, moves: bool, let_go: LetGo) -> Passed {
        // Open until all of it is done, instead of once for each file in it.
        let _open = wanted.first().and_then(|one| archive::source(&one.from));
        let mut out = Passed::default();
        let mut plans = Vec::new();
        for (i, one) in wanted.into_iter().enumerate() {
            if out.off {
                out.problems.push((i, stopped(&one.from)));
                continue;
            }
            let id = change::id(&one.from).ok();
            if one.expected.is_some() && id != one.expected {
                out.problems.push((i, problem(&one.from, None, Refused::Another)));
                continue;
            }
            if let Some(words) = nowhere(&one.from, &one.to, moves) {
                out.problems.push((i, Problem::new(words, false)));
                continue;
            }
            if moves {
                match self.near(&one, &mut out, let_go) {
                    Ok((to, new, replaced)) => {
                        if let Some(old) = id {
                            self.became(old, new);
                        }
                        // It keeps its own permissions, and has those of its new folder beside them.
                        let alike = one.from.parent().zip(to.parent()).is_some_and(|(a, b)| access::same(a, b));
                        if !alike && access::inherit(&to).is_err() {
                            let words = format!("{} still has the permissions of its old folder", shown(&to));
                            out.remark = Some(words);
                        }
                        out.passed(i, Pair { from: one.from, to, id: new, replaced }, true);
                        continue;
                    }
                    Err(Not::Far) => {}
                    Err(Not::Skipped) => continue,
                    Err(Not::Problem(problem)) => {
                        out.problems.push((i, problem));
                        continue;
                    }
                }
            }
            match Plan::new(&one.from, self.stopped) {
                Ok(plan) => plans.push((i, one, id, plan)),
                Err(trouble) => out.problems.push((i, copy_problem(&one.from, &one.to, trouble))),
            }
        }
        self.wait_for_turn(&mut plans, &mut out);
        let mut meter = Meter::new(plans.iter().map(|(.., plan)| plan.cost()).sum(), self.step, self.stopped);
        for (i, one, id, plan) in plans {
            if out.off {
                out.problems.push((i, stopped(&one.from)));
                continue;
            }
            let (to, new, replaced) = match self.far(&one, &plan, moves, &mut meter, &mut out, let_go) {
                Ok(done) => done,
                Err(Not::Problem(problem)) => {
                    out.problems.push((i, problem));
                    continue;
                }
                Err(_) => continue,
            };
            let from = one.from;
            let gone = if !moves {
                false
            // Too late to stop: the copy is there, and with the original gone there is again one of it.
            } else if !plan.still(&|| false) {
                let words = format!("{} was changed meanwhile: there is a copy, and the original stays", shown(&from));
                out.problems.push((i, Problem::new(words, false)));
                false
            } else if let Err(error) = erase(&from) {
                let before = format!("{} is copied whole, but the original could not be deleted. ", shown(&from));
                let why = problem(&from, None, error.into()).after(&before);
                // Trying again would make another copy.
                out.problems.push((i, Problem { passing: false, ..why }));
                false
            } else {
                true
            };
            if let Some(old) = id.filter(|_| gone) {
                self.became(old, new);
            }
            out.passed(i, Pair { from, to, id: new, replaced }, gone);
        }
        out
    }

    /// Lets others go first when there is much to copy and they are at it. What they left is looked at again then.
    fn wait_for_turn(&self, plans: &mut Vec<(usize, Wanted, Option<Id>, Plan)>, out: &mut Passed) {
        let Some((_, first, ..)) = plans.first() else { return };
        let into = real(first.to.parent());
        let between: Vec<&Path> = plans.iter().map(|(_, one, ..)| one.from.as_path()).chain(into.as_deref()).collect();
        let turn = (self.large)(plans.iter().map(|(.., plan)| plan.cost()).sum(), &between);
        if turn == Turn::Now {
            return;
        }
        for (i, one, _, _) in std::mem::take(plans) {
            let id = change::id(&one.from).ok();
            if turn == Turn::Stopped {
                out.problems.push((i, stopped(&one.from)));
            } else if one.expected.is_some() && id != one.expected {
                out.problems.push((i, problem(&one.from, None, Refused::Another)));
            } else {
                match Plan::new(&one.from, self.stopped) {
                    Ok(plan) => plans.push((i, one, id, plan)),
                    Err(trouble) => out.problems.push((i, copy_problem(&one.from, &one.to, trouble))),
                }
            }
        }
    }

    /// Moves a file on its drive.
    fn near(&mut self, one: &Wanted, out: &mut Passed, let_go: LetGo) -> Result<(PathBuf, Id, Option<Kept>), Not> {
        let not = |to: &Path, refused| match refused {
            Refused::Windows(error) if error.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE) => Not::Far,
            refused => Not::Problem(problem(&one.from, Some(to), refused)),
        };
        match one.name {
            Name::Only => {
                let new =
                    self.shift(&one.from, &one.to, one.expected, let_go).map_err(|refused| not(&one.to, refused))?;
                Ok((one.to.clone(), new, None))
            }
            Name::Free => {
                let folder = entry(&one.from).is_ok_and(|entry| entry.folder);
                for i in 1..copy::TRIES {
                    let to = one.to.with_file_name(copy::numbered(one.to.file_name().unwrap_or_default(), i, folder));
                    match self.shift(&one.from, &to, one.expected, let_go) {
                        Err(Refused::Windows(error)) if error.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(refused) => return Err(not(&to, refused)),
                        Ok(new) => return Ok((to, new, None)),
                    }
                }
                Err(not(&one.to, io::Error::from(io::ErrorKind::AlreadyExists).into()))
            }
            Name::Replace(old) => {
                // Beside its place first: only what is there for sure may cost another its place.
                let waiting = copy::waiting(&one.to)
                    .map_err(|trouble| Not::Problem(copy_problem(&one.from, &one.to, trouble)))?;
                let new =
                    self.shift(&one.from, &waiting, one.expected, let_go).map_err(|refused| not(&one.to, refused))?;
                self.replace(&waiting, &one.to, old, out, let_go).map_err(|why| {
                    if change::rename(&waiting, &one.from, Some(new)).is_ok() {
                        return why;
                    }
                    let words =
                        format!("{} could not go back, and is called {} now", shown(&one.from), shown(&waiting));
                    Not::Problem(Problem::new(words, false))
                })
            }
        }
    }

    /// Copies a file by `plan`.
    fn far(
        &mut self,
        one: &Wanted,
        plan: &Plan,
        moves: bool,
        meter: &mut Meter,
        out: &mut Passed,
        let_go: LetGo,
    ) -> Result<(PathBuf, Id, Option<Kept>), Not> {
        let not = |trouble| Not::Problem(copy_problem(&one.from, &one.to, trouble));
        let Name::Replace(old) = one.name else {
            let free = matches!(one.name, Name::Free);
            return plan.run(&one.to, free, moves, meter).map(|(to, id)| (to, id, None)).map_err(not);
        };
        let waiting = plan.make(&one.to, moves, meter).map_err(not)?;
        self.replace(&waiting, &one.to, old, out, let_go).inspect_err(|_| {
            // The copy that was made just now.
            let _ = erase(&waiting);
        })
    }

    /// Gives the one at `waiting` the place of the one at `to`, when that is still `old`.
    fn replace(
        &mut self,
        waiting: &Path,
        to: &Path,
        old: Id,
        out: &mut Passed,
        let_go: LetGo,
    ) -> Result<(PathBuf, Id, Option<Kept>), Not> {
        let folder = entry(waiting).is_ok_and(|entry| entry.folder);
        let not = |trouble| Not::Problem(copy_problem(to, to, trouble));
        let Some(room) = self.make_room(waiting, to, old, out, let_go)? else {
            return copy::settle(waiting, to, true, folder).map(|(to, id)| (to, id, None)).map_err(not);
        };
        match copy::settle(waiting, to, false, folder) {
            Ok((to, new)) => Ok((
                to,
                new,
                match room {
                    Room::Binned(kept) => Some(kept),
                    Room::Gone => None,
                    Room::Aside(aside, _) => {
                        if erase(&aside).is_err() {
                            out.remark = Some(format!(
                                "What was replaced is called {} now: it could not be deleted",
                                shown(&aside)
                            ));
                        }
                        None
                    }
                },
            )),
            Err(trouble) => {
                let back = match &room {
                    Room::Binned(kept) => bin::restore(&kept.kept, to, kept.id).map(|(id, _)| self.became(kept.id, id)),
                    Room::Aside(aside, id) => change::rename(aside, to, Some(*id)).map(drop),
                    Room::Gone => Ok(()),
                };
                if back.is_ok() {
                    return Err(not(trouble));
                }
                let at = match &room {
                    Room::Aside(aside, _) => format!("is called {} now", shown(aside)),
                    _ => "is in the Recycle Bin".into(),
                };
                let words = format!("{} could not be replaced, and {at}", shown(to));
                Err(Not::Problem(Problem::new(words, false)))
            }
        }
    }

    /// Takes the one at `to` out of the way, when it is still `old`. None when it stays, and the other one is to get a free
    /// name.
    fn make_room(
        &mut self,
        waiting: &Path,
        to: &Path,
        old: Id,
        out: &mut Passed,
        let_go: LetGo,
    ) -> Result<Option<Room>, Not> {
        let not = |refused| Not::Problem(problem(to, None, refused));
        if change::id(to).map_err(|error| not(error.into()))? != old {
            return Err(not(Refused::Another));
        }
        match self.bin_all(&[to.to_path_buf()], let_go).pop() {
            Some(Fate::Binned(kept)) => {
                let Ok(id) = change::id(&kept) else { return Ok(Some(Room::Gone)) };
                self.became(old, id);
                return Ok(Some(Room::Binned(Kept { path: to.into(), kept, id })));
            }
            Some(Fate::Failed(code)) => return Err(not(io::Error::from_raw_os_error(code).into())),
            Some(Fate::NoBin) | None => {}
        }
        let answer = match out.for_good {
            Some(answer) => answer,
            None => {
                let entries = entry(to).and_then(|here| Ok((here, entry(waiting)?)));
                let (here, mut comes) = entries.map_err(|error| not(error.into()))?;
                comes.name.clone_from(&here.name);
                let clash = Clash { here, comes, moves: false, others: 0, replace: Replace::ForGood };
                let Some(reply) = (self.ask)(clash) else {
                    out.off = true;
                    return Err(Not::Problem(stopped(to)));
                };
                out.for_good = reply.all.then_some(reply.answer);
                reply.answer
            }
        };
        match answer {
            Answer::KeepBoth => Ok(None),
            Answer::Skip => Err(Not::Skipped),
            Answer::Replace => {
                let aside = copy::waiting(to).map_err(|trouble| Not::Problem(copy_problem(to, to, trouble)))?;
                let id = self.shift(to, &aside, Some(old), let_go).map_err(not)?;
                Ok(Some(Room::Aside(aside, id)))
            }
        }
    }

    /// Brings back what was replaced, now that its place is free again. Gives it as it is there.
    fn put_back(&mut self, mut kept: Kept, back: &mut Vec<(PathBuf, Entry)>, words: &mut Vec<String>) -> Option<Kept> {
        match bin::restore(&kept.kept, &kept.path, kept.id) {
            Ok((id, _)) => {
                self.became(kept.id, id);
                kept.id = id;
                back.extend(entry(&kept.path).ok().map(|entry| (kept.path.clone(), entry)));
                Some(kept)
            }
            Err(refused) => {
                let why = from_bin_problem(&kept.path, refused).said().words;
                words.push(format!("What was replaced did not come back: {why}"));
                None
            }
        }
    }

    /// Moves files back to where they were (`back`), or there again.
    pub(super) fn move_again(&mut self, all: Vec<Pair>, back: bool, let_go: LetGo) -> Told {
        let wanted = all.iter().map(|pair| {
            let (from, to) = (pair.from.clone(), pair.to.clone());
            let (from, to) = if back { (to, from) } else { (from, to) };
            Wanted { from, to, expected: Some(pair.id), name: if back { Name::Only } else { pair.name() } }
        });
        let mut passed = self.bring(wanted.collect(), true, let_go);
        let mut problem = passed.problem(self, all.len(), "moved");
        // What can never be moved must not stand in the way of what was done before it.
        let left = passed.left(&all);
        self.again = passed.may_go().then_some(if back { Job::Undo } else { Job::Redo });
        let (mut returned, mut words) = (Vec::new(), Vec::new());
        let mut moved = Vec::new();
        for (i, pair) in passed.moved {
            moved.push(if back {
                let replaced = all[i].replaced.clone();
                let replaced = replaced.and_then(|kept| self.put_back(kept, &mut returned, &mut words));
                Pair { from: pair.to, to: pair.from, id: pair.id, replaced }
            } else {
                pair
            });
        }
        let mut files = passed.files;
        files.extend(returned.into_iter().map(|(to, entry)| Brought { from: None, to, entry }));
        problem = problem.or(words.into_iter().next());
        if !left.is_empty() {
            let left = Done::Moved(left);
            if back { self.put_undo(self.of, left) } else { self.put_redo(self.of, left) }
        }
        if !moved.is_empty() {
            let moved = Done::Moved(moved);
            if back { self.put_redo(self.at, moved) } else { self.put_undo(self.at, moved) }
        }
        if !passed.copied.is_empty() {
            let copied = passed.copied.into_iter().map(|(_, pair)| pair).collect();
            self.put_undo(self.at, Done::Copied(copied));
        }
        Told::Brought { files, problem }
    }

    /// Takes copies away again: into the bin, since something may have been done with them since.
    pub(super) fn uncopy(&mut self, all: Vec<Pair>, let_go: LetGo) -> Told {
        let (mut told, _) = self.recycle(all.iter().map(|pair| (pair.to.clone(), Some(pair.id))).collect(), let_go);
        if let Told::Deleted { gone, no_bin, back, problem } = &mut told {
            let (mut away, left): (Vec<_>, Vec<_>) = all.into_iter().partition(|pair| gone.contains(&pair.to));
            // Those that no bin takes are asked about, and those that are others by now stay.
            let same = |pair: &Pair| !no_bin.contains(&pair.to) && change::id(&pair.to).ok() == Some(pair.id);
            let left: Vec<Pair> = left.into_iter().filter(same).collect();
            let mut words = Vec::new();
            for pair in &mut away {
                pair.replaced = pair.replaced.take().and_then(|kept| self.put_back(kept, back, &mut words));
            }
            *problem = problem.take().or(words.into_iter().next());
            if !left.is_empty() {
                self.put_undo(self.of, Done::Copied(left));
                self.again = Some(Job::Undo);
            }
            if !away.is_empty() {
                self.put_redo(self.at, Done::Copied(away));
            }
        }
        told
    }

    pub(super) fn copy_again(&mut self, all: Vec<Pair>, let_go: LetGo) -> Told {
        let wanted = all.iter().map(|pair| {
            let name = pair.name();
            Wanted { from: pair.from.clone(), to: pair.to.clone(), expected: None, name }
        });
        let mut passed = self.bring(wanted.collect(), false, let_go);
        let problem = passed.problem(self, all.len(), "copied");
        for (i, pair) in &passed.copied {
            // Steps after it may be about the copy that was taken away.
            self.became(all[*i].id, pair.id);
        }
        let left = passed.left(&all);
        self.again = passed.may_go().then_some(Job::Redo);
        if !left.is_empty() {
            self.put_redo(self.of, Done::Copied(left));
        }
        if !passed.copied.is_empty() {
            let copied = passed.copied.into_iter().map(|(_, pair)| pair).collect();
            self.put_undo(self.at, Done::Copied(copied));
        }
        Told::Brought { files: passed.files, problem }
    }
}

impl Pair {
    /// Which files it is about.
    pub(super) fn ids(&mut self) -> impl Iterator<Item = &mut Id> {
        std::iter::once(&mut self.id).chain(self.replaced.as_mut().map(|kept| &mut kept.id))
    }

    /// What to do about the name when it is done again: the same as the first time.
    fn name(&self) -> Name {
        self.replaced.as_ref().map_or(Name::Only, |kept| Name::Replace(kept.id))
    }
}

impl Passed {
    fn passed(&mut self, i: usize, pair: Pair, gone: bool) {
        if let Ok(entry) = entry(&pair.to) {
            self.files.push(Brought { from: gone.then(|| pair.from.clone()), to: pair.to.clone(), entry });
        }
        if gone { &mut self.moved } else { &mut self.copied }.push((i, pair));
    }

    fn problem(&mut self, all: &mut Changer, count: usize, done: &str) -> Option<String> {
        let problems = self.problems.iter().map(|(_, problem)| problem);
        all.say(several(count, problems, done)).or(self.remark.take())
    }

    /// Those of `all` that may still go another time.
    fn left<T: Clone>(&self, all: &[T]) -> Vec<T> {
        let passing = self.problems.iter().filter(|(_, problem)| problem.passing);
        passing.map(|(i, _)| all[*i].clone()).collect()
    }

    /// Whether it makes sense to offer another try, which nobody wants of what was stopped.
    fn may_go(&self) -> bool {
        self.problems.iter().any(|(_, problem)| problem.passing)
            && !self.problems.iter().any(|(_, problem)| problem.stopped)
    }
}

/// Where `path` really is, all links in it followed.
fn real(path: Option<&Path>) -> Option<PathBuf> {
    fs::canonicalize(exact(path?)).ok()
}

/// Why it makes no sense to copy or move `from` to `to`.
fn nowhere(from: &Path, to: &Path, moves: bool) -> Option<String> {
    let into = real(to.parent())?;
    // One that is gone is told so later.
    let data = fs::symlink_metadata(exact(from)).ok()?;
    if moves && real(from.parent()).as_ref() == Some(&into) {
        return Some(format!("{} is in this folder already", shown(from)));
    }
    let inside = data.is_dir() && !data.is_symlink() && into.starts_with(real(Some(from))?);
    inside.then(|| format!("{} cannot go into itself", shown(from)))
}

pub(super) fn stopped(from: &Path) -> Problem {
    Problem { stopped: true, ..Problem::new(format!("{} was stopped on its way", shown(from)), true) }
}

/// Why `from` could not be copied to `to`, for people.
pub(super) fn copy_problem(from: &Path, to: &Path, trouble: Trouble) -> Problem {
    let Trouble { path, error } = trouble;
    let name = shown(&path);
    let into = to.parent().unwrap_or(to);
    let link = error.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD);
    let rights = link || error.raw_os_error() == Some(ERROR_ACCESS_DENIED);
    let (words, passing) = match (error.kind(), error.raw_os_error()) {
        (io::ErrorKind::Interrupted, _) | (_, Some(ERROR_REQUEST_ABORTED)) => return stopped(from),
        (io::ErrorKind::NotFound, _) if fs::metadata(exact(into)).is_err() => {
            (format!("the folder {} is gone", shown(into)), true)
        }
        // What the archive says about it, or what became of that.
        (io::ErrorKind::InvalidData | io::ErrorKind::Unsupported, None) => {
            (format!("{name} cannot be unpacked: {error}"), false)
        }
        (io::ErrorKind::UnexpectedEof, _) => (format!("{name} was changed while it was copied"), true),
        (_, Some(ERROR_FILE_TOO_LARGE)) => (format!("{name} is too large for this drive"), false),
        (_, Some(ERROR_PRIVILEGE_NOT_HELD)) => {
            (format!("{name} is a link that Windows lets only administrators make"), true)
        }
        (io::ErrorKind::PermissionDenied, Some(ERROR_ACCESS_DENIED)) => {
            let readable = match fs::metadata(exact(&path)) {
                Ok(data) if data.is_dir() => fs::read_dir(exact(&path)).is_ok(),
                _ => fs::File::open(exact(&path)).is_ok(),
            };
            let words = match readable {
                true => format!("write into {}{}", shown(into), whose(into)),
                false => format!("read {name}{}", whose(&path)),
            };
            (format!("Windows does not let you {words}"), true)
        }
        _ => return problem(&path, Some(to), error.into()),
    };
    Problem { rights, ..Problem::new(words, passing) }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, brought, changer, deleted, far, never};
    use super::*;
    use crate::change::Job;
    use std::cell::RefCell;

    fn reply(answer: Answer, all: bool) -> Option<Reply> {
        Some(Reply { answer, all })
    }

    /// Two folders with the same names in them, `to` with the old ones.
    fn two(name: &str) -> Folder {
        let folder = Folder::new(name);
        for (at, what) in [("from", "new"), ("to", "old")] {
            fs::create_dir_all(folder.at(at).join("dir")).unwrap();
            fs::write(folder.at(at).join("dir").join(what), what).unwrap();
            for name in ["a", "b"] {
                fs::write(folder.at(at).join(name), what).unwrap();
            }
        }
        folder
    }

    fn job(folder: &Folder, moves: bool) -> Job {
        let paths = ["a", "b", "dir"].map(|name| folder.at("from").join(name)).into();
        let into = folder.at("to");
        if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } }
    }

    /// The names below `at`, with what is in the files.
    fn all(folder: &Folder, at: &str) -> String {
        fn walk(path: &Path, base: &Path, out: &mut Vec<String>) {
            for found in fs::read_dir(path).unwrap() {
                let path = found.unwrap().path();
                match path.is_dir() {
                    true => walk(&path, base, out),
                    false => {
                        let what = fs::read_to_string(&path).unwrap();
                        out.push(format!("{}={what}", path.strip_prefix(base).unwrap().display()));
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&folder.at(at), &folder.at(at), &mut out);
        out.sort();
        out.join(" ")
    }

    const OLD: &str = r"a=old b=old dir\old=old";
    const NEW: &str = r"a=new b=new dir\new=new";

    #[test]
    fn what_is_replaced_comes_back_when_it_is_undone() {
        for (kind, base) in [("near", changer()), ("far", far())] {
            for moves in [false, true] {
                let folder = two(&format!("replace-{kind}-{moves}"));
                let asked = RefCell::new(Vec::new());
                let ask = |clash: Clash| {
                    asked.borrow_mut().push((clash.here.name.clone(), clash.others, clash.replace));
                    reply(Answer::Replace, true)
                };
                let mut all_of = Changer { ask: &ask, board: Default::default(), again: None, ..base };
                let (files, problem) = brought(all_of.run(job(&folder, moves), &never));
                assert_eq!((files.len(), problem), (3, None), "{kind} {moves}");
                assert_eq!(asked.borrow()[..], [("a".into(), 2, Replace::ToBin)], "once for all");
                let left = if moves { "" } else { NEW };
                assert_eq!((all(&folder, "to").as_str(), all(&folder, "from").as_str()), (NEW, left), "{kind} {moves}");
                for _ in 0..2 {
                    all_of.run(Job::Undo, &never);
                    assert_eq!((all(&folder, "to").as_str(), all(&folder, "from").as_str()), (OLD, NEW), "{kind}");
                    let (files, problem) = brought(all_of.run(Job::Redo, &never));
                    assert_eq!((files.len(), problem), (3, None));
                    assert_eq!((all(&folder, "to").as_str(), all(&folder, "from").as_str()), (NEW, left), "{kind}");
                }
                all_of.run(Job::Undo, &never);
                assert_eq!(asked.borrow().len(), 1, "nothing is asked twice");
                assert_eq!(all(&folder, "to"), OLD);
            }
        }
    }

    #[test]
    fn each_name_can_have_an_answer_of_its_own_and_nothing_happens_before_the_last() {
        for moves in [false, true] {
            let folder = two(&format!("each-{moves}"));
            let ask = |clash: Clash| {
                assert_eq!((all(&folder, "to").as_str(), all(&folder, "from").as_str()), (OLD, NEW));
                reply(if clash.here.name == "a" { Answer::KeepBoth } else { Answer::Skip }, false)
            };
            let mut changer = Changer { ask: &ask, ..changer() };
            let (files, problem) = brought(changer.run(job(&folder, moves), &never));
            assert_eq!((files, problem), (vec![(moves, "a (2)".into())], None));
            assert_eq!(all(&folder, "to"), r"a (2)=new a=old b=old dir\old=old");
            let left = RefCell::new(2);
            let ask = |_: Clash| {
                *left.borrow_mut() -= 1;
                if *left.borrow() == 0 { None } else { reply(Answer::Replace, false) }
            };
            let mut changer = Changer { ask: &ask, ..changer };
            let (files, problem) = brought(changer.run(job(&folder, moves), &never));
            assert_eq!((files.len(), problem), (0, None), "given up: none of it is done");
            assert_eq!(all(&folder, "to"), r"a (2)=new a=old b=old dir\old=old");
        }
    }

    #[test]
    fn without_a_bin_replacing_is_asked_about_once_more() {
        for (kind, base) in [("near", changer()), ("far", far())] {
            for (answer, there) in [
                (Some(Answer::Replace), NEW),
                (Some(Answer::Skip), OLD),
                (Some(Answer::KeepBoth), r"a (2)=new a=old b (2)=new b=old dir (2)\new=new dir\old=old"),
                (None, OLD),
            ] {
                let folder = two(&format!("no-bin-{kind}"));
                let ask = |clash: Clash| match clash.replace {
                    Replace::ForGood => answer.and_then(|answer| reply(answer, true)),
                    _ => reply(Answer::Replace, true),
                };
                let bin = |paths: &[PathBuf]| paths.iter().map(|_| Fate::NoBin).collect();
                let mut changer = Changer { ask: &ask, bin, board: Default::default(), again: None, ..base };
                let (_, problem) = brought(changer.run(job(&folder, true), &never));
                assert_eq!(all(&folder, "to"), there, "{kind} {answer:?}");
                let stays = matches!(answer, None | Some(Answer::Skip));
                assert_eq!(all(&folder, "from"), if stays { NEW } else { "" }, "{kind} {answer:?}");
                assert_eq!(problem.is_some(), answer.is_none(), "{problem:?}");
            }
        }
    }

    #[test]
    fn what_changes_while_a_copy_waits_for_its_turn_comes_along() {
        let folder = two("turn");
        fs::create_dir(folder.at("empty")).unwrap();
        for (turn, there) in [(Turn::Later, r"a=new b=new dir\late=late dir\new=new"), (Turn::Stopped, "")] {
            let asked = RefCell::new(0);
            let large = |cost: u64, between: &[&Path]| {
                assert!(cost > 0 && between.len() == 4, "{between:?}");
                *asked.borrow_mut() += 1;
                fs::write(folder.at("from").join("dir").join("late"), "late").unwrap();
                turn
            };
            let paths = ["a", "b", "dir"].map(|name| folder.at("from").join(name)).into();
            let mut changer = Changer { large: &large, ..changer() };
            let (files, problem) = brought(changer.run(Job::Copy { paths, into: folder.at("empty") }, &never));
            assert_eq!((all(&folder, "empty").as_str(), *asked.borrow()), (there, 1));
            assert_eq!(files.is_empty(), problem.is_some());
            assert_eq!(changer.again(), None, "nobody wants again what was stopped");
            changer.run(Job::Undo, &never);
        }
    }

    #[test]
    fn what_was_there_stays_when_the_other_does_not_arrive() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = two("not-arrived");
        let ask = |_: Clash| {
            // By the time of the answer, one is another file and one cannot be read.
            fs::write(folder.at("to").join("x"), "since").unwrap();
            fs::rename(folder.at("to").join("x"), folder.at("to").join("a")).unwrap();
            reply(Answer::Replace, true)
        };
        let open = fs::OpenOptions::new().read(true).share_mode(0).open(folder.at("from").join("b")).unwrap();
        // Asked about the first name only, whose file is told apart after that.
        let mut changer = Changer { ask: &ask, ..far() };
        let (files, problem) = brought(changer.run(job(&folder, true), &never));
        drop(open);
        assert_eq!(files.len(), 1, "{problem:?}");
        assert!(problem.is_some_and(|words| words.starts_with("2 of 3 are not moved. ")));
        assert_eq!(all(&folder, "to"), r"a=since b=old dir\new=new");
        assert_eq!(all(&folder, "from"), "a=new b=new");
        changer.run(Job::Undo, &never);
        assert_eq!(all(&folder, "to"), r"a=since b=old dir\old=old");
    }

    #[test]
    fn a_folder_is_not_replaced_by_what_is_in_it() {
        let folder = Folder::new("inside");
        fs::create_dir_all(folder.at("a")).unwrap();
        fs::write(folder.at("a").join("a"), "x").unwrap();
        for moves in [false, true] {
            let ask = |clash: Clash| {
                assert_eq!(clash.replace, Replace::Never);
                reply(Answer::Replace, true)
            };
            let mut changer = Changer { ask: &ask, ..changer() };
            let (paths, into) = (vec![folder.at("a").join("a")], folder.0.clone());
            changer.run(if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } }, &never);
            assert_eq!(fs::read(folder.at("a").join("a")).unwrap(), b"x");
        }
    }

    #[test]
    fn undoing_a_copy_says_what_came_back() {
        let folder = two("says");
        let ask = |_: Clash| reply(Answer::Replace, true);
        let mut changer = Changer { ask: &ask, ..changer() };
        changer.run(job(&folder, false), &never);
        let told = changer.run(Job::Undo, &never);
        assert!(matches!(&told, Told::Deleted { back, .. } if back.len() == 3));
        assert_eq!(deleted(told), (3, 0, None));
    }
}
