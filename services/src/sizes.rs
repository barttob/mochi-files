//! Looks through a folder and all below it for how much room each part takes, for the window that shows that as a picture.
//! Nothing is opened, changed or written down.

use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use files_core::weights::{Had, MANY};
use files_windows::change::exact;

use crate::pool::{Pool, THREADS};
use crate::search::FOLDER_ONLINE;

/// How often what was found is told.
const BEAT: Duration = Duration::from_millis(200);
/// Entries between two looks at whether anybody still wants them.
const LOOK_UP: usize = 512;
/// RECALL_ON_DATA_ACCESS: what is in the file is online.
const FILE_ONLINE: u32 = 0x40_0000;

#[derive(Debug)]
pub enum Heard {
    /// Folders, each after the one it is in.
    Found(Vec<Had>),
    /// That was all.
    Done,
}

struct Way {
    number: u32,
    path: PathBuf,
}

struct Walk {
    pool: Pool<Way>,
    /// The next number for a folder.
    next: AtomicU32,
    /// So many files are told apart.
    named: AtomicUsize,
}

/// Dropping it ends the threads.
pub struct Sizes(Arc<Walk>);

impl Drop for Sizes {
    fn drop(&mut self) {
        self.0.pool.end();
    }
}

impl Sizes {
    /// `tell` is called on a thread of its own, until all is found.
    pub fn start(root: PathBuf, tell: impl Fn(Heard) + Send + 'static) -> io::Result<Self> {
        let pool = Pool::new(Way { number: 0, path: root });
        let walk = Arc::new(Walk { pool, next: AtomicU32::new(1), named: AtomicUsize::new(0) });
        let on = walk.clone();
        std::thread::Builder::new().name("files-sizes".into()).spawn(move || on.run(&tell))?;
        Ok(Self(walk))
    }
}

impl Walk {
    fn look(&self, way: &Way) -> (Had, Vec<Way>) {
        let mut had = Had::new(way.number);
        let (mut files, mut below) = (Vec::new(), Vec::new());
        match std::fs::read_dir(exact(&way.path)) {
            Err(_) => had.missed = true,
            Ok(entries) => {
                for (i, entry) in entries.enumerate() {
                    if i % LOOK_UP == 0 && self.pool.is_ended() {
                        break;
                    }
                    // Both come with the name, so no file is opened.
                    let Ok((entry, data)) = entry.and_then(|entry| entry.metadata().map(|data| (entry, data))) else {
                        had.missed = true;
                        continue;
                    };
                    let (name, marks) = (entry.file_name(), data.file_attributes());
                    // A link leads elsewhere, or to a folder that is looked through already.
                    if data.is_dir() {
                        // What is in a folder that is only online would have to be asked for, and takes no room.
                        if marks & FOLDER_ONLINE == 0 {
                            below.push(Way { number: 0, path: way.path.join(&name) });
                            had.folders.push(name.into());
                        }
                    } else if data.is_file() && marks & FILE_ONLINE == 0 {
                        files.push((name.into(), data.len()));
                    } else if data.is_file() {
                        had.online += data.len();
                    }
                }
            }
        }
        had.first = self.next.fetch_add(below.len() as u32, Ordering::Relaxed);
        below.iter_mut().zip(had.first..).for_each(|(way, number)| way.number = number);
        let named = had.take(files, self.named.load(Ordering::Relaxed) >= MANY);
        self.named.fetch_add(named, Ordering::Relaxed);
        (had, below)
    }

    fn work(&self, tell: &Sender<Had>) {
        while let Some(way) = self.pool.next() {
            let (had, below) = self.look(&way);
            // Before anybody can look into those below, so that it is told before them.
            let heard = tell.send(had).is_ok();
            self.pool.done(below);
            if !heard {
                return;
            }
        }
    }

    fn run(&self, tell: &dyn Fn(Heard)) {
        std::thread::scope(|scope| {
            let (tx, had) = channel();
            for _ in 0..THREADS {
                let tx = tx.clone();
                // With fewer threads it only takes longer.
                let thread = std::thread::Builder::new().name("files-sizes-look".into());
                let _ = thread.spawn_scoped(scope, move || self.work(&tx));
            }
            drop(tx);
            let (mut new, mut told) = (Vec::new(), Instant::now());
            loop {
                match had.recv_timeout(BEAT / 4) {
                    Ok(had) => new.push(had),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if !new.is_empty() && told.elapsed() >= BEAT {
                    tell(Heard::Found(std::mem::take(&mut new)));
                    told = Instant::now();
                }
            }
            if !self.pool.is_ended() {
                tell(Heard::Found(new));
                tell(Heard::Done);
            }
        });
    }
}

/// Shows this in the window with folders, chosen in the folder it is in; `config` is that of the window. May take seconds.
pub fn show(path: &Path, config: Option<&Path>) -> Result<(), String> {
    crate::hand::show(path, config).map_err(|error| format!("Cannot open Mochi Files: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::weights::{Tree, What};

    fn weigh(root: &Path) -> Tree {
        let (tell, heard) = channel();
        let _sizes = Sizes::start(root.into(), move |news| drop(tell.send(news))).unwrap();
        let mut tree = Tree::default();
        loop {
            match heard.recv_timeout(Duration::from_secs(60)).unwrap() {
                Heard::Found(all) => all.into_iter().for_each(|had| tree.add(had)),
                Heard::Done => return tree,
            }
        }
    }

    #[test]
    fn adds_up_each_folder_and_follows_no_links() {
        let at = std::env::temp_dir().join(format!("mochi-files-sizes-{}", std::process::id()));
        std::fs::create_dir_all(at.join(r"a\b\zażółć 🍡")).unwrap();
        std::fs::create_dir_all(at.join("c")).unwrap();
        for (path, size) in [("one", 1), (r"a\ten", 10), (r"a\b\zażółć 🍡\hundred", 100), (r"c\none", 0)] {
            std::fs::write(at.join(path), vec![0; size]).unwrap();
        }
        // Leads back up, which would never end.
        let mut link = std::process::Command::new("cmd");
        link.args(["/c", "mklink", "/J"]).arg(at.join(r"a\up")).arg(&at);
        assert!(link.output().unwrap().status.success());
        let tree = weigh(&at);
        let [(what @ What::Folder(a), 110), (What::File(0), 1)] = tree.items(0)[..] else { panic!("{tree:?}") };
        assert_eq!((tree.name(0, what), tree.items(a).len(), tree.missed), ("a".into(), 2, 0));
        assert_eq!(weigh(&at.join("nope")).missed, 1);
        std::fs::remove_dir(at.join(r"a\up")).unwrap();
        std::fs::remove_dir_all(&at).unwrap();
    }

    /// Run with `--release --ignored --nocapture`, and a folder in MOCHI_WEIGH.
    #[test]
    #[ignore]
    fn measure_a_folder() {
        let root = std::env::var_os("MOCHI_WEIGH").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        let start = Instant::now();
        let tree = weigh(&root);
        let (all, took) = (tree.bytes(0), start.elapsed());
        println!("{all} bytes, {} missed, {} at the top, {took:?}", tree.missed, tree.items(0).len());
    }
}
