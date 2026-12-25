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
use files_windows::change::{self, Id, Refused, exact};

use crate::read;

/// Steps that can be undone.
const MOST: usize = 100;
/// How often a free name is looked for.
const TRIES: u32 = 10_000;
/// How long a folder is tried again that this program itself held, by watching one below it.
const HELD: Duration = Duration::from_secs(1);

const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const ERROR_NOT_SAME_DEVICE: i32 = 17;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Make a new one in this folder, with a name that is free.
    NewFolder(PathBuf),
    NewFile(PathBuf),
    Rename {
        from: PathBuf,
        to: PathBuf,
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
    /// Nothing was changed.
    Refused {
        job: Job,
        problem: String,
    },
}

/// A job that was done, with what is needed to undo it.
#[derive(Clone, Debug)]
enum Done {
    Made { path: PathBuf, folder: bool, id: Id },
    Renamed { from: PathBuf, to: PathBuf, id: Id },
}

impl Done {
    fn id(&mut self) -> &mut Id {
        match self {
            Self::Made { id, .. } | Self::Renamed { id, .. } => id,
        }
    }
}

#[derive(Default)]
pub(crate) struct Changer {
    /// The last is the last one done, or undone.
    undo: Vec<Done>,
    redo: Vec<Done>,
}

/// What went wrong with which file, and whether it may go well another time.
struct Problem {
    words: String,
    passing: bool,
}

impl Changer {
    /// Does `job`. `let_go` has the window stop watching what is below a folder, and says whether it did.
    pub(crate) fn run(&mut self, job: Job, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let done = match &job {
            Job::NewFolder(folder) => self.new_one(folder, true),
            Job::NewFile(folder) => self.new_one(folder, false),
            Job::Rename { from, to } => self.name(from, to, let_go),
            Job::Undo => self.undo(let_go),
            Job::Redo => self.redo(let_go),
        };
        done.unwrap_or_else(|problem| Told::Refused { job, problem: problem.words })
    }

    /// The file that was `old` is `new`: made again, or numbered anew by its drive. All steps that are about it are now
    /// about that.
    fn became(&mut self, old: Id, new: Id) {
        for done in self.undo.iter_mut().chain(&mut self.redo) {
            if *done.id() == old {
                *done.id() = new;
            }
        }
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
        let (told, id) = rename(from, to, None, let_go)?;
        if let Ok(before) = before {
            self.became(before, id);
        }
        self.did(Done::Renamed { from: from.into(), to: to.into(), id });
        Ok(told)
    }

    fn undo(&mut self, let_go: &dyn Fn(&Path) -> bool) -> Result<Told, Problem> {
        let nothing = || Problem { words: "There is nothing to undo".into(), passing: false };
        let mut done = self.undo.pop().ok_or_else(nothing)?;
        let before = *done.id();
        let undone = match &done {
            Done::Made { path, folder, id } => change::remove_empty(path, *id, *folder)
                .map(|()| (Told::Removed(path.clone()), done.clone()))
                .map_err(|refused| problem(path, None, refused)),
            Done::Renamed { from, to, id } => rename(to, from, Some(*id), let_go)
                .map(|(told, id)| (told, Done::Renamed { from: from.clone(), to: to.clone(), id })),
        };
        match undone {
            Ok((told, mut done)) => {
                self.became(before, *done.id());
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
        let mut done = self.redo.pop().ok_or_else(nothing)?;
        let before = *done.id();
        let again = match &done {
            Done::Made { path, folder, .. } => make(path, *folder)
                .and_then(|()| Ok((entry(path)?, change::id(path)?)))
                .map(|(entry, id)| {
                    let told = Told::Made { path: path.clone(), entry, fresh: false };
                    (told, Done::Made { path: path.clone(), folder: *folder, id })
                })
                .map_err(|error| problem(path, Some(path), error.into())),
            Done::Renamed { from, to, id } => rename(from, to, Some(*id), let_go)
                .map(|(told, id)| (told, Done::Renamed { from: from.clone(), to: to.clone(), id })),
        };
        match again {
            Ok((told, mut done)) => {
                self.became(before, *done.id());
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

/// Makes a new, empty one. Never over one that is there.
fn make(path: &Path, folder: bool) -> io::Result<()> {
    if folder { fs::create_dir(exact(path)) } else { File::create_new(exact(path)).map(drop) }
}

fn rename(from: &Path, to: &Path, expected: Option<Id>, let_go: &dyn Fn(&Path) -> bool) -> Result<(Told, Id), Problem> {
    let mut done = change::rename(from, to, expected);
    if denied(&done) && entry(from).is_ok_and(|entry| entry.folder) && let_go(from) {
        // Windows refuses while a folder below is watched, and the watch takes a moment to end.
        let start = Instant::now();
        while denied(&done) && start.elapsed() < HELD {
            std::thread::sleep(Duration::from_millis(10));
            done = change::rename(from, to, expected);
        }
    }
    let id = done.map_err(|refused| problem(from, Some(to), refused))?;
    let entry = entry(to).map_err(|error| problem(to, None, error.into()))?;
    Ok((Told::Renamed { from: from.into(), to: to.into(), entry }, id))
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

/// Why `path` could not be changed, or get the name of `to`, for people.
fn problem(path: &Path, to: Option<&Path>, refused: Refused) -> Problem {
    let name = |path: &Path| {
        let name = path.file_name().unwrap_or(OsStr::new(path));
        name.to_string_lossy().into_owned()
    };
    let (path, to) = (name(path), to.map(name));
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
            let found = fs::read_dir(&self.0).unwrap().map(|found| found.unwrap().file_name().into_string().unwrap());
            let mut names: Vec<_> = found.collect();
            names.sort();
            names.join(", ")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn never(_: &Path) -> bool {
        false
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
        let mut all = Changer::default();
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
        let mut all = Changer::default();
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
        let mut all = Changer::default();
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
        let mut all = Changer::default();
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
