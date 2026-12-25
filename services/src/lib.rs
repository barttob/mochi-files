//! What Mochi Files does off the interface thread. Nothing here touches the window: work is asked for, done on a
//! thread of its own, and its news is sent to the window's thread, which is then woken.
//!
//! Every read gets a thread of its own, which then follows the folder's changes until the next read. A server that is
//! gone can hold one up for a minute; the next folder must not wait for it. `Desk::latest` lets an overtaken read stop
//! early and its answer be dropped.

mod follow;
mod places;
mod read;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use files_core::changes::Change;
use files_core::config::Config;
use files_core::entry::{Entry, Order};
use files_windows::open;
use files_windows::watch::Stop;
use mochi_windows::filewatch::FileWatch;
use mochi_windows::window::Waker;

use follow::{Follow, Told};
pub use places::Place;

/// What the threads tell the window.
#[derive(Debug)]
pub enum News {
    /// The folder asked for as number `asked`: what it holds, in order, or why it cannot be read. Comes again when
    /// so much changed that Windows cannot say what.
    Folder {
        asked: u64,
        entries: Result<Vec<Entry>, String>,
    },
    /// What changed in that folder since.
    Changes {
        asked: u64,
        changes: Vec<Change>,
    },
    Places(Vec<Place>),
    /// files.toml as it is now, or what is wrong with it.
    Settings(Result<Config, String>),
    /// Something the user started did not work.
    Failed(String),
}

/// Where the window asks for work and hears of it.
pub struct Desk {
    waker: Waker,
    tx: Sender<News>,
    news: Receiver<News>,
    latest: Arc<AtomicU64>,
    /// Ends the following of the last folder asked for.
    following: Option<Stop>,
    _settings: Option<FileWatch>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.stop_following();
    }
}

impl Desk {
    /// Reads the places at once, and follows `settings` when there is such a file or its folder.
    pub fn new(waker: Waker, settings: Option<PathBuf>) -> Self {
        let (tx, news) = channel();
        let mut desk = Self { waker, tx, news, latest: Arc::default(), following: None, _settings: None };
        desk.refresh_places();
        desk._settings = settings.and_then(|path| desk.watch(path));
        desk
    }

    /// News that has come, the oldest first. Call it when woken.
    pub fn news(&self) -> impl Iterator<Item = News> + '_ {
        self.news.try_iter()
    }

    /// Whether `asked` is the last folder asked for; an answer to an earlier one is out of date.
    pub fn is_latest(&self, asked: u64) -> bool {
        self.latest.load(Ordering::Relaxed) == asked
    }

    /// Asks for what `folder` holds, and for its changes from then on. The answers have the number returned.
    pub fn read(&mut self, folder: PathBuf, hidden: bool, order: Order) -> u64 {
        let asked = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let latest = self.latest.clone();
        self.stop_following();
        // Without one the folder is read all the same.
        self.following = Stop::new().ok();
        let follow = Follow { folder, hidden, order, stop: self.following.clone() };
        self.work("files-folder", move |tell| {
            let overtaken = || latest.load(Ordering::Relaxed) != asked;
            follow.run(&overtaken, &|told| {
                tell(match told {
                    Told::All(entries) => News::Folder { asked, entries },
                    Told::Changes(changes) => News::Changes { asked, changes },
                });
            });
        });
        asked
    }

    /// Does not wait for the thread, which a server may be holding up.
    fn stop_following(&mut self) {
        if let Some(stop) = self.following.take() {
            stop.set();
        }
    }

    /// Looks again at the user's folders and the drives.
    pub fn refresh_places(&self) {
        self.work("files-places", |tell| tell(News::Places(places::all())));
    }

    /// Opens a file with its program, as a double click in Explorer does.
    pub fn open(&self, path: PathBuf) {
        self.work("files-open", move |tell| {
            if let Err(error) = open::file(&path) {
                tell(News::Failed(format!("Cannot open {}: {}", path.display(), error.message())));
            }
        });
    }

    fn watch(&self, path: PathBuf) -> Option<FileWatch> {
        let (tx, waker, read) = (self.tx.clone(), self.waker, path.clone());
        let tell = move || {
            let text = match std::fs::read_to_string(&read) {
                Ok(text) => text,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(error) => return drop(tx.send(News::Settings(Err(format!("files.toml: {error}"))))),
            };
            let config = Config::parse(text.trim_start_matches('\u{feff}'));
            let config = config.map_err(|error| format!("files.toml line {}: {}", error.line, error.message));
            if tx.send(News::Settings(config)).is_ok() {
                waker.wake();
            }
        };
        tell();
        FileWatch::start(&path, tell).ok()
    }

    fn work(&self, name: &str, job: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
        let (tx, waker) = (self.tx.clone(), self.waker);
        let run = move || {
            job(&|news| {
                // The window may be gone by now; then nobody wants the news.
                if tx.send(news).is_ok() {
                    waker.wake();
                }
            });
        };
        if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(run) {
            let _ = self.tx.send(News::Failed(format!("Windows gives no more threads: {error}")));
            self.waker.wake();
        }
    }
}
