//! One window for all folders: the first one answers on a pipe, and a program started later hands its folder to it
//! instead of showing a window of its own.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use files_windows::{open, stand_in};
use mochi_windows::pipe::{self, PipeServer};
use mochi_windows::toplevel::{self, WindowId};
use mochi_windows::window::Waker;

/// How long the window may take for a folder. One that hangs must not swallow it.
const PATIENCE: Duration = Duration::from_secs(3);
/// The last window may just be closing, and the pipe is free only after that.
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(50);

const OPEN: &str = "open ";
const SHOW: &str = "show ";
const FRONT: &str = "front";
const TAKEN: &str = "taken";

/// How long another program may take to say which file it means in a folder that Windows has opened for it.
const MEANT: Duration = Duration::from_secs(5);

/// What the window is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Only to come to the front.
    Front,
    Folder(PathBuf),
    /// The folder of this file, with that chosen.
    File(PathBuf),
}

/// The sender hears that it was taken.
struct Handed(Wish, Sender<()>);

/// The first window's end of the pipe. Dropping it lets the next one be the first.
pub struct Post {
    /// Before the server, whose thread may be waiting for one of these to be taken.
    handed: Receiver<Handed>,
    window: Arc<OnceLock<(Waker, WindowId)>>,
    _server: PipeServer,
}

pub enum Start {
    /// The window that is there has it.
    Handed,
    First(Post),
    /// There is another, which cannot be reached: it hangs, or runs as administrator.
    Beside,
}

/// The pipe of this Windows session. Windows with a `config` of their own have a pipe of their own.
pub fn name(config: Option<&Path>) -> String {
    let name = pipe::name().replace("MochiShell", "MochiFiles");
    let Some(config) = config.and_then(|config| std::path::absolute(config).ok()) else { return name };
    let mut hash = DefaultHasher::new();
    config.as_os_str().to_ascii_lowercase().hash(&mut hash);
    format!("{name}-{:x}", hash.finish())
}

/// Hands `folder` to the window that answers at `name`, or takes its place when there is none.
pub fn begin(name: &str, folder: Option<&Path>) -> Start {
    let line = match folder {
        // A name that is not valid Unicode does not fit through the pipe as text.
        Some(folder) => folder.to_str().map(|folder| format!("{OPEN}{folder}")),
        None => Some(FRONT.into()),
    };
    let start = Instant::now();
    for _ in 0..TRIES {
        if let Ok(post) = Post::start(name) {
            return Start::First(post);
        }
        let Some(line) = &line else { break };
        // This program was started by the user, so it may pass on the right to come to the front.
        open::let_front();
        if pipe::send_to(name, line, PATIENCE + Duration::from_secs(1)).is_ok_and(|reply| reply == TAKEN) {
            return Start::Handed;
        }
        if start.elapsed() >= PATIENCE {
            break;
        }
        std::thread::sleep(PAUSE);
    }
    Start::Beside
}

/// Waits, on a thread of its own, whether a program means a file in `folder`, and tells the window that answers at `name`.
pub fn listen(name: String, folder: PathBuf) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let Some(file) = stand_in::file_meant(&folder, MEANT) else { return };
        if let Some(file) = folder.join(file).to_str() {
            // The window may be starting just now.
            for _ in 0..TRIES {
                if pipe::send_to(&name, &format!("{SHOW}{file}"), PATIENCE).is_ok_and(|reply| reply == TAKEN) {
                    return;
                }
                std::thread::sleep(PAUSE);
            }
        }
    })
}

/// Has the window for `config` show `path`, chosen in its folder, and starts that window when there is none. May take seconds.
pub fn show(path: &Path, config: Option<&Path>) -> io::Result<()> {
    let name = name(config);
    // A drive is in no folder.
    let line = path.to_str().map(|text| format!("{}{text}", if path.parent().is_some() { SHOW } else { OPEN }));
    let ask = || {
        open::let_front();
        line.as_ref().is_some_and(|line| pipe::send_to(&name, line, PATIENCE).is_ok_and(|reply| reply == TAKEN))
    };
    if ask() {
        return Ok(());
    }
    let mut window = Command::new(std::env::current_exe()?);
    if let Some(config) = config {
        window.arg("--config").arg(config);
    }
    window.arg(path.parent().unwrap_or(path)).spawn()?;
    for _ in 0..TRIES {
        std::thread::sleep(PAUSE);
        if ask() {
            break;
        }
    }
    Ok(())
}

impl Post {
    fn start(name: &str) -> mochi_windows::Result<Self> {
        let (tx, handed) = channel();
        let window = Arc::<OnceLock<(Waker, WindowId)>>::default();
        let there = window.clone();
        let server = PipeServer::start_at(name, move |line| take(&line, &tx, &there).unwrap_or("closing").into())?;
        Ok(Self { handed, window, _server: server })
    }

    /// From now on `waker` is woken for each folder. What came before is there already.
    pub fn serve(&self, waker: Waker, window: WindowId) {
        let _ = self.window.set((waker, window));
        waker.wake();
    }

    /// What was handed over since the last call.
    pub fn handed(&self) -> impl Iterator<Item = Wish> + '_ {
        self.handed.try_iter().map(|Handed(wish, taken)| {
            // The other end may have given up by now.
            let _ = taken.send(());
            wish
        })
    }
}

/// Passes on what the pipe says, on the pipe's thread. None when nobody took it.
fn take(line: &str, tx: &Sender<Handed>, window: &OnceLock<(Waker, WindowId)>) -> Option<&'static str> {
    let path = |path: &str| Some(PathBuf::from(path)).filter(|path| path.is_absolute());
    let wish = if line == FRONT {
        Wish::Front
    } else if let Some(folder) = line.strip_prefix(OPEN) {
        Wish::Folder(path(folder)?)
    } else {
        Wish::File(path(line.strip_prefix(SHOW)?)?)
    };
    let (taken, answer) = channel();
    tx.send(Handed(wish, taken)).ok()?;
    if let Some((waker, _)) = window.get() {
        waker.wake();
    }
    answer.recv_timeout(PATIENCE).ok()?;
    if let Some((_, window)) = window.get() {
        // From here, so that the window hears of it as of any other change.
        toplevel::bring_to_front(*window);
    }
    Some(TAKEN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_gets_what_the_others_were_given() {
        let config = std::env::temp_dir().join(format!("{}.toml", std::process::id()));
        let name = name(Some(&config));
        assert_ne!(name, super::name(None));
        let Start::First(post) = begin(&name, None) else { panic!("nobody else is there") };
        let other = |folder: Option<&'static str>| {
            let name = name.clone();
            std::thread::spawn(move || begin(&name, folder.map(Path::new)))
        };
        for folder in [Some(r"D:\Ordner mit ä und 🍡"), None] {
            let begun = other(folder);
            let handed = post.handed.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(handed.0, folder.map_or(Wish::Front, |folder| Wish::Folder(folder.into())));
            handed.1.send(()).unwrap();
            assert!(matches!(begun.join().unwrap(), Start::Handed));
        }
        // One that comes while the first closes is not lost: it becomes the first.
        let begun = other(Some(r"C:\"));
        std::thread::sleep(Duration::from_millis(100));
        drop(post);
        assert!(matches!(begun.join().unwrap(), Start::First(_)));
    }

    #[test]
    fn only_whole_paths_are_taken() {
        let (tx, handed) = channel();
        for line in ["open folder", "open ", "show a.txt", "close", ""] {
            assert_eq!(take(line, &tx, &OnceLock::new()), None, "{line}");
        }
        assert_eq!(handed.try_iter().count(), 0);
    }
}
