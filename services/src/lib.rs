//! What Mochi Files does off the interface thread. Nothing here touches the window: work is asked for, done on a
//! thread of its own, and its news is sent to the window's thread, which is then woken.
//!
//! Every read gets a thread of its own, which then follows the folder's changes until the next read. A server that is
//! gone can hold one up for a minute; the next folder must not wait for it. `Pane::latest` lets an overtaken read stop
//! early and its answer be dropped.

mod count;
mod find;
mod follow;
pub mod hand;
pub mod icons;
pub mod keep;
mod places;
mod read;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use files_core::changes::Change;
use files_core::config::Config;
use files_core::entry::{Entry, Order};
use files_core::favourites::Favourites;
use files_windows::open;
use files_windows::watch::Stop;
use mochi_core::events::Picture;
use mochi_windows::filewatch::FileWatch;
use mochi_windows::window::Waker;

pub use count::Count;
pub use find::Found;
use follow::{Follow, Told};
pub use places::{Group, Place};

/// What the threads tell the window.
#[derive(Debug)]
pub enum News {
    /// The folder asked for as number `asked`: what it holds, in order, or why it cannot be read. Comes again when
    /// so much changed that Windows cannot say what.
    Folder {
        asked: u64,
        entries: Result<Vec<Entry>, String>,
    },
    /// Some of what that folder holds, in order; `Folder` follows with everything.
    Part {
        asked: u64,
        entries: Vec<Entry>,
    },
    /// What changed in that folder since.
    Changes {
        asked: u64,
        changes: Vec<Change>,
    },
    /// Where the path typed as `text` leads, or why nowhere.
    Found {
        text: String,
        found: Result<Found, String>,
    },
    /// The folders in the one typed as `text`.
    Folders {
        text: String,
        names: Vec<String>,
    },
    /// The icon of the file `name` in `folder`, as it was when changed at `modified`; None when it has none of its own.
    Icon {
        folder: PathBuf,
        name: OsString,
        modified: i64,
        picture: Option<Picture>,
    },
    /// How much is in the folder `name` in `folder`, so far or in all.
    Counted {
        folder: PathBuf,
        name: OsString,
        count: Count,
        done: bool,
    },
    Places(Vec<Place>),
    /// The favourites as their file has them, which another window may have changed.
    Favourites(Favourites),
    /// files.toml as it is now, or what is wrong with it.
    Settings(Result<Config, String>),
    /// Something the user started did not work.
    Failed(String),
}

/// One of the folders side by side.
#[derive(Default)]
struct Pane {
    /// The number of the last read asked for.
    latest: Arc<AtomicU64>,
    /// Ends the following of that folder.
    following: Option<Stop>,
}

impl Pane {
    /// Does not wait for the thread, which a server may be holding up.
    fn stop(&mut self) {
        if let Some(stop) = self.following.take() {
            stop.set();
        }
    }
}

/// Where the window asks for work and hears of it.
pub struct Desk {
    waker: Waker,
    tx: Sender<News>,
    news: Receiver<News>,
    /// The number of the last read asked for, whichever pane it was for.
    asked: u64,
    panes: [Pane; 2],
    /// The folders in columns beside those, by the number of their read.
    beside: HashMap<u64, Pane>,
    /// The number of the last count asked for.
    count: Arc<AtomicU64>,
    /// To the thread that finds icons, once there were any to find.
    icons: Option<Sender<icons::Wanted>>,
    _settings: Option<FileWatch>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.panes.iter_mut().chain(self.beside.values_mut()).for_each(Pane::stop);
    }
}

impl Desk {
    /// Reads the places at once, and follows `settings` when there is such a file or its folder.
    pub fn new(waker: Waker, settings: Option<PathBuf>) -> Self {
        let (tx, news) = channel();
        let mut desk = Self {
            waker,
            tx,
            news,
            asked: 0,
            panes: Default::default(),
            beside: HashMap::new(),
            count: Arc::default(),
            icons: None,
            _settings: None,
        };
        desk.refresh_places();
        desk._settings = settings.and_then(|path| desk.watch(path));
        desk
    }

    /// News that has come, the oldest first. Call it when woken.
    pub fn news(&self) -> impl Iterator<Item = News> + '_ {
        self.news.try_iter()
    }

    /// The pane whose last folder asked for has the number `asked`; None when that answer is out of date.
    pub fn pane_of(&self, asked: u64) -> Option<usize> {
        self.panes.iter().position(|pane| pane.latest.load(Ordering::Relaxed) == asked)
    }

    /// Asks for what `folder` holds, for the pane 0 or 1, and for its changes from then on. With `parts`, a folder that
    /// takes long comes in parts first. Ends the read before it in that pane.
    pub fn read(&mut self, pane: usize, folder: PathBuf, hidden: bool, order: Order, parts: bool) {
        self.leave(pane);
        let mut now = std::mem::take(&mut self.panes[pane]);
        self.follow(&mut now, folder, hidden, order, parts);
        self.panes[pane] = now;
    }

    /// The same for a folder in a column beside them, as long as `keep_beside` names the number this gives.
    pub fn read_beside(&mut self, folder: PathBuf, hidden: bool, order: Order) -> u64 {
        self.asked += 1;
        let mut pane = Pane::default();
        pane.latest.store(self.asked, Ordering::Relaxed);
        self.follow(&mut pane, folder, hidden, order, true);
        self.beside.insert(self.asked, pane);
        self.asked
    }

    /// Only the folders with these numbers are still in columns.
    pub fn keep_beside(&mut self, asked: &[u64]) {
        self.beside.retain(|number, pane| {
            let keep = asked.contains(number);
            if !keep {
                pane.latest.store(0, Ordering::Relaxed);
                pane.stop();
            }
            keep
        });
    }

    /// Reads `folder` as the last number asked, and follows it for `pane`.
    fn follow(&self, pane: &mut Pane, folder: PathBuf, hidden: bool, order: Order, parts: bool) {
        let asked = self.asked;
        let latest = pane.latest.clone();
        // Without one the folder is read all the same.
        pane.following = Stop::new().ok();
        let follow = Follow { folder, hidden, order, parts, stop: pane.following.clone() };
        self.work("files-folder", move |tell| {
            let overtaken = || latest.load(Ordering::Relaxed) != asked;
            follow.run(&overtaken, &|told| {
                tell(match told {
                    Told::Part(entries) => News::Part { asked, entries },
                    Told::All(entries) => News::Folder { asked, entries },
                    Told::Changes(changes) => News::Changes { asked, changes },
                });
            });
        });
    }

    /// The folder in the pane 0 or 1 is not shown any more.
    pub fn leave(&mut self, pane: usize) {
        self.asked += 1;
        self.panes[pane].latest.store(self.asked, Ordering::Relaxed);
        self.panes[pane].stop();
    }

    /// Asks where the path typed as `text` leads from `here`: `News::Found`.
    pub fn find(&self, text: String, here: PathBuf) {
        self.work("files-find", move |tell| {
            let found = find::find(&text, &here);
            tell(News::Found { text, found });
        });
    }

    /// Asks for the folders in the one typed as `text`: `News::Folders`.
    pub fn folders(&self, text: String, here: PathBuf, hidden: bool) {
        self.work("files-find", move |tell| {
            let names = find::folders(&text, &here, hidden);
            tell(News::Folders { text, names });
        });
    }

    /// Asks for the icons, `side` pixels each way, of the files with these names and dates in `folder`:
    /// `News::Icon` for each. The last ones asked for come first, and those of a folder the pane 0 or 1 has left never.
    pub fn find_icons(&mut self, pane: usize, folder: PathBuf, names: Vec<(OsString, i64)>, side: u32) {
        let orders = self.icons.take().unwrap_or_else(|| {
            let (tx, orders) = channel();
            self.work("files-icons", move |tell| {
                icons::run(&orders, &|folder, name, modified, picture| {
                    tell(News::Icon { folder, name, modified, picture });
                });
            });
            tx
        });
        // Without the thread there are the icons by kind.
        let _ = orders.send(icons::Wanted { pane, folder, names: names.into(), side });
        self.icons = Some(orders);
    }

    /// Asks how much is in each of the folders with these names in `folder`: `News::Counted`, more than once for each.
    /// Ends the count before it.
    pub fn count(&self, folder: PathBuf, names: Vec<OsString>) {
        let asked = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        let latest = self.count.clone();
        self.work("files-count", move |tell| {
            let overtaken = || latest.load(Ordering::Relaxed) != asked;
            for name in names {
                let say = |count, done| {
                    tell(News::Counted { folder: folder.clone(), name: name.clone(), count, done });
                };
                let Some(count) = count::folder(&folder.join(&name), &overtaken, &|count| say(count, false)) else {
                    return;
                };
                say(count, true);
            }
        });
    }

    pub fn stop_counting(&self) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }

    /// Frees a list that is not shown any more; a long one takes too long for the window's thread.
    pub fn discard(&self, entries: Vec<Entry>) {
        const LONG: usize = 2000;
        if entries.len() > LONG {
            self.work("files-discard", move |_| drop(entries));
        }
    }

    /// Looks again at the user's folders and the drives.
    pub fn refresh_places(&self) {
        self.work("files-places", |tell| tell(News::Places(places::all())));
    }

    /// Reads the favourites again: `News::Favourites`, unless `file` cannot be read just now.
    pub fn refresh_favourites(&self, file: PathBuf) {
        self.work("files-places", move |tell| {
            if let Some(favourites) = keep::favourites(&file) {
                tell(News::Favourites(favourites));
            }
        });
    }

    /// Opens a file with its program, as a double click in Explorer does.
    pub fn open(&self, path: PathBuf) {
        self.work("files-open", move |tell| {
            if let Err(error) = open::file(&path) {
                tell(News::Failed(format!("Cannot open {}: {}", path.display(), error.message())));
            }
        });
    }

    /// Starts this program again with `arguments`, for another window.
    pub fn open_window(&self, arguments: Vec<OsString>) {
        self.work("files-open", move |tell| {
            open::let_front();
            let started = std::env::current_exe().and_then(|exe| Command::new(exe).args(arguments).spawn());
            if let Err(error) = started {
                tell(News::Failed(format!("Cannot open another window: {error}")));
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
