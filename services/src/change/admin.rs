//! One job done as administrator: by this program again, started for just that after Windows has asked the user. The window
//! itself never has these rights (docs/decisions/0021-as-administrator.md).
//!
//! The helper does the job as the window's own threads do, and asks and tells through two pipes what they would. What it has
//! done comes back too, so that it can be undone.

use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use files_windows::admin::{self, End, Helper};
use files_windows::bin::Fate;
use files_windows::change::Id;

use super::board::Last;
use super::wire::{Wire, kinds};
use super::{Board, Changer, Clash, Done, Job, Rename, Reply, Step, Told, Turn};
use crate::flow::Flow;

/// The first argument that makes this program the helper; the name of the pipes follows.
pub const ROLE: &str = "admin-helper";
/// How long the helper may take to begin, once the user has said yes.
const PATIENCE: Duration = Duration::from_secs(20);

/// What the helper says.
enum Up {
    Step(Step),
    Clash(Box<Clash>),
    LetGo(PathBuf),
    /// There is so much to copy, between these.
    Large((u64, Vec<PathBuf>)),
    Over(Box<Over>),
}

/// What the window says.
enum Down {
    /// The first thing: the job, its number, and what it undoes or does again.
    Begin(Box<Begin>),
    Reply(Option<Reply>),
    LetGo(bool),
    Turn(Turn),
    Pause(bool),
    Stop,
}

struct Begin {
    number: u64,
    job: Job,
    last: Option<(u64, Done)>,
}

/// What came of it.
struct Over {
    told: Told,
    again: Option<Job>,
    undo: Vec<(u64, Done)>,
    redo: Vec<(u64, Done)>,
    /// Files that have another number now.
    turned: Vec<(Id, Id)>,
}

kinds! {
    Up { 0 Step(step), 1 Clash(clash), 2 LetGo(below), 3 Large(large), 4 Over(over) }
    Down { 0 Begin(begin), 1 Reply(reply), 2 LetGo(any), 3 Turn(turn), 4 Pause(paused), 5 Stop }
}

impl Wire for Begin {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        self.number.put(out)?;
        self.job.put(out)?;
        self.last.put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        Ok(Self { number: Wire::take(from)?, job: Wire::take(from)?, last: Wire::take(from)? })
    }
}

impl Wire for Over {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        self.told.put(out)?;
        self.again.put(out)?;
        self.undo.put(out)?;
        self.redo.put(out)?;
        self.turned.put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        Ok(Self {
            told: Wire::take(from)?,
            again: Wire::take(from)?,
            undo: Wire::take(from)?,
            redo: Wire::take(from)?,
            turned: Wire::take(from)?,
        })
    }
}

/// At once, and whole, so that two threads can say something.
fn say(out: &Mutex<File>, what: &impl Wire) -> io::Result<()> {
    let mut bytes = Vec::new();
    what.put(&mut bytes)?;
    out.lock().unwrap_or_else(PoisonError::into_inner).write_all(&bytes)
}

/// What a job hears and asks, as `Changer` has it.
pub(crate) struct Talk<'a> {
    pub step: &'a dyn Fn(Step),
    pub ask: &'a dyn Fn(Clash) -> Option<Reply>,
    pub large: &'a dyn Fn(u64, &[&Path]) -> Turn,
    pub let_go: &'a dyn Fn(&Path) -> bool,
    pub flow: &'a Arc<Flow>,
    pub board: &'a Board,
}

/// Has `job`, the one with this number, done as administrator. Gives what came of it, and what may go well when it is tried
/// again.
pub(crate) fn run(number: u64, job: Job, talk: &Talk) -> (Told, Option<Job>) {
    with(number, job, talk, &admin::start)
}

fn with(number: u64, job: Job, talk: &Talk, start: &dyn Fn(&str) -> io::Result<Option<Helper>>) -> (Told, Option<Job>) {
    let board = talk.board;
    let last = match job {
        Job::Undo => board.pop_undo(number),
        Job::Redo => board.pop_redo(number),
        _ => None,
    };
    let last = last.map(|Last { at, done }| (at, done));
    let refused = |problem: String, again: bool| {
        // What is not undone can be undone another time.
        if let Some((at, done)) = last.clone() {
            board.history(|history| match job {
                Job::Undo => history.put_undo(at, done),
                _ => history.put_redo(at, done),
            });
        }
        let again = again.then(|| Job::AsAdmin(Box::new(job.clone())));
        (Told::Refused { job: job.clone(), problem }, again)
    };
    if matches!(job, Job::Undo | Job::Redo) && last.is_none() {
        return refused("There is nothing left to do as administrator".into(), false);
    }
    // The question may stay for long, and others need not wait for the answer.
    board.step_aside(number);
    let (up, down) = match reach(start) {
        Ok(Some(ends)) => ends,
        Ok(None) => return refused("Nothing was changed, since you said no to Windows".into(), true),
        Err(error) => return refused(format!("Windows did not start the part for administrators: {error}"), true),
    };
    let begin = Begin { number, job: job.clone(), last: last.clone() };
    if let Err(error) = say(&down, &Down::Begin(Box::new(begin))) {
        return refused(format!("The part for administrators does not answer: {error}"), true);
    }
    match hear(up, &down, talk) {
        Ok(over) => {
            board.history(|history| {
                for (old, new) in over.turned {
                    history.turn(old, new);
                }
                let does = !matches!(job, Job::Undo | Job::Redo) && !over.undo.is_empty();
                if does || matches!(job, Job::Delete { for_good: true, .. }) {
                    history.clear_redo(number);
                }
                over.undo.into_iter().for_each(|(at, done)| history.put_undo(at, done));
                over.redo.into_iter().for_each(|(at, done)| history.put_redo(at, done));
            });
            (over.told, over.again)
        }
        // Some of it may be done, and nobody can say how much.
        Err(_) => refused("The part for administrators ended before it was done. Look at what is where".into(), false),
    }
}

/// Starts the helper and waits until it is at the pipes: what it says, and where to say something. None when the user said no.
fn reach(start: &dyn Fn(&str) -> io::Result<Option<Helper>>) -> io::Result<Option<(File, Arc<Mutex<File>>)>> {
    let name = admin::name();
    let (up, down) = (End::new(&format!("{name}-up"))?, End::new(&format!("{name}-down"))?);
    let Some(helper) = start(&format!("{ROLE} {name}"))? else { return Ok(None) };
    let begun = Instant::now();
    let over = || helper.is_over() || begun.elapsed() > PATIENCE;
    let up = up.wait_for(helper.id(), &over)?;
    Ok(Some((up, Arc::new(Mutex::new(down.wait_for(helper.id(), &over)?)))))
}

fn hear(up: File, down: &Arc<Mutex<File>>, talk: &Talk) -> io::Result<Over> {
    // Passes on that the user pauses or stops it, until it is over.
    let (flow, says) = (talk.flow.clone(), down.clone());
    std::thread::Builder::new().name("files-admin-say".into()).spawn(move || {
        let (mut paused, mut over) = (false, false);
        while let Some(now) = flow.next((paused, over)) {
            if now.0 != paused {
                let _ = say(&says, &Down::Pause(now.0));
            }
            if now.1 && !over {
                let _ = say(&says, &Down::Stop);
            }
            (paused, over) = now;
        }
    })?;
    let mut up = BufReader::new(up);
    let heard = loop {
        let answer = match Up::take(&mut up) {
            Ok(Up::Over(over)) => break Ok(*over),
            Err(error) => break Err(error),
            Ok(Up::Step(step)) => {
                (talk.step)(step);
                continue;
            }
            Ok(Up::Clash(clash)) => Down::Reply((talk.ask)(*clash)),
            Ok(Up::LetGo(below)) => Down::LetGo((talk.let_go)(&below)),
            Ok(Up::Large((cost, between))) => {
                let between: Vec<&Path> = between.iter().map(PathBuf::as_path).collect();
                Down::Turn((talk.large)(cost, &between))
            }
        };
        if let Err(error) = say(down, &answer) {
            break Err(error);
        }
    };
    talk.flow.close();
    heard
}

/// The helper's whole life: does the one job that it hears through the pipes with this name.
pub(crate) fn help(
    name: &str,
    bin: fn(&[PathBuf]) -> Vec<Fate>,
    rename: Rename,
    diary: Option<PathBuf>,
) -> io::Result<()> {
    let up = Mutex::new(admin::open(&format!("{name}-up"), true)?);
    let mut down = BufReader::new(admin::open(&format!("{name}-down"), false)?);
    let Down::Begin(begin) = Down::take(&mut down)? else { return Err(io::ErrorKind::InvalidData.into()) };
    let Begin { number, job, last } = *begin;
    let flow = Arc::new(Flow::default());
    let (tx, answers) = channel();
    let heard = flow.clone();
    std::thread::Builder::new().name("files-admin-hear".into()).spawn(move || {
        while let Ok(what) = Down::take(&mut down) {
            match what {
                Down::Pause(paused) => heard.pause(paused),
                Down::Stop => heard.stop(),
                answer => drop(tx.send(answer)),
            }
        }
        // The window is gone, and nobody would see what comes of the rest.
        heard.end();
    })?;
    let ask = |what: Up| say(&up, &what).ok().and_then(|()| answers.recv().ok());
    let board = Arc::new(Board::default());
    board.history(|history| {
        history.note();
        match (&job, last) {
            (Job::Undo, Some((at, done))) => history.put_undo(at, done),
            (_, Some((at, done))) => history.put_redo(at, done),
            _ => {}
        }
    });
    let step = |step| drop(say(&up, &Up::Step(step)));
    let stopped = || flow.stopped();
    let clash = |clash| match ask(Up::Clash(Box::new(clash))) {
        Some(Down::Reply(reply)) => reply,
        _ => None,
    };
    let large = |cost, between: &[&Path]| {
        let between = between.iter().map(|path| path.to_path_buf()).collect();
        match ask(Up::Large((cost, between))) {
            Some(Down::Turn(turn)) => turn,
            _ => Turn::Stopped,
        }
    };
    let let_go = |below: &Path| matches!(ask(Up::LetGo(below.into())), Some(Down::LetGo(true)));
    let mut all = Changer::new(bin, rename, &step, &stopped, &clash, &large, board.clone(), number - 1);
    all.admin = true;
    if let Some(folder) = diary {
        all.writes_down(folder);
    }
    let told = all.run(job, &let_go);
    let again = all.again();
    let (undo, redo, turned) = board.history(|history| history.take());
    say(&up, &Up::Over(Box::new(Over { told, again, undo, redo, turned })))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, brought, changer, deleted, never};
    use super::super::{Answer, Replace};
    use super::*;
    use std::cell::Cell;
    use std::fs;

    fn bin(paths: &[PathBuf]) -> Vec<Fate> {
        files_windows::bin::Bin::start().take(paths)
    }

    /// Runs `job` with a helper in this process: a thread that opens the pipes as the other one would.
    fn run(board: &Arc<Board>, number: u64, job: Job, step: &dyn Fn(Step), flow: &Arc<Flow>) -> (Told, Option<Job>) {
        let start = |arguments: &str| {
            let name = arguments.strip_prefix(ROLE).unwrap().trim().to_string();
            std::thread::spawn(move || help(&name, bin, files_windows::change::rename, None));
            Ok(Some(Helper::this()))
        };
        let ask = |clash: Clash| {
            assert_eq!(clash.replace, Replace::ToBin);
            Some(Reply { answer: Answer::Replace, all: true })
        };
        let large = |_, between: &[&Path]| if between.is_empty() { Turn::Stopped } else { Turn::Later };
        let talk = Talk { step, ask: &ask, large: &large, let_go: &never, flow, board };
        with(number, job, &talk, &start)
    }

    #[test]
    fn a_job_done_by_the_helper_is_undone_and_done_again_from_either_side() {
        let folder = Folder::new("admin");
        for (at, what) in [("from", "new"), ("to", "old")] {
            fs::create_dir(folder.at(at)).unwrap();
            fs::write(folder.at(at).join("a"), what).unwrap();
        }
        let read = |at: &str| fs::read_to_string(folder.at(at).join("a")).ok();
        let board = Arc::new(Board::default());
        let flow = Arc::new(Flow::default());
        let steps = Cell::new(0);
        let step = |_| steps.set(steps.get() + 1);
        let copy = Job::Copy { paths: vec![folder.at("from").join("a")], into: folder.at("to") };
        let (told, again) = run(&board, 1, copy, &step, &flow);
        assert_eq!((brought(told), again), ((vec![(false, "a".into())], None), None));
        assert!(steps.get() > 0 && read("to").as_deref() == Some("new"));

        // Undone here, done again there, and undone there.
        let mut here = Changer { board: board.clone(), at: 1, ..changer() };
        assert_eq!(deleted(here.run(Job::Undo, &never)).0, 1);
        assert_eq!(read("to").as_deref(), Some("old"));
        run(&board, 3, Job::Redo, &|_| {}, &Arc::default());
        assert_eq!(read("to").as_deref(), Some("new"));
        let (told, _) = run(&board, 4, Job::Undo, &|_| {}, &Arc::default());
        assert_eq!((deleted(told).0, read("to").as_deref()), (1, Some("old")));
        let (told, _) = run(&board, 5, Job::Undo, &|_| {}, &Arc::default());
        assert!(matches!(told, Told::Refused { .. }), "there was only one step");
    }

    #[test]
    fn a_file_that_has_another_number_after_it_is_known_by_that_here() {
        let folder = Folder::new("admin-id");
        fs::write(folder.at("a"), "x").unwrap();
        let board = Arc::new(Board::default());
        let mut here = Changer { board: board.clone(), ..changer() };
        here.run(Job::Rename { from: folder.at("a"), to: folder.at("b") }, &never);
        here.run(Job::Copy { paths: vec![folder.at("b")], into: folder.0.clone() }, &never);
        here.run(Job::Rename { from: folder.at("b (2)"), to: folder.at("c") }, &never);
        here.run(Job::Undo, &never);
        here.run(Job::Undo, &never);
        // The copy is made again there, and is another file than the one that was called c.
        run(&board, 6, Job::Redo, &|_| {}, &Arc::default());
        here.at = 6;
        assert!(matches!(here.run(Job::Redo, &never), Told::Renamed { .. }));
        assert!(folder.at("c").exists());
    }

    #[test]
    fn saying_no_or_a_helper_that_never_comes_changes_nothing_and_undo_stays_possible() {
        let folder = Folder::new("admin-no");
        fs::write(folder.at("a"), "x").unwrap();
        let board = Arc::new(Board::default());
        let mut here = Changer { board: board.clone(), ..changer() };
        here.run(Job::Rename { from: folder.at("a"), to: folder.at("b") }, &never);
        let flow = Arc::new(Flow::default());
        let ask = |_: Clash| panic!();
        let large = |_, _: &[&Path]| panic!();
        let talk = Talk { step: &|_| {}, ask: &ask, large: &large, let_go: &never, flow: &flow, board: &board };
        let no: &dyn Fn(&str) -> io::Result<Option<Helper>> = &|_| Ok(None);
        let fails: &dyn Fn(&str) -> io::Result<Option<Helper>> = &|_| Err(io::ErrorKind::NotFound.into());
        for start in [no, fails] {
            let (told, again) = with(2, Job::Undo, &talk, start);
            assert!(matches!(told, Told::Refused { .. }));
            assert_eq!(again, Some(Job::AsAdmin(Box::new(Job::Undo))));
            assert!(folder.at("b").exists());
        }
        assert!(matches!(here.run(Job::Undo, &never), Told::Renamed { .. }));
    }

    #[test]
    fn a_stop_from_here_reaches_the_helper() {
        let folder = Folder::new("admin-stop");
        fs::create_dir_all(folder.at("from")).unwrap();
        fs::create_dir(folder.at("to")).unwrap();
        for i in 0..200 {
            fs::write(folder.at("from").join(i.to_string()), vec![1; 100_000]).unwrap();
        }
        let flow = Arc::new(Flow::default());
        let copy = Job::Copy { paths: vec![folder.at("from")], into: folder.at("to") };
        let (told, again) = run(&Arc::default(), 1, copy, &|_| flow.stop(), &flow);
        let (files, problem) = brought(told);
        assert!(files.is_empty() && again.is_none());
        assert_eq!(problem.as_deref(), Some("from was stopped on its way"));
        assert_eq!(fs::read_dir(folder.at("to")).unwrap().count(), 0);
    }
}
