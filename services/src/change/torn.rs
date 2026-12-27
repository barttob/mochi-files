//! Tests that a move is stopped, or its process or that of a merge killed, at any moment, and nobody loses a file.
//!
//! The usual run goes through each moment once. `MOCHI_TRIES` asks for more: 1000 for the first, 100 for the others. With a folder
//! on another drive in `MOCHI_OTHER` they move to that one.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use super::tests::{Folder, Other, across, changer, in_bin, never, turn};
use super::{Answer, Changer, Clash, Job, Reply, Told};

/// Tells the child process which folder is its own.
const CHILD: &str = "MOCHI_TORN";
const CHILD_TO: &str = "MOCHI_TORN_TO";
const CHILD_HOW: &str = "MOCHI_TORN_HOW";

type Files = Vec<(PathBuf, Vec<u8>)>;

fn new() -> Files {
    // Large enough for Windows to stop in the middle. What it has not written yet is 0.
    let large = |with: u8| vec![with; 5 << 20];
    let mut files: Files = vec![
        ("a".into(), large(1)),
        ("b".into(), b"new b".into()),
        (r"dir\large".into(), large(2)),
        (r"dir\in\small".into(), b"new small".into()),
        (r"dir\small".into(), b"new".into()),
    ];
    // So many go to several threads.
    files.extend((0..24u8).map(|i| (format!(r"dir\many\{i}").into(), vec![i + 1; 1000 * usize::from(i) + 1])));
    files
}

/// What has the same names at the place they go to, and is replaced.
fn old() -> Files {
    vec![("a".into(), b"old a".into()), (r"dir\of old".into(), b"old in dir".into())]
}

fn put(files: &Files, at: &Path) {
    for (name, what) in files {
        let path = at.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, what).unwrap();
    }
}

fn is_whole(at: &Path, (name, what): &(PathBuf, Vec<u8>)) -> bool {
    fs::read(at.join(name)).is_ok_and(|found| found == *what)
}

fn job(folder: &Path, to: &Path) -> Job {
    let paths = ["a", "b", "dir"].map(|name| folder.join("from").join(name)).into();
    Job::Move { paths, into: to.into(), cut: None }
}

/// Nothing is lost, and nothing that is not whole has the name of the whole.
fn check(folder: &Path, to: &Path, when: &str) {
    let from = folder.join("from");
    for file in &new() {
        assert!(is_whole(&from, file) || is_whole(to, file), "{:?} is lost: {when}", file.0);
    }
    for file in &old() {
        let mut parts = file.0.components();
        parts.next();
        let below = parts.as_path();
        let there = || {
            let is_kept = |kept: &Path| {
                let path = if below.as_os_str().is_empty() { kept.to_path_buf() } else { kept.join(below) };
                fs::read(path).is_ok_and(|found| found == file.1)
            };
            is_whole(to, file) || in_bin(to).iter().any(|(kept, _)| is_kept(kept))
        };
        if there() {
            continue;
        }
        // One that cannot be read for a moment is not lost, but worth a word.
        println!("{:?} cannot be read, {when}: {:?}", file.0, fs::read(to.join(&file.0)).map(|found| found.len()));
        let start = Instant::now();
        while !there() {
            assert!(start.elapsed() < Duration::from_secs(2), "the old {:?} is lost: {when}", file.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("it can after {:?}", start.elapsed());
    }
    let of_new = |name: &str| new().into_iter().filter(|file| file.0.starts_with(name)).collect::<Vec<_>>();
    for name in ["a", "b", "dir"].into_iter().filter(|name| to.join(name).exists()) {
        let is_old = old().iter().any(|file| file.0.starts_with(name) && is_whole(to, file));
        assert!(is_old || of_new(name).iter().all(|file| is_whole(to, file)), "half of {name} is there: {when}");
    }
}

/// Takes the notes away that a process killed in `Bin::take` left in the user's bin: made since `start`, of nothing.
fn sweep(folder: &Path, start: SystemTime) {
    // Whoever deletes something just now has the file beside its note by then.
    std::thread::sleep(Duration::from_secs(1));
    let until = SystemTime::now() - Duration::from_secs(1);
    for bin in fs::read_dir(folder.ancestors().last().unwrap().join("$Recycle.Bin")).into_iter().flatten().flatten() {
        for note in fs::read_dir(bin.path()).into_iter().flatten().flatten() {
            let name = note.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix("$I") else { continue };
            let ours = note
                .metadata()
                .is_ok_and(|data| data.len() <= 28 && data.created().is_ok_and(|made| made >= start && made < until));
            if ours && !bin.path().join(format!("$R{rest}")).exists() {
                let _ = fs::remove_file(note.path());
            }
        }
    }
}

fn tries() -> usize {
    std::env::var("MOCHI_TRIES").ok().and_then(|tries| tries.parse().ok()).unwrap_or(0)
}

#[test]
fn a_move_that_is_stopped_at_any_moment_loses_nothing_and_can_be_undone() {
    let _turn = turn();
    let mut count = 0;
    loop {
        for after in 0.. {
            let folder = Folder::new("stopped");
            put(&new(), &folder.at("from"));
            let other = Other::new("stopped");
            let to = other.at("to");
            put(&old(), &to);
            let left = Cell::new(after);
            let stopped = || {
                left.set(left.get() - 1);
                left.get() < 0
            };
            let mut all =
                Changer { stopped: &stopped, ask: &|_| Some(Reply { answer: Answer::Replace, all: true }), ..across() };
            let told = all.run(job(&folder.0, &to), &never);
            let Told::Brought { files, problem } = told else { panic!("{told:?}") };
            let when = format!("stopped after {after}");
            check(&folder.0, &to, &when);
            let names = fs::read_dir(&to).unwrap().map(|found| found.unwrap().file_name());
            assert!(names.into_iter().all(|name| ["a", "b", "dir"].iter().any(|own| name == *own)), "{when}");
            left.set(i32::MAX);
            let mut undone = None;
            if !files.is_empty() {
                undone = Some(all.run(Job::Undo, &never));
            }
            let when = format!("{when}: {problem:?}, {undone:?}");
            assert!(new().iter().all(|file| is_whole(&folder.at("from"), file)), "not undone: {when}");
            assert!(old().iter().all(|file| is_whole(&to, file)), "not undone: {when}");
            count += 1;
            if problem.is_none() {
                assert_eq!(files.len(), 3);
                break;
            }
        }
        if count >= tries() {
            break;
        }
    }
    assert!(count > 20, "{count}");
}

/// What is merged: `x` with one of the same name, in which some of the files are too.
fn merging() -> Files {
    let mut files: Files = vec![
        (r"x\a".into(), vec![1; 5 << 20]),
        (r"x\only new".into(), b"only new".into()),
        (r"x\sub\b".into(), b"new b".into()),
        (r"x\fresh\in\c".into(), b"new c".into()),
    ];
    // These are replaced together, and wait beside their places for that.
    files.extend((0..24u8).map(|i| (format!(r"x\many\{i}").into(), vec![i + 1; 1000 + usize::from(i)])));
    files
}

/// Each differs from all others, so that it is known in the bin, where it has another name.
fn merged() -> Files {
    let mut files: Files = vec![
        (r"x\a".into(), b"old a".into()),
        (r"x\only old".into(), b"only old".into()),
        (r"x\sub\b".into(), b"old b".into()),
        (r"x\sub\only old".into(), b"only old in sub".into()),
    ];
    files.extend((0..24u8).map(|i| (format!(r"x\many\{i}").into(), format!("old {i}").into())));
    files
}

/// Every file below `at`, by its path from there.
fn below(at: &Path) -> Files {
    fn walk(folder: &Path, at: &Path, out: &mut Files) {
        for found in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = found.path();
            if path.is_dir() {
                walk(&path, at, out);
            } else if let Ok(what) = fs::read(&path) {
                out.push((path.strip_prefix(at).unwrap().into(), what));
            }
        }
    }
    let mut out = Files::new();
    walk(at, at, &mut out);
    out
}

/// Whether `path` is that of a file that waits beside its place `name`.
fn waits_for(path: &Path, name: &Path) -> bool {
    let start = format!("{}.copying", name.display());
    path.to_str().is_some_and(|path| path.starts_with(&start))
}

/// Every file of both folders is whole somewhere, and none that is not whole has the name of one.
fn check_merge(folder: &Path, to: &Path, when: &str) {
    let lost = || {
        let (from, here) = (below(&folder.join("from")), below(to));
        let is_new = |file: &&(PathBuf, Vec<u8>)| {
            let waits = || here.iter().any(|(path, what)| waits_for(path, &file.0) && *what == file.1);
            from.contains(file) || here.contains(file) || waits()
        };
        let mut lost: Vec<PathBuf> = merging().iter().filter(|file| !is_new(file)).map(|file| file.0.clone()).collect();
        let gone: Files = merged().into_iter().filter(|file| !here.contains(file)).collect();
        if !gone.is_empty() {
            let kept: Vec<Vec<u8>> = in_bin(to).iter().filter_map(|(kept, _)| fs::read(kept).ok()).collect();
            // What nothing replaces has no reason to go.
            let stays = |file: &(PathBuf, Vec<u8>)| !merging().iter().any(|(name, _)| *name == file.0);
            lost.extend(gone.into_iter().filter(|file| stays(file) || !kept.contains(&file.1)).map(|file| file.0));
        }
        lost
    };
    // One that cannot be read for a moment is not lost.
    let start = Instant::now();
    while !lost().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(2), "{:?} are lost: {when}", lost());
        std::thread::sleep(Duration::from_millis(10));
    }
    let (new, old) = (merging(), merged());
    for file in below(to) {
        // Also a folder that is copied has such a name until it is whole.
        let waits = file.0.iter().any(|part| part.to_string_lossy().contains(".copying"));
        assert!(waits || new.contains(&file) || old.contains(&file), "{:?} is not whole: {when}", file.0);
    }
}

/// What the process that is killed does.
struct Torn {
    name: &'static str,
    new: fn() -> Files,
    old: fn() -> Files,
    check: fn(&Path, &Path, &str),
}

const MOVE: Torn = Torn { name: "move", new, old, check };
const MERGE: Torn = Torn { name: "merge", new: merging, old: merged, check: check_merge };
/// The same on one drive, where files only get other paths.
const MERGE_NEAR: Torn = Torn { name: "merge-near", ..MERGE };

/// Not a test but the process that the next ones kill.
#[test]
fn child() {
    let Some(folder) = std::env::var_os(CHILD).map(PathBuf::from) else { return };
    let how = std::env::var(CHILD_HOW).unwrap();
    let ask =
        |clash: Clash| Some(Reply { answer: if clash.merge { Answer::Merge } else { Answer::Replace }, all: true });
    let replace = |_| Some(Reply { answer: Answer::Replace, all: true });
    let to = PathBuf::from(std::env::var_os(CHILD_TO).unwrap());
    let base = if how == MERGE_NEAR.name { changer() } else { across() };
    let (mut all, job) = if how == MOVE.name {
        (Changer { ask: &replace, ..base }, job(&folder, &to))
    } else {
        let paths = vec![folder.join("from").join("x")];
        (Changer { ask: &ask, ..base }, Job::Move { paths, into: to, cut: None })
    };
    all.writes_down(folder.join("diary"));
    fs::write(folder.join("begun"), "").unwrap();
    all.run(job, &never);
    fs::write(folder.join("done"), "").unwrap();
}

/// Kills the process that does it again and again, each time a little later.
fn kill_amid(torn: &Torn) {
    let _turn = turn();
    let name = torn.name;
    // The second folder is there as long as what is in it is needed.
    let places = |kind: &str| {
        let (folder, other) = (Folder::new(&format!("{kind}-{name}")), Other::new(&format!("{kind}-{name}")));
        let to = if name == MERGE_NEAR.name { folder.at("to") } else { other.at("to") };
        (folder, other, to)
    };
    let start = |folder: &Folder, to: &Path| {
        put(&(torn.new)(), &folder.at("from"));
        put(&(torn.old)(), to);
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "change::torn::child"]).env(CHILD, &folder.0).env(CHILD_TO, to).env(CHILD_HOW, name);
        let child = child.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        wait_for(&folder.at("begun"));
        (child, Instant::now())
    };
    let since = SystemTime::now();
    let whole = |_| {
        let (folder, _other, to) = places("whole");
        let (mut child, begun) = start(&folder, &to);
        // The process itself takes long to end after that.
        wait_for(&folder.at("done"));
        let all = begun.elapsed();
        let _ = child.kill();
        child.wait().unwrap();
        assert!((torn.new)().iter().all(|file| is_whole(&to, file)));
        all
    };
    // One of them may have been held up.
    let all = (0..3).map(whole).min().unwrap();
    let count = tries().max(12) as u32;
    let (mut amid, mut waited) = (0, 0);
    for i in 0..count {
        let (folder, _other, to) = places("killed");
        let (mut child, begun) = start(&folder, &to);
        let when = all * i / count;
        while begun.elapsed() < when {
            std::hint::spin_loop();
        }
        let _ = child.kill();
        child.wait().unwrap();
        // Windows may still be ending what the process had asked for.
        std::thread::sleep(Duration::from_millis(20));
        (torn.check)(&folder.0, &to, &format!("{name} killed after {when:?} of {all:?}"));
        amid += u32::from(!folder.at("done").exists());
        let waits = |to: &Path| {
            let all = fs::read_dir(to).unwrap().flatten().map(|found| found.path());
            let folders = [r"x", r"x\sub", r"x\many"].iter().flat_map(|name| fs::read_dir(to.join(name)));
            let all = all.chain(folders.flatten().flatten().map(|found| found.path()));
            all.filter(|path| path.to_string_lossy().contains(".copying")).count()
        };
        let when = format!("{name} killed after {when:?} of {all:?}, and finished");
        let diary = folder.at("diary");
        waited += u32::from(waits(&to) > 0);
        assert_eq!(super::unfinished(&diary), waits(&to), "each that waits is known: {when}");
        let base = if name == MERGE_NEAR.name { changer() } else { across() };
        let mut next = Changer { ask: &|_| panic!("it was answered already"), ..base };
        next.writes_down(diary.clone());
        let told = next.run(Job::Finish, &never);
        assert!(matches!(&told, Told::Brought { problem: None, .. }), "{told:?}: {when}");
        (torn.check)(&folder.0, &to, &when);
        assert_eq!((waits(&to), super::unfinished(&diary)), (0, 0), "{when}");
        let from = folder.at("from");
        assert!((torn.new)().iter().all(|file| is_whole(&from, file) || is_whole(&to, file)), "{when}");
    }
    sweep(&std::env::temp_dir(), since);
    sweep(Other::new("sweep").at("").as_path(), since);
    println!("{name}: {amid} of {count} were killed amid it, {waited} with files beside their places");
    assert!(amid > count / 2, "{amid} of {count}: the others had ended");
}

#[test]
fn a_move_whose_process_is_killed_at_any_moment_loses_nothing() {
    kill_amid(&MOVE);
}

#[test]
fn a_merge_whose_process_is_killed_at_any_moment_loses_nothing() {
    kill_amid(&MERGE);
    kill_amid(&MERGE_NEAR);
}

fn wait_for(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "{file:?} never came");
        std::thread::yield_now();
    }
}
