//! What Mochi Files does off the interface thread. Nothing here touches the window: work is asked for, done on a
//! thread of its own, and its news is sent to the window's thread, which is then woken.
//!
//! Every read gets a thread of its own, which then follows the folder's changes until the next read. A server that is
//! gone can hold one up for a minute; the next folder must not wait for it. `Pane::latest` lets an overtaken read stop
//! early and its answer be dropped.

mod archive;
mod around;
pub mod benchmark;
pub mod bin;
mod binned;
mod change;
mod copy;
mod count;
mod find;
mod flow;
mod follow;
pub mod hand;
mod helper;
pub mod icons;
pub mod index;
mod inside;
pub mod keep;
mod mochi;
mod pipe;
mod places;
pub mod play;
mod pool;
pub mod preview;
mod read;
mod same;
pub mod search;
pub mod settings;
pub mod shell;
pub mod sizes;

use std::cell::{Cell, OnceCell};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use files_core::arranged::Arranged;
use files_core::changes::Change;
use files_core::config::Config;
use files_core::entry::{Entry, Order, sort};
use files_core::names;
use files_core::rules::{Rule, Rules};
use files_core::search::Query;
use files_fresh::{crash, install, instead, update};
use files_windows::drag::Later;
use files_windows::watch::Stop;
use files_windows::{clip, open};
use mochi_core::events::Picture;
use mochi_windows::elevation;
use mochi_windows::filewatch::FileWatch;
use mochi_windows::window::Waker;

use archive::give::Give;
pub use change::{Answer, BINNED, Brought, CLOSED, Clash, Job, Replace, Reply, Stamp, Told};
use change::{Board, Changer, Talk};
pub use copy::Step;
pub use count::Count;
pub use files_fresh::update::Manifest;
pub use files_windows::clip::Files;
pub use find::Found;
use flow::Flow;
use follow::Follow;
pub use places::{Group, Place};
pub use preview::Seen;
pub use search::Searched;

/// The first argument that makes this program the helper with an administrator's rights; `help_admin` is its whole life.
pub const ADMIN: &str = change::ROLE;

/// `name` is the argument after that.
pub fn help_admin(name: &str) -> std::io::Result<()> {
    change::help(name, bin::take, files_windows::change::rename, diary())
}

/// Where jobs write down what they put beside its place, in case they are cut off.
fn diary() -> Option<PathBuf> {
    files_fresh::state_dir().ok().map(|folder| folder.join("unfinished"))
}

/// How long closing the window waits for a job that is being done, and a job for the window.
const PATIENCE: Duration = Duration::from_secs(2);

/// What the threads tell the window.
#[derive(Debug)]
pub enum News {
    /// The folder asked for as number `asked`: what it holds, in order, or why it cannot be read. Comes again when
    /// so much changed that Windows cannot say what.
    Folder {
        asked: u64,
        entries: Result<Vec<Entry>, String>,
        /// It is an archive, or in one: nothing in it can be changed.
        archived: bool,
        /// How folders with such things in them are shown, if there is a rule for that.
        rule: Option<Rule>,
    },
    /// Some of what that folder holds, in order; `Folder` follows with everything.
    Part {
        asked: u64,
        entries: Vec<Entry>,
        rule: Option<Rule>,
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
    /// Others that this search has found, in order. The first ones come as a `Part`.
    More {
        asked: u64,
        entries: Vec<Entry>,
    },
    /// The search is over.
    Searched {
        asked: u64,
        end: Searched,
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
    /// What is in this file, as it was when changed at `modified`.
    Seen {
        path: PathBuf,
        modified: i64,
        seen: Seen,
    },
    /// There is something new of what is played: see `Desk::film`.
    Film,
    /// What is in each of these folders.
    Beside {
        folders: Vec<PathBuf>,
        names: Vec<Vec<OsString>>,
    },
    /// How much is in the folder `name` in `folder`, so far or in all.
    Counted {
        folder: PathBuf,
        name: OsString,
        count: Count,
        done: bool,
    },
    Places(Vec<Place>),
    /// The sidebar and the bar as their file has them, which another window may have changed.
    Arranged(Arranged),
    /// files.toml as it is now, or what is wrong with it.
    Settings(Result<Config, String>),
    /// What came of the job with this number, and what of it may go well when it is tried again.
    Told(u64, Told, Option<Job>),
    /// This job waits for others.
    Waits(u64),
    /// How far this job is with copying.
    Step(u64, Step),
    /// A name is taken: this job waits for `Desk::reply`.
    Clash(u64, Clash),
    /// These files were put on the clipboard.
    Clipped(Files),
    /// The files on the clipboard, if there are any, when they were asked for to go into the folder `into`.
    Pasted {
        into: PathBuf,
        files: Option<Files>,
    },
    /// This line of Windows' menu for these files in `folder` was chosen, by its name for programs. It is left to the window.
    Menu {
        verb: String,
        folder: PathBuf,
        paths: Vec<PathBuf>,
    },
    /// The programs that Windows has for this file, or none when they cannot be found.
    Programs {
        path: PathBuf,
        all: Vec<shell::Program>,
    },
    /// A folder is to be renamed, for which nothing below it may be watched: call `Desk::let_go` and answer what it gave.
    LetGo {
        below: PathBuf,
        answer: Sender<bool>,
    },
    /// Said once after the start: how many files wait beside their places since a job was cut off, the report of a window that
    /// ended by itself since the last time, and whether this copy can be updated.
    Begun {
        unfinished: usize,
        crash: Option<PathBuf>,
        updates: bool,
    },
    /// Whether folders are opened with this program instead of Explorer; None when that is not to be had in this copy.
    Instead(Option<bool>),
    /// A newer version, or None when there is none.
    Newer(Option<Box<Manifest>>),
    /// Its setup program is there, and is what was signed.
    Fetched(Box<Manifest>, PathBuf),
    /// It runs, and waits for this window to close.
    Launched,
    /// Whether Mochi Shell runs.
    Shell(bool),
    /// Something the user started went well, which shows nowhere.
    Did(String),
    /// Something the user started did not work.
    Failed(String),
}

/// How long unpacking for another program takes before it is told of.
const LATE: Duration = Duration::from_millis(300);
/// The most that others can paste out of an archive: whoever pastes waits for it, and the clipboard with that.
const PASTED: u64 = 256 << 20;

/// Puts files that are in archives on the clipboard. Gives its number with them.
fn clip_archived(
    paths: &[PathBuf],
    later: &(impl Fn(News) + Clone + Send + 'static),
    tell: &dyn Fn(News),
) -> mochi_windows::Result<u32> {
    if archive::give::size(paths).is_none_or(|size| size > PASTED) {
        let done = clip::set_archived(paths);
        if done.is_ok() {
            let words =
                "Copied for Mochi Files. For other programs it is too much to paste: drag it there, or unpack it";
            tell(News::Did(words.into()));
        }
        return done;
    }
    let (give, later) = (Give::new(paths.to_vec()), later.clone());
    let make = move || match give.make(&|_| {}, &|| false) {
        Ok(()) => Some(give.places()),
        Err(problem) => {
            later(News::Failed(problem));
            None
        }
    };
    clip::set_archived_for_all(paths.to_vec(), Box::new(make))
}

/// One of the folders side by side.
#[derive(Default)]
struct Pane {
    /// The number of the last read asked for.
    latest: Arc<AtomicU64>,
    /// Ends the following of that folder.
    following: Option<Stop>,
    folder: PathBuf,
}

/// What the clipboard is wanted for.
enum Clip {
    Put { paths: Vec<PathBuf>, cut: bool },
    Paste(PathBuf),
    Text(OsString),
}

/// A job that is not over.
struct Going {
    flow: Arc<Flow>,
    /// Answers to what it asked.
    replies: Sender<Option<Reply>>,
    begun: Instant,
}

/// The jobs that change files.
#[derive(Default)]
struct Changes {
    board: Arc<Board>,
    going: HashMap<u64, Going>,
    /// The number of the last one.
    last: u64,
}

impl Pane {
    /// Does not wait for the thread, which a server may be holding up.
    fn stop(&mut self) {
        if let Some(stop) = self.following.take() {
            stop.set();
        }
    }
}

/// Takes a job off the board when its thread ends, however it does.
struct Over {
    board: Arc<Board>,
    number: u64,
}

impl Drop for Over {
    fn drop(&mut self) {
        self.board.leave(self.number);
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
    /// To the thread that plays, once something was to be heard, and what it has for the window.
    plays: Option<Sender<Option<play::Wish>>>,
    film: play::Newest,
    /// To the thread that looks into files, once one was to be seen.
    previews: Option<Sender<preview::Wanted>>,
    /// The same for small pictures of what is in files.
    thumbs: Option<Sender<icons::Wanted>>,
    /// The names on the drives, if the user wants that, and what was wanted last.
    index: Arc<index::Index>,
    indexed: Option<bool>,
    changes: Changes,
    /// To the thread that uses the clipboard, once something was copied or pasted.
    clips: Option<Sender<Clip>>,
    _settings: Option<FileWatch>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.panes.iter_mut().chain(self.beside.values_mut()).for_each(Pane::stop);
        // What was asked for just before is still done, unless a server holds it up. Copies are taken away again, and
        // without an answer nothing is done.
        self.changes.going.drain().for_each(|(_, going)| going.flow.end());
        self.changes.board.look_again();
        self.changes.board.finish(PATIENCE);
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
            previews: None,
            plays: None,
            film: Arc::default(),
            thumbs: None,
            index: Arc::default(),
            indexed: None,
            changes: Changes::default(),
            clips: None,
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
    /// takes long comes in parts first. Ends the read before it in that pane. By the `rules` for what is in it, if any are
    /// given, it may come in another order, unless it is the user's own for this folder (true).
    pub fn read(
        &mut self,
        pane: usize,
        folder: PathBuf,
        hidden: bool,
        order: Order,
        parts: bool,
        rules: Option<(Rules, bool)>,
    ) {
        self.leave(pane);
        let mut now = std::mem::take(&mut self.panes[pane]);
        self.follow(&mut now, folder, hidden, order, parts, rules);
        self.panes[pane] = now;
    }

    /// Asks for what `text` finds in `folder` and below, for the pane 0 or 1: `News::Part`, `News::More` as often as there are
    /// more, and `News::Searched`. Ends the read before it in that pane. Changes made meanwhile are not followed.
    pub fn search(&mut self, pane: usize, folder: PathBuf, text: String, hidden: bool, order: Order) {
        self.leave(pane);
        self.panes[pane].folder.clone_from(&folder);
        let (asked, latest, index) = (self.asked, self.panes[pane].latest.clone(), self.index.clone());
        self.work("files-search", move |tell| {
            let overtaken = || latest.load(Ordering::Relaxed) != asked;
            // One that is wrong is never asked for.
            let query = Query::parse(&text).ok();
            if files_core::bin::is(&folder) {
                let Some((entries, end)) = query.map(|query| search::in_bin(&query, order, &overtaken)) else { return };
                tell(News::Part { asked, entries, rule: None });
                tell(News::Searched { asked, end });
                return;
            }
            let archived = query.as_ref().and_then(|query| search::in_archive(&folder, query, hidden, order));
            if let Some((entries, end)) = archived {
                tell(News::Part { asked, entries, rule: None });
                tell(News::Searched { asked, end });
                return;
            }
            // It knows names only.
            let reads = query.as_ref().is_some_and(Query::looks_inside);
            if !reads && let Some((mut entries, end)) = index.find(&folder, &text, hidden, &overtaken) {
                sort(&mut entries, order);
                tell(News::Part { asked, entries, rule: None });
                tell(News::Searched { asked, end });
                return;
            }
            let Some(query) = query.filter(|_| !overtaken()) else { return };
            search::run(&folder, query, hidden, order, &overtaken, &|told| {
                tell(match told {
                    search::Told::First(entries) => News::Part { asked, entries, rule: None },
                    search::Told::More(entries) => News::More { asked, entries },
                    search::Told::Done(end) => News::Searched { asked, end },
                });
            });
        });
    }

    /// Whether there is to be an index of the names on the drives, with its files in `folder`.
    pub fn keep_index(&mut self, wanted: bool, folder: Option<PathBuf>) {
        if self.indexed.replace(wanted) != Some(wanted) {
            let index = self.index.clone();
            self.work("files-index", move |_| index.set(wanted, folder));
        }
    }

    /// The same for a folder in a column beside them, as long as `keep_beside` names the number this gives.
    pub fn read_beside(&mut self, folder: PathBuf, hidden: bool, order: Order) -> u64 {
        self.asked += 1;
        let mut pane = Pane::default();
        pane.latest.store(self.asked, Ordering::Relaxed);
        self.follow(&mut pane, folder, hidden, order, true, None);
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
    fn follow(
        &self,
        pane: &mut Pane,
        folder: PathBuf,
        hidden: bool,
        order: Order,
        parts: bool,
        rules: Option<(Rules, bool)>,
    ) {
        let asked = self.asked;
        let latest = pane.latest.clone();
        // Without one the folder is read all the same.
        pane.following = Stop::new().ok();
        pane.folder.clone_from(&folder);
        if files_core::bin::is(&folder) {
            let stop = pane.following.clone();
            self.work("files-folder", move |tell| {
                let overtaken = || latest.load(Ordering::Relaxed) != asked;
                binned::follow(order, stop.as_ref(), &overtaken, &|entries| {
                    tell(News::Folder { asked, entries: Ok(entries), archived: false, rule: None });
                });
            });
            return;
        }
        let (rules, ordered) = rules.map_or((None, true), |(rules, ordered)| (Some(rules), ordered));
        let (stop, rule) = (pane.following.clone(), OnceCell::new());
        let follow = Follow { folder: folder.clone(), hidden, order, parts, stop, rules, ordered, rule };
        self.work("files-folder", move |tell| {
            let overtaken = || latest.load(Ordering::Relaxed) != asked;
            follow.run(&overtaken, &|told| {
                tell(match told {
                    follow::Told::Part(entries, rule) => News::Part { asked, entries, rule },
                    follow::Told::All(entries, rule) => {
                        News::Folder { asked, entries, archived: archive::is(&folder), rule }
                    }
                    follow::Told::Changes(changes) => News::Changes { asked, changes },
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

    /// Asks for the icons, `side` pixels each way, of the files with these names and dates in `folder`, or for pictures of what is
    /// in them:
    /// `News::Icon` for each. The last ones asked for come first, and those of a folder the pane 0 or 1 has left never.
    pub fn find_icons(&mut self, pane: usize, folder: PathBuf, names: Vec<(OsString, i64)>, side: u32, inside: bool) {
        let (thread, role) = if inside { ("files-thumbs", icons::PICTURES) } else { ("files-icons", icons::ROLE) };
        let known = if inside { self.thumbs.take() } else { self.icons.take() };
        let orders = known.unwrap_or_else(|| {
            let (tx, orders) = channel();
            self.work(thread, move |tell| {
                icons::run(role, &orders, &|folder, name, modified, picture| {
                    tell(News::Icon { folder, name, modified, picture });
                });
            });
            tx
        });
        // Without the thread there are the icons by kind.
        let _ = orders.send(icons::Wanted { pane, folder, names: names.into(), side });
        *(if inside { &mut self.thumbs } else { &mut self.icons }) = Some(orders);
    }

    /// Asks what is in a file, which was changed at `modified`, as a picture of no more than `most` pixels, of this page if it has
    /// any, and of a text the part with these `words`: `News::Seen`, unless another is asked for meanwhile.
    pub fn preview(&mut self, path: PathBuf, modified: i64, page: u32, most: (u32, u32), words: Vec<String>) {
        let orders = self.previews.take().unwrap_or_else(|| {
            let (tx, orders) = channel();
            self.work("files-preview", move |tell| {
                preview::run(&orders, &|preview::Wanted { path, modified, .. }, seen| {
                    tell(News::Seen { path, modified, seen });
                });
            });
            tx
        });
        let _ = orders.send(preview::Wanted { path, modified, page, most, words });
        self.previews = Some(orders);
    }

    /// Plays a film or song, in this way from now on; None for nothing any more. `News::Film` when `film` has something.
    pub fn play(&mut self, wish: Option<play::Wish>) {
        if wish.is_none() && self.plays.is_none() {
            return;
        }
        let orders = self.plays.take().unwrap_or_else(|| {
            let (tx, orders) = channel();
            let newest = self.film.clone();
            self.work("files-play", move |tell| play::run(&orders, &newest, &|| tell(News::Film)));
            tx
        });
        let _ = orders.send(wish);
        self.plays = Some(orders);
    }

    /// The newest of what is played.
    pub fn film(&self) -> Option<play::Film> {
        self.film.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }

    /// Asks what is in each of these folders, hidden or not: `News::Beside`. Nothing of one that cannot be read.
    pub fn look_beside(&self, folders: Vec<PathBuf>) {
        self.work("files-beside", move |tell| {
            let names = |folder: &PathBuf| {
                let found = std::fs::read_dir(files_windows::change::exact(folder)).into_iter().flatten().flatten();
                found.map(|found| found.file_name()).collect()
            };
            let names = folders.iter().map(names).collect();
            tell(News::Beside { folders, names });
        });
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

    /// Has `job` done, after those before it that are about the same files: `News::Told` with the number that this gives.
    pub fn change(&mut self, job: Job) -> u64 {
        self.changes.last += 1;
        let number = self.changes.last;
        let (replies, replied) = channel();
        let (board, flow) = (self.changes.board.clone(), Arc::new(Flow::default()));
        self.changes.going.retain(|number, _| board.is_going(*number));
        self.changes.going.insert(number, Going { flow: flow.clone(), replies, begun: Instant::now() });
        board.enter(number, flow.clone());
        let over = Over { board: board.clone(), number };
        self.work("files-change", move |tell| {
            let _over = over;
            let waits = || tell(News::Waits(number));
            if !board.start(number, &job, &waits) {
                return tell(News::Told(number, Told::Stopped, None));
            }
            let step = |step| tell(News::Step(number, step));
            let stopped = || flow.stopped();
            let ask = |clash| {
                tell(News::Clash(number, clash));
                replied.recv().ok().flatten()
            };
            let large = |cost, between: &[&Path]| {
                // One that cannot be told counts as the same as others of that kind.
                let drives =
                    || between.iter().map(|path| files_windows::change::drive(path).unwrap_or_default()).collect();
                board.large(number, cost, drives, &waits)
            };
            let rename = files_windows::change::rename;
            let let_go = |below: &Path| {
                let (answer, answered) = channel();
                tell(News::LetGo { below: below.into(), answer });
                answered.recv_timeout(PATIENCE).unwrap_or(false)
            };
            let cut = match job.inner() {
                Job::Move { paths, cut, .. } => cut.map(|cut| (cut, paths.clone())),
                _ => None,
            };
            let (told, again) = match job {
                Job::AsAdmin(job) => {
                    let (step, ask, large, let_go) = (&step, &ask, &large, &let_go);
                    change::run_as_admin(number, *job, &Talk { step, ask, large, let_go, flow: &flow, board: &board })
                }
                job => {
                    let before = number - 1;
                    let mut all = Changer::new(bin::take, rename, &step, &stopped, &ask, &large, board.clone(), before);
                    all.is_admin(elevation::current().is_ok_and(|ours| ours.elevated));
                    if let Some(folder) = diary() {
                        all.writes_down(folder);
                    }
                    let told = all.run(job, &let_go);
                    (told, all.again())
                }
            };
            if let (Some((sequence, paths)), Told::Brought { .. }) = (cut, &told)
                && paths.iter().all(|path| {
                    let there = std::fs::symlink_metadata(files_windows::change::exact(path));
                    there.is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                })
            {
                // Another program may hold it; then it only offers files that are gone.
                let _ = clip::forget(sequence);
            }
            tell(News::Told(number, told, again));
        });
        number
    }

    /// How long ago this job was asked for.
    pub fn took(&self, job: u64) -> Duration {
        self.changes.going.get(&job).map_or(Duration::ZERO, |going| going.begun.elapsed())
    }

    /// For after the first frame: `News::Begun`.
    pub fn begun(&self) {
        self.work("files-fresh", |tell| {
            let installed = install::is_installed_copy();
            let unfinished = diary().map_or(0, |folder| change::unfinished(&folder));
            // One thing at a time, and files first: the report is told the next time.
            let crash = if unfinished == 0 { crash::news() } else { None };
            let updates = installed && update::public_key().is_some();
            tell(News::Begun { unfinished, crash, updates });
            if installed {
                update::tidy();
            }
            archive::tidy();
        });
    }

    /// Asks GitHub for a newer version: `News::Newer`. Unless it was `asked` for, no more than once a day, and nothing is
    /// said when there is none.
    pub fn look_for_update(&self, asked: bool) {
        self.work("files-fresh", move |tell| {
            if !asked && !update::due() {
                return;
            }
            update::record_check();
            match update::check() {
                Ok(found) if asked || found.is_some() => tell(News::Newer(found.map(Box::new))),
                Err(problem) if asked => tell(News::Failed(problem)),
                _ => {}
            }
        });
    }

    /// Downloads this version: `News::Fetched`.
    pub fn fetch(&self, new: Box<Manifest>) {
        self.work("files-fresh", move |tell| match update::download(&new) {
            Ok(setup) => tell(News::Fetched(new, setup)),
            Err(problem) => tell(News::Failed(problem)),
        });
    }

    /// Starts its setup program: `News::Launched`.
    pub fn launch(&self, setup: PathBuf) {
        self.work("files-fresh", move |tell| {
            open::let_front();
            tell(update::launch(&setup).map_or_else(News::Failed, |()| News::Launched));
        });
    }

    /// Looks whether folders are opened with this program: `News::Instead`.
    pub fn look_whether_instead(&self) {
        self.work("files-fresh", |tell| tell(News::Instead(instead::here())));
    }

    /// Has folders opened with this program, or as before.
    pub fn open_folders_here(&self, on: bool) {
        self.work("files-fresh", move |tell| {
            let words = if on { "Folders open with Mochi Files now" } else { "Folders open as they did before" };
            tell(instead::turn(on).map_or_else(News::Failed, |()| News::Did(words.into())));
            tell(News::Instead(instead::here()));
        });
    }

    /// Looks whether Mochi Shell runs: `News::Shell`.
    pub fn look_for_shell(&self) {
        self.work("files-mochi", |tell| tell(News::Shell(open::answers(&mochi_windows::pipe::name()))));
    }

    /// Puts files into Mochi Shell's Pocket.
    pub fn pocket(&self, paths: Vec<PathBuf>) {
        self.work("files-mochi", move |tell| {
            let done = mochi::pocket(&mochi_windows::pipe::name(), &paths);
            tell(done.map_or_else(News::Failed, News::Did));
        });
    }

    /// Pins a program or folder to Mochi Shell's Box.
    pub fn pin(&self, path: PathBuf) {
        self.work("files-mochi", move |tell| {
            let done = mochi::pin(&mochi_windows::pipe::name(), &path);
            tell(done.map_or_else(News::Failed, News::Did));
        });
    }

    /// Has Mochi Shell's Blob show `text` for a moment, if it runs.
    pub fn peek(&self, text: String) {
        self.work("files-mochi", move |_| mochi::peek(&mochi_windows::pipe::name(), &text));
    }

    /// The answer to the last `News::Clash` of this job; None when none of it is to be done.
    pub fn reply(&self, job: u64, reply: Option<Reply>) {
        if let Some(going) = self.changes.going.get(&job) {
            let _ = going.replies.send(reply);
        }
    }

    /// Whether something that was done can be undone, and something undone be done again.
    pub fn steps(&self) -> (bool, bool) {
        self.changes.board.steps()
    }

    /// Has this job wait with copying, or go on.
    pub fn pause(&self, job: u64, paused: bool) {
        if let Some(going) = self.changes.going.get(&job) {
            going.flow.pause(paused);
            self.changes.board.look_again();
        }
    }

    /// Ends this job. What is copied whole by then stays.
    pub fn stop(&self, job: u64) {
        if let Some(going) = self.changes.going.get(&job) {
            going.flow.stop();
            self.changes.board.look_again();
        }
    }

    /// Puts files on the clipboard, to be copied or, when `cut`, moved: `News::Clipped`.
    pub fn clip(&mut self, paths: Vec<PathBuf>, cut: bool) {
        self.use_clipboard(Clip::Put { paths, cut });
    }

    /// Puts `text` on the clipboard.
    pub fn clip_text(&mut self, text: OsString) {
        self.use_clipboard(Clip::Text(text));
    }

    /// Asks for the files on the clipboard, for the folder `into`: `News::Pasted`.
    pub fn paste(&mut self, into: PathBuf) {
        self.use_clipboard(Clip::Paste(into));
    }

    /// One after another, so that pasting right after copying gets what was copied.
    fn use_clipboard(&mut self, clip: Clip) {
        let clips = self.clips.take().unwrap_or_else(|| {
            let (tx, orders) = channel();
            let later = self.teller();
            self.work("files-clipboard", move |tell| {
                while let Ok(order) = orders.recv() {
                    let news = match order {
                        Clip::Put { paths, .. } if paths.iter().any(|path| archive::has(path)) => {
                            // They stay where they are, whatever was asked for.
                            let put = clip_archived(&paths, &later, tell);
                            put.map(|sequence| Some(News::Clipped(Files { paths, cut: false, sequence })))
                        }
                        Clip::Put { paths, cut } => {
                            clip::set(&paths, cut).map(|sequence| Some(News::Clipped(Files { paths, cut, sequence })))
                        }
                        Clip::Paste(into) => clip::get().map(|files| Some(News::Pasted { into, files })),
                        Clip::Text(text) => clip::set_text(&text).map(|()| None),
                    };
                    let busy = || News::Failed("Another program is using the clipboard. Try again".into());
                    if let Some(news) = news.unwrap_or_else(|_| Some(busy())) {
                        tell(news);
                    }
                }
            });
            tx
        });
        let _ = clips.send(clip);
        self.clips = Some(clips);
    }

    /// Stops watching all folders in the one at `below`, until they are read again. Whether there were any.
    pub fn let_go(&mut self, below: &Path) -> bool {
        let mut any = false;
        for pane in self.panes.iter_mut().chain(self.beside.values_mut()) {
            let inside =
                names::rebase(&pane.folder, below, Path::new("")).is_some_and(|rest| !rest.as_os_str().is_empty());
            if inside && pane.following.is_some() {
                pane.stop();
                any = true;
            }
        }
        any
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

    /// Reads the sidebar and the bar again: `News::Arranged`, unless `file` cannot be read just now.
    pub fn refresh_arranged(&self, file: PathBuf) {
        self.work("files-places", move |tell| {
            if let Some(arranged) = keep::arranged(&file) {
                tell(News::Arranged(arranged));
            }
        });
    }

    /// Opens a file with its program, as a double click in Explorer does.
    pub fn open(&self, path: PathBuf) {
        self.work("files-open", move |tell| {
            let archived = archive::has(&path);
            if archived && archive::starts(&path) {
                let words = "seldom works out of an archive. Unpack that first, with Ctrl+K and \"unpack\"";
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                return tell(News::Failed(format!("{name} {words}")));
            }
            let file = if archived { archive::take_out(&path, u64::MAX) } else { Ok(path.clone()) };
            let file = match file {
                Ok(file) => file,
                Err(error) => return tell(News::Failed(format!("Cannot open {}: {error}", path.display()))),
            };
            if let Err(error) = open::file(&file) {
                tell(News::Failed(format!("Cannot open {}: {}", path.display(), error.message())));
            }
        });
    }

    /// Opens a terminal in `folder`.
    pub fn open_terminal(&self, folder: PathBuf) {
        self.work("files-open", move |tell| {
            if let Err(error) = open::terminal(&folder) {
                tell(News::Failed(format!("Cannot open a terminal in {}: {error}", folder.display())));
            }
        });
    }

    /// Has these files dragged from the window: `starter` goes on there once they are looked at.
    pub fn drag(&self, starter: files_windows::drag::Starter, paths: Vec<PathBuf>) {
        let later = self.teller();
        self.work("files-drag", move |_| {
            if !paths.iter().any(|path| archive::has(path)) {
                return starter.begin(&paths);
            }
            let give = Give::new(paths);
            let paths = give.places();
            let make = Box::new(move |stop: &AtomicBool| {
                let (begun, last) = (Instant::now(), Cell::new(0));
                let step = |step: Step| {
                    // A long one is told of in tenths, which is enough to hear too.
                    let tenth = step.hundredths / 10;
                    if begun.elapsed() >= LATE && last.replace(tenth) != tenth {
                        later(News::Did(format!("Unpacking for the other program… {}%. Escape stops it", tenth * 10)));
                    }
                };
                match give.make(&step, &|| stop.load(Ordering::Relaxed)) {
                    Ok(()) => {
                        if last.get() > 0 {
                            later(News::Did("Unpacked for the other program".into()));
                        }
                        true
                    }
                    Err(problem) => {
                        later(News::Failed(problem));
                        false
                    }
                }
            });
            starter.begin_later(Later { paths, make });
        });
    }

    /// Shows something of Windows' own for files: `News::Menu` when the window is left to do what was chosen in it.
    pub fn show(&self, question: shell::Question) {
        self.work("files-shell", move |tell| match shell::run(&question) {
            Ok(shell::Answer::Line(verb)) => {
                tell(News::Menu { verb, folder: question.folder, paths: question.paths });
            }
            Ok(_) => {}
            Err(problem) => tell(News::Failed(problem)),
        });
    }

    /// Asks which programs there are for `path`: `News::Programs`.
    pub fn programs(&self, path: PathBuf) {
        self.work("files-shell", move |tell| {
            let question = shell::Question {
                wish: shell::Wish::Programs,
                folder: PathBuf::new(),
                paths: vec![path.clone()],
                at: (0, 0),
                more: false,
                window: 0,
                program: PathBuf::new(),
            };
            let all = match shell::run(&question) {
                Ok(shell::Answer::Programs(all)) => all,
                Ok(_) => Vec::new(),
                Err(problem) => {
                    tell(News::Failed(problem));
                    Vec::new()
                }
            };
            tell(News::Programs { path, all });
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

    /// Tells the window something from another thread, later.
    fn teller(&self) -> impl Fn(News) + Clone + Send + 'static {
        let (tx, waker) = (self.tx.clone(), self.waker);
        move |news| {
            // The window may be gone by then.
            if tx.send(news).is_ok() {
                waker.wake();
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// This is the user's own clipboard, so only when asked for.
    #[test]
    #[ignore = "changes the clipboard"]
    fn another_program_pastes_out_of_an_archive() {
        let at = archive::tests::Folder::new("clip");
        let zip = at.0.join("a.zip");
        archive::tests::make(&zip, &[("dir/zażółć.txt", "from the archive"), ("dir/in/b", "b"), ("c.txt", "c")]);
        std::fs::create_dir(at.0.join("to")).unwrap();
        let paths = vec![zip.join("dir"), zip.join("c.txt")];
        let (tell, told) = channel();
        let later = move |news| drop(tell.send(format!("{news:?}")));
        // Another program, which knows nothing of this one.
        let paste = || {
            let into = at.0.join("to");
            let copy = format!("Copy-Item -Recurse -Force -Destination '{}'", into.display());
            let script = format!("$files = Get-Clipboard -Format FileDropList; if ($files) {{ $files | {copy} }}");
            let done = Command::new("powershell").args(["-NoProfile", "-STA", "-Command", &script]).output().unwrap();
            assert!(done.stderr.is_empty(), "{}", String::from_utf8_lossy(&done.stderr));
            std::fs::read_dir(&into).unwrap().count()
        };
        clip_archived(&paths, &later, &|_| {}).unwrap();
        let ours = clip::get().unwrap().unwrap();
        assert_eq!((&ours.paths, ours.cut), (&paths, false), "here they come from the archive");
        assert_eq!(paste(), 2);
        assert_eq!(std::fs::read(at.0.join(r"to\dir\zażółć.txt")).unwrap(), b"from the archive");
        assert_eq!(std::fs::read(at.0.join(r"to\dir\in\b")).unwrap(), b"b");
        assert_eq!(paste(), 2, "again, as often as somebody wants");
        assert_eq!(clip::get().unwrap().unwrap().paths, paths);

        // Something else on it ends the offer, and the next one works like the first.
        clip::set_text("text".as_ref()).unwrap();
        assert_eq!(clip::get().unwrap(), None);
        clip_archived(&[zip.join("c.txt")], &later, &|_| {}).unwrap();
        archive::tests::make(&zip, &[("other.txt", "it is another archive by now")]);
        let into = at.0.join("to").join("c.txt");
        std::fs::remove_file(&into).unwrap();
        paste();
        assert!(!into.exists() && told.recv_timeout(PATIENCE).unwrap().contains("cannot be unpacked"));
        clip::set_text("".as_ref()).unwrap();
    }
}
