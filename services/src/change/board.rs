//! Several jobs at once: which may go on beside which, and what they did, kept in the order it was asked for.
//!
//! A job waits for all before it that are about the same files, and for nothing else. Those that are over quickly go one
//! after another, at the front. One that has much to copy leaves the front once it knows, and then waits only for others
//! of that kind on the same drives (docs/decisions/0020-several-jobs.md).

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use files_windows::change::Id;

use super::{Done, Job};
use crate::archive;
use crate::flow::Flow;

/// From so many bytes on, files counted as in `copy::Plan::cost`, a copy leaves the front. Less is done in a moment.
const LARGE: u64 = 16 << 20;
/// Steps that can be undone.
const MOST: usize = 100;

/// Something that was done, by the job with the number `at`.
#[derive(Debug)]
pub(super) struct Last {
    pub at: u64,
    pub done: Done,
}

type Steps = Vec<(u64, Done)>;

/// Both in the order of the jobs, whichever was over first.
#[derive(Debug, Default)]
pub(super) struct History {
    undo: Vec<Last>,
    redo: Vec<Last>,
    /// Files that got another number, when somebody else has to know.
    turned: Option<Vec<(Id, Id)>>,
}

fn put(list: &mut Vec<Last>, at: u64, done: Done) {
    let place = list.partition_point(|step| step.at <= at);
    list.insert(place, Last { at, done });
}

impl History {
    pub(super) fn put_undo(&mut self, at: u64, done: Done) {
        put(&mut self.undo, at, done);
        if self.undo.len() > MOST {
            self.undo.remove(0);
        }
    }

    pub(super) fn put_redo(&mut self, at: u64, done: Done) {
        put(&mut self.redo, at, done);
    }

    /// The job `at` did something new, so nothing that was undone before it can be done again.
    pub(super) fn clear_redo(&mut self, at: u64) {
        self.redo.retain(|step| step.at > at);
    }

    /// The file that was `old` is `new`: made again, or numbered anew by its drive. All steps that are about it are now
    /// about that.
    pub(super) fn turn(&mut self, old: Id, new: Id) {
        let all = self.undo.iter_mut().chain(&mut self.redo).flat_map(|step| step.done.ids());
        all.filter(|id| **id == old).for_each(|id| *id = new);
        if let Some(turned) = &mut self.turned {
            turned.push((old, new));
        }
    }

    /// The bin has the file with this number at `kept` from now on.
    pub(super) fn keeps(&mut self, id: Id, kept: &Path) {
        for step in self.undo.iter_mut().chain(&mut self.redo) {
            if let Done::Binned(all) | Done::PutBack(all) = &mut step.done {
                all.iter_mut().filter(|one| one.id == id).for_each(|one| one.kept = kept.into());
            }
        }
    }

    /// Keeps what `turn` is told from now on, for `take`.
    pub(super) fn note(&mut self) {
        self.turned = Some(Vec::new());
    }

    /// All of it, to be put into another one.
    pub(super) fn take(&mut self) -> (Steps, Steps, Vec<(Id, Id)>) {
        let steps = |list: &mut Vec<Last>| list.drain(..).map(|Last { at, done }| (at, done)).collect();
        (steps(&mut self.undo), steps(&mut self.redo), self.turned.take().unwrap_or_default())
    }
}

/// Paths in letters of one size.
type Files = HashSet<OsString>;

/// What a job is about.
#[derive(Debug)]
enum Touch {
    /// Not known yet.
    All,
    /// The last thing done, or undone, whatever that is by then.
    Undo,
    Redo,
    Files(Files),
}

fn files<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Files {
    paths.into_iter().map(|path| path.components().as_path().as_os_str().to_ascii_lowercase()).collect()
}

/// Whether one of them is, or holds, one of the others.
fn overlap(a: &Files, b: &Files) -> bool {
    let within = |a: &Files, b: &Files| {
        a.iter().any(|path| Path::new(path).ancestors().any(|above| b.contains(above.as_os_str())))
    };
    within(a, b) || within(b, a)
}

impl Touch {
    fn of(job: &Job) -> Self {
        let brings = |paths: &[PathBuf], into: &Path| {
            let to: Vec<PathBuf> = paths.iter().filter_map(|path| Some(into.join(path.file_name()?))).collect();
            files(paths.iter().chain(&to).map(PathBuf::as_path))
        };
        Self::Files(match job {
            Job::AsAdmin(job) => return Self::of(job),
            Job::Undo => return Self::Undo,
            Job::Redo => return Self::Redo,
            Job::Finish => return Self::All,
            Job::NewFolder(folder) | Job::NewFile(folder) => files([folder.join("New").as_path()]),
            Job::Rename { from, to } => files([from.as_path(), to]),
            Job::RenameAll(pairs) => files(pairs.iter().flat_map(|(from, to)| [from.as_path(), to])),
            Job::Unpack(paths) => {
                let beside: Vec<PathBuf> = paths.iter().map(|path| path.with_file_name(archive::stem(path))).collect();
                files(paths.iter().chain(&beside).map(PathBuf::as_path))
            }
            Job::Pack { paths, into } => {
                let to = into.join(archive::pack::name(paths, into));
                files(paths.iter().chain([&to]).map(PathBuf::as_path))
            }
            Job::Delete { paths, .. } | Job::PutBack(paths) => files(paths.iter().map(PathBuf::as_path)),
            // Those that are to stay must not go meanwhile either.
            Job::DeleteCopies { paths, all, .. } => {
                files(paths.iter().chain(all.iter().map(|stamp| &stamp.path)).map(PathBuf::as_path))
            }
            Job::Copy { paths, into } | Job::Move { paths, into, .. } => brings(paths, into),
        })
    }

    fn done(done: &Done) -> Files {
        files(done.paths())
    }
}

/// Whether a job with much to copy is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Large {
    No,
    Waits,
    Goes,
}

struct One {
    number: u64,
    touch: Touch,
    large: Large,
    drives: Vec<u32>,
    flow: Arc<Flow>,
}

#[derive(Default)]
struct Now {
    /// The jobs that are not over, in their order.
    ones: Vec<One>,
    /// The one at the front.
    front: Option<u64>,
    history: History,
}

impl Now {
    fn one(&mut self, number: u64) -> Option<&mut One> {
        self.ones.iter_mut().find(|one| one.number == number)
    }

    fn may_start(&self, number: u64) -> bool {
        let Some(me) = self.ones.iter().find(|one| one.number == number) else { return true };
        self.front.is_none()
            && self.ones.iter().take_while(|one| one.number < number).all(|before| !self.in_the_way(before, me))
    }

    fn in_the_way(&self, before: &One, me: &One) -> bool {
        let last = match (&before.touch, &me.touch) {
            (Touch::Files(theirs), Touch::Files(mine)) => return overlap(theirs, mine),
            (Touch::Files(_), Touch::Undo) => self.history.undo.last(),
            (Touch::Files(_), Touch::Redo) => self.history.redo.last(),
            _ => return true,
        };
        let Touch::Files(theirs) = &before.touch else { return true };
        // What was asked for after the last thing done is what is to be undone, once it is done.
        last.is_none_or(|last| before.number > last.at || overlap(theirs, &Touch::done(&last.done)))
    }

    /// Whether nobody before `number` is busy with its drives, or waits for them. One that is paused is not busy.
    fn has_drives(&self, number: u64) -> bool {
        let Some(me) = self.ones.iter().find(|one| one.number == number) else { return true };
        !self.ones.iter().any(|one| {
            let first = one.large == Large::Goes || (one.large == Large::Waits && one.number < number);
            one.number != number
                && first
                && !one.flow.is_paused()
                && one.drives.iter().any(|drive| me.drives.contains(drive))
        })
    }
}

/// What came of asking to copy much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    Now,
    /// After others, during which files may have changed.
    Later,
    Stopped,
}

#[derive(Default)]
pub(crate) struct Board {
    now: Mutex<Now>,
    changed: Condvar,
}

impl Board {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, now: MutexGuard<'a, Now>) -> MutexGuard<'a, Now> {
        self.changed.wait(now).unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn history<T>(&self, with: impl FnOnce(&mut History) -> T) -> T {
        with(&mut self.now().history)
    }

    /// Whether there is something to undo, and something to do again.
    pub(crate) fn steps(&self) -> (bool, bool) {
        self.history(|history| (!history.undo.is_empty(), !history.redo.is_empty()))
    }

    /// The last thing done, which the job `number` undoes.
    pub(super) fn pop_undo(&self, number: u64) -> Option<Last> {
        self.pop(number, |history| history.undo.pop())
    }

    pub(super) fn pop_redo(&self, number: u64) -> Option<Last> {
        self.pop(number, |history| history.redo.pop())
    }

    fn pop(&self, number: u64, last: impl FnOnce(&mut History) -> Option<Last>) -> Option<Last> {
        let mut now = self.now();
        let step = last(&mut now.history)?;
        if let Some(one) = now.one(number) {
            one.touch = Touch::Files(Touch::done(&step.done));
        }
        Some(step)
    }

    /// There is a job with this number, higher than all before.
    pub(crate) fn enter(&self, number: u64, flow: Arc<Flow>) {
        let one = One { number, touch: Touch::All, large: Large::No, drives: Vec::new(), flow };
        self.now().ones.push(one);
    }

    /// Waits until the job `number` can start, and calls `waits` when that is not at once. False when it was stopped
    /// before that.
    pub(crate) fn start(&self, number: u64, job: &Job, waits: &dyn Fn()) -> bool {
        let touch = Touch::of(job);
        let mut now = self.now();
        let Some(one) = now.one(number) else { return true };
        one.touch = touch;
        let flow = one.flow.clone();
        self.changed.notify_all();
        let mut said = false;
        while !now.may_start(number) {
            if flow.is_stopped() {
                return false;
            }
            if !said {
                said = true;
                waits();
            }
            now = self.wait(now);
        }
        now.front = Some(number);
        true
    }

    /// The job `number` leaves the front to others, since it waits for the user.
    pub(super) fn step_aside(&self, number: u64) {
        let mut now = self.now();
        if now.front == Some(number) {
            now.front = None;
            self.changed.notify_all();
        }
    }

    /// The job `number` has files to copy that come to `cost`. When that is much it leaves the front, and waits until
    /// nobody else copies much on `drives`.
    pub(crate) fn large(&self, number: u64, cost: u64, drives: impl FnOnce() -> Vec<u32>, waits: &dyn Fn()) -> Turn {
        if cost < LARGE {
            return Turn::Now;
        }
        let drives = drives();
        let mut now = self.now();
        if now.front == Some(number) {
            now.front = None;
        }
        let Some(one) = now.one(number) else { return Turn::Now };
        (one.drives, one.large) = (drives, Large::Waits);
        let flow = one.flow.clone();
        self.changed.notify_all();
        let mut turn = Turn::Now;
        while !now.has_drives(number) {
            if flow.is_over() {
                return Turn::Stopped;
            }
            if turn == Turn::Now {
                turn = Turn::Later;
                waits();
            }
            now = self.wait(now);
        }
        if let Some(one) = now.one(number) {
            one.large = Large::Goes;
        }
        turn
    }

    /// The job `number` is over.
    pub(crate) fn leave(&self, number: u64) {
        let mut now = self.now();
        now.ones.retain(|one| one.number != number);
        if now.front == Some(number) {
            now.front = None;
        }
        self.changed.notify_all();
    }

    /// A job was paused, stopped or sent on, which others may be waiting for.
    pub(crate) fn look_again(&self) {
        // Those about to wait have the lock until they do, and would miss it otherwise.
        let _now = self.now();
        self.changed.notify_all();
    }

    pub(crate) fn is_going(&self, number: u64) -> bool {
        self.now().one(number).is_some()
    }

    /// Waits until all jobs are over, but no longer than `patience`.
    pub(crate) fn finish(&self, patience: Duration) {
        let end = Instant::now() + patience;
        let mut now = self.now();
        while !now.ones.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            now = self.changed.wait_timeout(now, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::mpsc::{Receiver, channel};

    const SOON: Duration = Duration::from_secs(5);
    const NEVER: Duration = Duration::from_millis(60);

    fn at(path: &str) -> PathBuf {
        Path::new(r"C:\w").join(path)
    }

    fn rename(from: &str, to: &str) -> Job {
        Job::Rename { from: at(from), to: at(to) }
    }

    fn copy(path: &str, into: &str) -> Job {
        Job::Copy { paths: vec![at(path)], into: at(into) }
    }

    /// Something done by the job `number`.
    fn did(board: &Board, number: u64, from: &str, to: &str) {
        let id = files_windows::change::id(&std::env::temp_dir()).unwrap();
        board.history(|history| history.put_undo(number, Done::Renamed { from: at(from), to: at(to), id }));
    }

    fn enter(board: &Board, number: u64) -> Arc<Flow> {
        let flow = Arc::new(Flow::default());
        board.enter(number, flow.clone());
        flow
    }

    /// Starts `job` on a thread; what this gives hears when it could, and whether it was not stopped.
    fn start(board: &Arc<Board>, number: u64, job: Job) -> Receiver<bool> {
        let (tx, started) = channel();
        let board = board.clone();
        std::thread::spawn(move || tx.send(board.start(number, &job, &|| {})));
        started
    }

    /// One that copies much on these drives, and has started to.
    fn large(board: &Board, number: u64, job: Job, drives: &[u32]) -> Arc<Flow> {
        let flow = enter(board, number);
        assert!(board.start(number, &job, &|| {}));
        assert_eq!(board.large(number, LARGE, || drives.to_vec(), &|| {}), Turn::Now);
        flow
    }

    #[test]
    fn beside_a_large_copy_only_what_is_about_its_files_waits() {
        let board = Arc::new(Board::default());
        large(&board, 1, copy("big", "to"), &[1]);
        for (i, job) in [rename("a", "b"), Job::NewFolder(at("to")), copy("small", "to"), rename("bigger", "x")]
            .into_iter()
            .enumerate()
        {
            enter(&board, 2 + i as u64);
            assert_eq!(start(&board, 2 + i as u64, job.clone()).recv_timeout(SOON), Ok(true), "{job:?}");
            board.leave(2 + i as u64);
        }
        let waiting = [
            rename("BIG", "x"),
            rename("to", "x"),
            rename("x", r"to\big"),
            Job::Delete { paths: vec![at(r"big\in it")], for_good: false },
            copy("", "elsewhere"),
        ];
        for (i, job) in waiting.into_iter().enumerate() {
            let number = 10 + i as u64;
            let flow = enter(&board, number);
            let started = start(&board, number, job.clone());
            assert!(started.recv_timeout(NEVER).is_err(), "{job:?}");
            flow.stop();
            board.look_again();
            assert_eq!(started.recv_timeout(SOON), Ok(false), "stopped before it began");
            board.leave(number);
        }
        enter(&board, 20);
        let started = start(&board, 20, rename("big", "x"));
        board.leave(1);
        assert_eq!(started.recv_timeout(SOON), Ok(true));
    }

    #[test]
    fn undo_is_about_what_was_asked_for_last() {
        let board = Arc::new(Board::default());
        did(&board, 1, "a", "b");
        large(&board, 2, copy("big", "to"), &[1]);
        enter(&board, 3);
        let undo = start(&board, 3, Job::Undo);
        assert!(undo.recv_timeout(NEVER).is_err(), "that is the copy, which is not over");
        did(&board, 2, "big", r"to\big");
        board.leave(2);
        assert_eq!(undo.recv_timeout(SOON), Ok(true));
        assert_eq!(board.pop_undo(3).unwrap().at, 2);
        board.leave(3);

        large(&board, 4, copy("big", "to"), &[1]);
        enter(&board, 5);
        assert_eq!(start(&board, 5, rename("c", "d")).recv_timeout(SOON), Ok(true));
        did(&board, 5, "c", "d");
        board.leave(5);
        enter(&board, 6);
        assert_eq!(start(&board, 6, Job::Undo).recv_timeout(SOON), Ok(true), "done since, beside the copy");
        assert_eq!(board.pop_undo(6).unwrap().at, 5);
        board.leave(6);
        // The copy is over after what was asked for later, and is still undone after it.
        did(&board, 7, "e", "f");
        did(&board, 4, "big", r"to\big");
        assert_eq!([8, 8].map(|number| board.pop_undo(number).unwrap().at), [7, 4]);
    }

    #[test]
    fn doing_again_ends_with_something_new_that_was_asked_for_later() {
        let mut history = History::default();
        let id = files_windows::change::id(&std::env::temp_dir()).unwrap();
        let done = || Done::Renamed { from: at("a"), to: at("b"), id };
        history.put_redo(5, done());
        history.clear_redo(4);
        assert_eq!(history.redo.len(), 1, "a copy from before the undoing");
        history.clear_redo(6);
        assert!(history.redo.is_empty());
        (1..=MOST as u64 + 5).for_each(|at| history.put_undo(at, done()));
        assert_eq!((history.undo.len(), history.undo[0].at), (MOST, 6));
    }

    #[test]
    fn large_copies_take_turns_on_a_drive() {
        let board = Arc::new(Board::default());
        let first = large(&board, 1, copy("one", "to"), &[1, 2]);
        large(&board, 2, copy("two", "to"), &[3]);
        let wait = |number: u64, drives: Vec<u32>| {
            let flow = enter(&board, number);
            assert!(board.start(number, &copy(&number.to_string(), "to"), &|| {}));
            let (tx, turn) = channel();
            let board = board.clone();
            std::thread::spawn(move || tx.send(board.large(number, LARGE, || drives, &|| {})));
            (flow, turn)
        };
        let (_, third) = wait(3, vec![2]);
        assert!(third.recv_timeout(NEVER).is_err());
        let (stopped, fourth) = wait(4, vec![2]);
        assert!(fourth.recv_timeout(NEVER).is_err());
        first.pause(true);
        board.look_again();
        assert_eq!(third.recv_timeout(SOON), Ok(Turn::Later), "one that is paused holds nobody up");
        assert!(fourth.recv_timeout(NEVER).is_err(), "after the third");
        stopped.stop();
        board.look_again();
        assert_eq!(fourth.recv_timeout(SOON), Ok(Turn::Stopped));
    }

    #[test]
    fn small_copies_stay_at_the_front_and_the_window_waits_for_all() {
        let board = Arc::new(Board::default());
        enter(&board, 1);
        assert!(board.start(1, &copy("a", "to"), &|| {}));
        assert_eq!(board.large(1, LARGE - 1, || panic!("nobody asks for its drives"), &|| {}), Turn::Now);
        enter(&board, 2);
        let said = Cell::new(false);
        let start = Instant::now();
        board.finish(NEVER);
        assert!(start.elapsed() >= NEVER, "no longer than that");
        let other = board.clone();
        std::thread::spawn(move || {
            std::thread::sleep(NEVER);
            other.leave(1);
        });
        assert!(board.start(2, &rename("x", "y"), &|| said.set(true)) && said.get());
        board.leave(2);
        board.finish(SOON);
        assert!(!board.is_going(2) && start.elapsed() < SOON);
    }
}
