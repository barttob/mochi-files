//! Tests that a move is stopped, or its process killed, at any moment, and nobody loses a file.
//!
//! The usual run goes through each moment once. `MOCHI_TRIES` asks for more: 1000 for the first, 100 for the second. With a folder
//! on another drive in `MOCHI_OTHER` they move to that one.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use super::tests::{Folder, Other, across, in_bin, never, turn};
use super::{Answer, Changer, Job, Reply, Told};

/// Tells the child process which folder is its own.
const CHILD: &str = "MOCHI_TORN";
const CHILD_TO: &str = "MOCHI_TORN_TO";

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

/// Not a test but the process that the next one kills.
#[test]
fn child() {
    let Some(folder) = std::env::var_os(CHILD).map(PathBuf::from) else { return };
    let ask = |_| Some(Reply { answer: Answer::Replace, all: true });
    let to = PathBuf::from(std::env::var_os(CHILD_TO).unwrap());
    let mut all = Changer { ask: &ask, ..across() };
    fs::write(folder.join("begun"), "").unwrap();
    all.run(job(&folder, &to), &never);
    fs::write(folder.join("done"), "").unwrap();
}

#[test]
fn a_move_whose_process_is_killed_at_any_moment_loses_nothing() {
    let _turn = turn();
    let start = |folder: &Folder, to: &Path| {
        put(&new(), &folder.at("from"));
        put(&old(), to);
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", "change::torn::child"]).env(CHILD, &folder.0).env(CHILD_TO, to);
        let child = child.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        wait_for(&folder.at("begun"));
        (child, Instant::now())
    };
    let since = SystemTime::now();
    let whole = |_| {
        let (folder, other) = (Folder::new("whole"), Other::new("whole"));
        let to = other.at("to");
        let (mut child, begun) = start(&folder, &to);
        // The process itself takes long to end after that.
        wait_for(&folder.at("done"));
        let all = begun.elapsed();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(new().iter().all(|file| is_whole(&to, file)));
        all
    };
    // One of them may have been held up.
    let all = (0..3).map(whole).min().unwrap();
    let count = tries().max(12) as u32;
    let mut amid = 0;
    for i in 0..count {
        let (folder, other) = (Folder::new("killed"), Other::new("killed"));
        let to = other.at("to");
        let (mut child, begun) = start(&folder, &to);
        let when = all * i / count;
        while begun.elapsed() < when {
            std::hint::spin_loop();
        }
        let _ = child.kill();
        child.wait().unwrap();
        // Windows may still be ending what the process had asked for.
        std::thread::sleep(Duration::from_millis(20));
        check(&folder.0, &to, &format!("killed after {when:?} of {all:?}"));
        amid += u32::from(!folder.at("done").exists());
    }
    sweep(&std::env::temp_dir(), since);
    sweep(Other::new("sweep").at("").as_path(), since);
    println!("{amid} of {count} were killed amid it");
    assert!(amid > count / 2, "{amid} of {count}: the others had ended");
}

fn wait_for(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "{file:?} never came");
        std::thread::yield_now();
    }
}
