//! What the window shows and what keys, clicks and news do to it. Pure: anything to be done outside comes back as an
//! `Ask`.

mod actions;
mod bar;
mod binned;
mod change;
mod choosing;
mod clash;
mod clip;
mod drag;
mod going;
mod heads;
mod many;
mod near;
mod panes;
mod places;
pub mod play;
mod preview;
mod programs;
mod question;
mod ruled;
mod same;
mod search;
mod tabs;

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use files_core::bin;
use files_core::changes::{Change, Mark, apply, merge};
use files_core::config::Config;
use files_core::entry::{Column, Counted, Entry, Order, sort, starting_with};
use files_core::history::{History, Step};
use files_core::names;
use files_core::rules::Rule;
use files_core::search::Query;
use files_core::typed;
use files_core::views::{Kind, View, Views};
use files_services::shell::Wish;
use files_services::{Count, Found, Job, Manifest, Place, Reply};
use mochi_core::events::Picture;
use mochi_ui::edit::{self, Clipboard, Editor, Modifiers};

pub(crate) use actions::command_words;
pub use actions::{Action, At, Menu};
pub use bar::{Hand, Tool};
pub use choosing::Choosing;
pub use clash::Taken;
pub use drag::{Drag, Wants};
pub use going::Going;
pub use many::{Many, Part};
pub use places::{Carry, Line, Of};
pub use preview::{ASIDE_LEAST, Preview};
pub use programs::Programs;
pub use question::Question;
pub use search::Search;
pub use tabs::{Shown, Tabs};

/// Letters typed closer together than this look for one name.
const TYPING: Duration = Duration::from_millis(900);
/// How far the pointer moves with the button down before it drags a frame, DIPs. As in Mochi Tune.
const DRAG: f32 = 4.0;
/// How quickly a glide gets where it goes: the seconds after which about a third of the way is left.
const GLIDE: f64 = 0.05;
/// The most folders offered to go on a typed path with.
const OFFERS: usize = 6;
/// Icons kept for the folder shown, in rows and in a grid, where they are larger.
const ICONS: usize = 2000;
const TILE_ICONS: usize = 300;
/// Pictures of files take more: bytes kept beside those in sight.
const THUMBNAILS: usize = 4 << 20;
/// So many files that were found are sorted at once.
const SORTS: usize = 5000;
/// How wide a tile of the grid is at least, and how high, DIPs.
pub const TILE: (f32, f32) = (124.0, 156.0);

mod vk {
    pub const BACKSPACE: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const SHIFT: u16 = 0x10;
    pub const CONTROL: u16 = 0x11;
    pub const ALT: u16 = 0x12;
    pub const ESCAPE: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const DELETE: u16 = 0x2E;
    pub const TWO: u16 = 0x32;
    pub const THREE: u16 = 0x33;
    pub const SIX: u16 = 0x36;
    pub const A: u16 = 0x41;
    pub const B: u16 = 0x42;
    pub const C: u16 = 0x43;
    pub const D: u16 = 0x44;
    pub const F: u16 = 0x46;
    pub const H: u16 = 0x48;
    pub const I: u16 = 0x49;
    pub const J: u16 = 0x4A;
    pub const K: u16 = 0x4B;
    pub const L: u16 = 0x4C;
    pub const N: u16 = 0x4E;
    pub const P: u16 = 0x50;
    pub const R: u16 = 0x52;
    pub const S: u16 = 0x53;
    pub const T: u16 = 0x54;
    pub const W: u16 = 0x57;
    pub const Y: u16 = 0x59;
    pub const V: u16 = 0x56;
    pub const X: u16 = 0x58;
    pub const Z: u16 = 0x5A;
    /// The one with a full stop on it.
    pub const COMMA: u16 = 0xBC;
    pub const PERIOD: u16 = 0xBE;
    /// The key beside the right Ctrl that opens menus.
    pub const MENU: u16 = 0x5D;
    pub const F1: u16 = 0x70;
    pub const F2: u16 = 0x71;
    pub const F5: u16 = 0x74;
    pub const F6: u16 = 0x75;
    pub const F10: u16 = 0x79;
    pub const F24: u16 = 0x87;
}

/// Which part the keyboard moves in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    List,
    Places,
}

/// Something in the window that takes clicks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Step(Step),
    /// A part of the path, with the folder it stands for.
    Crumb(PathBuf),
    Column(Column),
    /// The left edge of a column, which makes it wider.
    Edge(Column),
    /// The panel in which columns are chosen, and a line in it by its index: the columns, then the usual ones.
    Picker,
    Pick(usize),
    /// The menu of a place or a button, and a line in it by its index.
    Menu,
    Line(usize),
    /// The list of actions, and one in it.
    Actions,
    Act(Action),
    /// The programs to open a file with, and a line in that by its index.
    Programs,
    Program(usize),
    /// What is in a file, over the list, and what can be pressed there.
    Preview,
    PreviewOpen,
    PreviewClose,
    /// The next page of it, or the one before.
    PreviewPage(bool),
    /// Its edge when it is beside the list.
    PreviewEdge,
    /// Plays what is shown, or lets it wait, and how far that is.
    PreviewPlay,
    PreviewBar,
    /// The panel for renaming many files.
    Many(Part),
    /// The question whether to delete for good, and an answer to it by its index.
    Question,
    Answer(usize),
    /// The question about a name that is taken, and a line of it by its index. The first is all of the window meanwhile.
    Taken,
    Settle(usize),
    /// Have the job with this number wait or go on, or end it.
    Pause(u64),
    Stop(u64),
    /// Shows the list of jobs; that list; and one in it by its index.
    ShowJobs,
    Jobs,
    Job(usize),
    /// Try again what went wrong.
    Again,
    /// By its index in `State::places`.
    Place(usize),
    /// By its index in `State::entries`.
    Row(usize),
    /// The list where it has no rows.
    Space,
    /// The scroll bar.
    Bar,
    /// The path, to type another.
    Path,
    /// By its index in `Typing::offers`.
    Offer(usize),
    /// The field to find files with, or the button for it; and what ends that.
    Search,
    SearchClose,
    /// Counts what is in the folders that are chosen.
    Count,
    /// By its index among the tabs.
    Tab(usize),
    CloseTab(usize),
    /// Pins the tab shown, or no longer.
    Pin,
    NewTab,
    /// Shows the folder as a grid, in columns, or as rows again.
    Kind,
    /// Another button of the bar.
    Tool(Action),
    /// Shows two folders side by side.
    Split,
    /// Closes the one of two folders this is in.
    ClosePane,
    /// Something in the folder that is not in use.
    There(Box<Target>),
    /// Something in the folder in another column than the one in use.
    Near(usize, Box<Target>),
}

impl Target {
    /// Whether it is on the preview or something in it.
    pub fn is_preview(&self) -> bool {
        matches!(self, Self::Preview | Self::PreviewOpen | Self::PreviewClose | Self::PreviewPage(_))
            || matches!(self, Self::PreviewPlay | Self::PreviewBar)
    }

    /// What it is, in whichever of two folders.
    pub fn inner(&self) -> &Self {
        if let Self::There(inner) = self { inner } else { self }
    }
}

/// A point in the list: DIPs from its left, and rows from the first entry's top, whatever is in sight.
pub type Spot = (f32, f64);

/// The path while it is typed.
#[derive(Clone, Debug)]
pub struct Typing {
    pub text: Editor,
    /// Names of folders the text may go on with, and which of them is chosen.
    pub offers: Vec<String>,
    pub offer: Option<usize>,
    /// The folder last asked for, as it was typed, and the folders in it once they are known.
    of: Option<String>,
    folders: Vec<String>,
    /// The text that Enter was pressed on, until it is known where it leads.
    sought: Option<String>,
}

impl Typing {
    /// The whole path with the offer at `index`.
    fn with(&self, index: usize) -> Option<String> {
        Some(format!("{}{}", typed::split(&self.text).0, self.offers.get(index)?))
    }

    fn look(&mut self) {
        let (folder, start) = typed::split(&self.text);
        self.offer = None;
        self.offers.clear();
        if self.of.as_deref() == Some(folder) {
            let start = start.to_lowercase();
            let fits = self.folders.iter().filter(|name| name.to_lowercase().starts_with(&start));
            self.offers.extend(fits.take(OFFERS).cloned());
        }
    }

    /// The text is another now.
    fn changed(&mut self) -> Option<Ask> {
        self.sought = None;
        let folder = typed::split(&self.text).0;
        let ask = (self.of.as_deref() != Some(folder)).then(|| folder.to_string());
        if ask.is_some() {
            self.of.clone_from(&ask);
            self.folders.clear();
        }
        self.look();
        ask.map(Ask::Folders)
    }
}

/// The left button held down in the list, which drags a frame once the pointer has moved.
#[derive(Clone, Copy, Debug)]
struct Hold {
    from: Spot,
    to: Spot,
    /// What was chosen before stays so.
    add: bool,
    framing: bool,
}

/// What is chosen, in short.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub count: usize,
    /// Of the files, and of the folders as far as they are counted.
    pub bytes: u64,
    /// Folders whose size is not known, still being counted, and known only in part.
    pub uncounted: usize,
    pub counting: usize,
    pub partly: usize,
}

impl Chosen {
    fn among(entries: &[Entry]) -> Self {
        let mut chosen = Self::default();
        for entry in entries.iter().filter(|entry| entry.chosen) {
            chosen.count += 1;
            chosen.bytes += entry.size;
            match entry.counted {
                Counted::No => chosen.uncounted += usize::from(entry.folder),
                Counted::Going => chosen.counting += 1,
                Counted::Partly => chosen.partly += 1,
                Counted::Done => {}
            }
        }
        chosen
    }
}

/// What the window is to have done.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Read `State::here` in `State::order`.
    Read,
    /// The same for both folders side by side.
    All,
    /// Open a file with its program.
    Open(PathBuf),
    /// Find where a typed path leads.
    Find(String),
    /// Name the folders in the one typed.
    Folders(String),
    /// Choose what this lets through: `State::choose_fitting` with the clock where the user is.
    Choose(Query),
    /// Count what is in these folders in `State::here`.
    Count(Vec<OsString>),
    /// Other folders are shown: read them, one or two, and end what was going on for the last ones.
    Turn,
    /// Put these files on the clipboard.
    Clip {
        paths: Vec<PathBuf>,
        cut: bool,
    },
    /// Paste what is on the clipboard into this folder.
    Paste(PathBuf),
    /// Put this text on the clipboard.
    Text(OsString),
    /// Open a terminal in this folder.
    Terminal(PathBuf),
    /// Show something of Windows' own for these files in `State::here`, or for the folder when there are none; at this
    /// place, DIPs, or beside the row with the cursor.
    Shell {
        wish: Wish,
        paths: Vec<PathBuf>,
        at: Option<(f32, f32)>,
    },
    /// Find the programs for this file.
    Programs(PathBuf),
    /// Open this file with the program Windows knows by this name, or have Windows ask with which.
    OpenWith(PathBuf, Option<PathBuf>),
    /// What the job with this number is to do about the name that is taken; None when none of it is to be done.
    Reply(u64, Option<Reply>),
    /// Have this job wait, or go on.
    Pause(u64, bool),
    /// End this job.
    Stop(u64),
    /// Ask whether there is a newer version, and download this one.
    LookForUpdate,
    /// Open the window with the settings.
    Settings,
    /// Open the window that shows how much room everything in this folder takes.
    Sizes(PathBuf),
    /// Have folders opened with this program, or as before.
    Instead(bool),
    Update(Box<Manifest>),
    /// Put these files into Mochi Shell's Pocket, or pin this one to its Box.
    Pocket(Vec<PathBuf>),
    Pin(PathBuf),
    /// Open another window on `State::here`.
    Window,
    /// Close the window.
    Close,
}

/// The icon of a file, as it was when it was changed at `modified`; no picture while it is looked for or when it has
/// none of its own.
#[derive(Clone, Debug)]
struct Icon {
    modified: i64,
    picture: Option<Picture>,
}

/// Has what was chosen or counted among the `old` entries be so among the `new` ones.
fn carry_marks(old: &[Entry], new: &mut [Entry]) {
    let carry = |before: &Entry, entry: &mut Entry| {
        (entry.chosen, entry.kept) = (before.chosen, before.kept);
        if entry.folder && before.folder && entry.modified == before.modified {
            (entry.size, entry.counted) = (before.size, before.counted);
        }
    };
    let is_marked = |entry: &&Entry| entry.chosen || entry.kept || entry.counted != Counted::No;
    let mut marked = old.iter().filter(is_marked).peekable();
    // Nearly always they are in the same order, and one look at each is enough.
    for entry in new.iter_mut() {
        let Some(before) = marked.peek() else { return };
        if before.file_name() == entry.file_name() {
            carry(before, entry);
            marked.next();
        }
    }
    // Those from the first one that is gone, or elsewhere in another order.
    let rest: HashMap<&OsStr, &Entry> = marked.map(|entry| (entry.file_name(), entry)).collect();
    if rest.is_empty() {
        return;
    }
    // Most names differ from a few in their length already, and need no hash.
    let mut lengths = vec![false; rest.keys().map(|name| name.len() + 1).max().unwrap_or(0)];
    rest.keys().for_each(|name| lengths[name.len()] = true);
    for entry in new {
        let name = entry.file_name();
        if lengths.get(name.len()).is_some_and(|&known| known)
            && let Some(before) = rest.get(name)
        {
            carry(before, entry);
        }
    }
}

#[derive(Clone, Debug)]
pub struct State {
    /// The other tabs. Those waiting in it have none.
    pub tabs: Tabs,
    /// The folder side by side with this one, and whether this one is on the right. It has no tabs or places either.
    other: Option<Box<State>>,
    right: bool,
    /// Whether the window has room for two.
    pub wide: bool,
    history: History,
    /// How each folder is shown; empty in tabs that wait and in the other pane.
    views: Views,
    pub order: Order,
    /// How the entries are shown, and how those of the folder being read will be.
    kind: Kind,
    coming: Kind,
    /// How wide the list is, DIPs, and how wide it is with the other columns.
    width: f32,
    whole: f32,
    /// In columns: the folders that hold this one, the nearest last, and the one under the cursor.
    near: Vec<State>,
    next: Option<Box<State>>,
    /// The folder under the cursor, until the cursor has rested on it.
    awaited: Option<PathBuf>,
    /// How many columns there is room for, and how many folders are above that in the first.
    fits: usize,
    top: usize,
    /// It is not in one of the other columns itself.
    leads: bool,
    /// The number of its read when it is; 0 while it is still to be read.
    pub asked: u64,
    /// The cursor goes to the first entry once there is one.
    begin: bool,
    /// The folder that `entries` are of.
    of: PathBuf,
    pub entries: Vec<Entry>,
    /// Why there is nothing to show.
    pub problem: Option<String>,
    /// Something that went wrong beside the list; the next key or click takes it away.
    pub notice: Option<String>,
    /// The entries shown are not those of `here` in `order` yet.
    pub reading: bool,
    pub cursor: Option<usize>,
    /// Where a range chosen with Shift begins.
    anchor: Option<usize>,
    /// Counts the entries that are `Entry::chosen`.
    pub chosen: Chosen,
    hold: Option<Hold>,
    /// The pointer holds the name of an entry.
    lift: Option<drag::Lift>,
    /// How far the list is scrolled, DIPs, and where to it glides. A million rows are too long for an `f32`.
    pub scroll: f64,
    goal: f64,
    /// How much of the list is in sight, DIPs.
    room: f64,
    /// Whether scrolling may glide, or is there at once.
    pub glides: bool,
    /// The scroll bar is held, this far below the top of its thumb, DIPs.
    pub grip: Option<f32>,
    /// The path is being typed.
    pub typing: Option<Typing>,
    /// Entries are chosen by what is typed.
    pub choosing: Option<Choosing>,
    /// Files are looked for here and below.
    pub search: Option<Search>,
    /// The folder a search was left from last, and what was looked for.
    searched_before: Option<(PathBuf, String)>,
    /// Columns are being chosen, with the keyboard on this line.
    pub picking: Option<usize>,
    /// The pointer holds the heading or the edge of a column.
    head: Option<heads::Head>,
    /// By the names of files in the folder shown.
    icons: HashMap<OsString, Icon>,
    /// The user's own folders, the favourites and the drives.
    pub places: Vec<Place>,
    /// Where the keyboard is among the places.
    pub place: usize,
    /// How many places are above those in sight, and whether the one with the keyboard is to come into sight.
    pub above: f64,
    pub bring_place: bool,
    /// The name of the favourite with this folder is being typed.
    naming_place: Option<(PathBuf, Editor)>,
    /// The old name of each file that got this one from here, until the watch has told of it too: the list was ahead of it.
    ahead: HashMap<OsString, OsString>,
    /// Another name for the entry that has this one is being typed.
    renaming: Option<(OsString, Editor)>,
    /// The menu of a favourite, or the list of actions.
    pub menu: Option<Menu>,
    /// What is in the file under the cursor is shown.
    pub preview: Option<Preview>,
    /// The window has room for it beside the list.
    pub beside_fits: bool,
    /// Many files are to get other names.
    pub many: Option<Many>,
    /// Whether to delete something for good.
    pub question: Option<Question>,
    /// What was cut here, for as long as it is on the clipboard.
    cut: Option<Arc<clip::Cut>>,
    /// The pointer holds a place, or a button of the bar.
    pub carry: Option<Carry>,
    pub hand: Option<Hand>,
    /// The rule for how this folder is shown, whether it is still to be found out if there is one, and whether the user
    /// has shown it in a way of its own, which goes before.
    rule: Option<Rule>,
    unruled: bool,
    own: bool,
    pub area: Area,
    pub config: Config,
    /// The folder being read is another one than that of `entries`.
    arriving: bool,
    /// More of the folder is still to come.
    pub partial: bool,
    /// It is an archive, or in one: nothing in it can be changed.
    pub archived: bool,
    /// It is the Recycle Bin, and the user wants it empty once it is seen what is in there.
    empties: bool,
    /// The name to put the cursor on once that folder is read.
    wanted: Option<OsString>,
    /// Bring the cursor into sight once the folder is read.
    bring: bool,
    typed: String,
    typed_at: Option<Instant>,
}

impl State {
    /// Showing `folder`, which is still to be read.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            whole: 1.0,
            near: Vec::new(),
            next: None,
            awaited: None,
            fits: 0,
            top: 0,
            leads: true,
            asked: 0,
            begin: false,
            of: folder.clone(),
            tabs: Tabs::one(),
            other: None,
            right: false,
            wide: true,
            history: History::new(folder),
            views: Views::default(),
            order: Order::default(),
            kind: Kind::default(),
            coming: Kind::default(),
            width: 1.0,
            entries: Vec::new(),
            problem: None,
            notice: None,
            reading: true,
            cursor: None,
            anchor: None,
            chosen: Chosen::default(),
            hold: None,
            lift: None,
            scroll: 0.0,
            goal: 0.0,
            room: 1.0,
            glides: false,
            grip: None,
            typing: None,
            choosing: None,
            search: None,
            searched_before: None,
            picking: None,
            head: None,
            icons: HashMap::new(),
            places: Vec::new(),
            place: 0,
            above: 0.0,
            bring_place: false,
            naming_place: None,
            ahead: HashMap::new(),
            renaming: None,
            menu: None,
            preview: None,
            beside_fits: false,
            many: None,
            question: None,
            cut: None,
            carry: None,
            hand: None,
            rule: None,
            unruled: true,
            own: false,
            area: Area::default(),
            config: Config::default(),
            arriving: true,
            partial: false,
            archived: false,
            empties: false,
            wanted: None,
            bring: false,
            typed: String::new(),
            typed_at: None,
        }
    }

    pub fn here(&self) -> &Path {
        self.history.here()
    }

    pub fn can_go(&self, step: Step) -> bool {
        self.history.can_go(step)
    }

    /// The parts of the path and the folder each stands for, the drive or server first.
    pub fn crumbs(&self) -> Vec<(String, PathBuf)> {
        if self.is_bin() {
            return vec![(bin::NAME.into(), self.here().to_path_buf())];
        }
        let mut out: Vec<(String, PathBuf)> = Vec::new();
        let mut path = PathBuf::new();
        for part in self.here().components() {
            path.push(part);
            match part {
                // `C:` alone means the drive's current folder; the root that follows makes it the drive.
                Component::RootDir if !out.is_empty() => out[0].1.clone_from(&path),
                _ => out.push((part.as_os_str().to_string_lossy().trim_matches('\\').to_string(), path.clone())),
            }
        }
        out
    }

    /// The folder's own name, or the drive's.
    pub fn title(&self) -> String {
        self.crumbs().pop().map_or_else(|| self.here().display().to_string(), |(name, _)| name)
    }

    /// The place whose folder is shown.
    pub fn at_place(&self) -> Option<usize> {
        self.places.iter().position(|place| place.path == self.here())
    }

    pub fn go(&mut self, path: PathBuf) -> Option<Ask> {
        self.history.go(path).then(|| self.arrive(None))
    }

    pub fn step(&mut self, step: Step) -> Option<Ask> {
        let from = self.here().to_path_buf();
        // Back in a folder that holds the one just left, the cursor is on it.
        let moved = self.history.step(step);
        let left = from.parent() == Some(self.here());
        let name = left.then(|| from.file_name().map(OsStr::to_os_string)).flatten();
        let ask = moved.then(|| self.arrive(name));
        if moved && step != Step::Up {
            self.search_again(&from);
        }
        ask
    }

    /// Whether nothing of the folder being read is shown yet.
    pub fn is_arriving(&self) -> bool {
        self.arriving
    }

    fn arrive(&mut self, wanted: Option<OsString>) -> Ask {
        // Leaving a folder ends the count, whichever of the two it is in.
        if let Some(other) = &mut self.other {
            other.forget_counts();
        }
        self.leave_search();
        let left = (self.kind == Kind::Columns).then(|| self.leave());
        self.forget_rule();
        let view = self.dress(self.views.of(self.here()));
        self.order = view.order;
        // Columns stay until another view is chosen, or every step would end them.
        if self.coming != Kind::Columns {
            self.coming = view.kind;
        }
        self.arriving = true;
        self.begin = false;
        (self.partial, self.archived, self.empties) = (false, false, false);
        self.typing = None;
        self.choosing = None;
        self.renaming = None;
        self.picking = None;
        self.menu = None;
        self.close_preview();
        self.many = None;
        self.question = None;
        self.grip = None;
        self.wanted = wanted;
        self.bring = true;
        self.hold = None;
        self.choose_none();
        self.cursor = None;
        self.anchor = None;
        self.scroll_to(0.0);
        self.area = Area::List;
        self.reading = true;
        if let Some(left) = left {
            self.enter(left);
        }
        Ask::Read
    }

    /// Reads the folder again. The cursor and what is chosen stay on their entries.
    pub fn refresh(&mut self) -> Ask {
        self.reading = true;
        self.unask();
        Ask::Read
    }

    /// The folder has been read, for the first time or again. Gives the entries it replaces.
    pub fn listed(&mut self, entries: Result<Vec<Entry>, String>) -> Vec<Entry> {
        self.reading = false;
        self.partial = false;
        let (entries, problem) = match entries {
            Ok(entries) => (entries, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        self.problem = problem;
        self.ahead.clear();
        self.first_found();
        let old = self.show(entries);
        self.wanted = None;
        if std::mem::take(&mut self.empties) {
            self.empty_bin();
        }
        old
    }

    /// Some of the folder has been read. Gives the entries it replaces.
    pub fn part(&mut self, entries: Vec<Entry>) -> Vec<Entry> {
        self.partial = true;
        self.problem = None;
        self.first_found();
        self.show(entries)
    }

    fn show(&mut self, entries: Vec<Entry>) -> Vec<Entry> {
        let mut bring = std::mem::take(&mut self.bring) || self.cursor.is_some_and(|cursor| self.in_sight(cursor));
        let old = std::mem::replace(&mut self.entries, entries);
        if std::mem::take(&mut self.arriving) {
            self.cursor = None;
            self.anchor = None;
            self.icons.clear();
            self.kind = self.coming;
            self.of = self.here().to_path_buf();
            self.measure();
            self.lay(Vec::new());
        } else {
            carry_marks(&old, &mut self.entries);
            let found = |mark: Option<usize>| self.position(old.get(mark?)?.file_name());
            let (cursor, anchor) = (found(self.cursor), found(self.anchor));
            // Its entry was deleted or renamed: the one that took its place.
            let beside = || Some(self.cursor?.min(self.entries.len().checked_sub(1)?));
            (self.cursor, self.anchor) = (cursor.or_else(beside), anchor);
        }
        // Until the user goes elsewhere.
        if self.cursor.is_none()
            && let Some(index) = self.wanted.as_ref().and_then(|name| self.position(name))
        {
            self.entries[index].chosen = true;
            (self.cursor, self.anchor) = (Some(index), Some(index));
            bring = true;
        }
        self.start();
        self.settle();
        if bring {
            self.reveal();
        }
        old
    }

    /// The same change without what is shown already. Files that take the names of others would otherwise go there a second
    /// time, and push out the ones that have them by now.
    fn news(&mut self, change: Change, news: &mut Vec<Change>) {
        match change {
            Change::Renamed { from, to } if self.ahead.get(to.file_name()) == Some(&from) => {
                self.ahead.remove(to.file_name());
                // Unless another file is to have that name.
                if !self.ahead.contains_key(&from) {
                    news.push(Change::Gone(from));
                }
                news.push(Change::Is(to));
            }
            change => news.push(change),
        }
    }

    /// The folder shown has changed. Nothing in sight moves more than it must.
    pub fn changed(&mut self, mut changes: Vec<Change>) {
        if !self.ahead.is_empty() {
            let told = std::mem::take(&mut changes);
            told.into_iter().for_each(|change| self.news(change, &mut changes));
        }
        self.alter(|entries, order, marks| apply(entries, changes, order, marks));
    }

    /// A search has found these too, which are in order.
    pub fn found_more(&mut self, more: Vec<Entry>) {
        self.alter(|entries, order, marks| merge(entries, more, order, marks));
    }

    /// Changes the list in place. What is in sight, under the cursor and where a range began stays that.
    fn alter(&mut self, change: impl FnOnce(&mut Vec<Entry>, Order, &mut [Mark])) {
        let mark = |index: Option<usize>| index.map(Mark::on_entry);
        // At the very top, what is new there is to be seen.
        let first = self.first();
        let marks = [mark(self.cursor), mark(self.anchor), (self.goal > 0.0).then(|| Mark::at_place(first))];
        let mut kept: Vec<Mark> = marks.into_iter().flatten().collect();
        change(&mut self.entries, self.order, &mut kept);
        let last = self.entries.len().checked_sub(1);
        let mut kept = kept.into_iter();
        let [cursor, anchor, top] = marks.map(|mark| mark.and_then(|_| Some(kept.next()?.index.min(last?))));
        (self.cursor, self.anchor) = (cursor, anchor);
        let line = |index: usize| (index / self.across()) as f64;
        let moved = (line(top.unwrap_or(first)) - line(first)) * self.row();
        self.goal += moved;
        self.scroll += moved;
        self.settle();
    }

    /// Brings what depends on the entries up to date with them.
    fn settle(&mut self) {
        self.goal = self.goal.clamp(0.0, self.end());
        self.scroll = self.scroll.clamp(0.0, self.end());
        if self.renaming.as_ref().is_some_and(|(name, _)| self.position(name).is_none()) {
            self.renaming = None;
        }
        if self.frame().is_some() {
            self.choose_framed();
        }
        self.tally();
        self.plan();
    }

    /// Where the file `name` is among the entries.
    pub fn position(&self, name: &OsStr) -> Option<usize> {
        self.entries.iter().position(|entry| entry.file_name() == name)
    }

    fn tally(&mut self) {
        self.chosen = Chosen::among(&self.entries);
    }

    /// Whether a picture of what is in `entry` is shown in place of an icon.
    pub fn is_pictured(&self, entry: &Entry) -> bool {
        entry.pictured && self.kind == Kind::Grid && self.config.view.thumbnails
    }

    /// The files in sight whose icons are to be looked for, with their dates, and those of whose contents a picture is. Each is
    /// given once.
    pub fn icons_to_find(&mut self) -> [Vec<(OsString, i64)>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        if self.arriving {
            return out;
        }
        let grid = self.kind == Kind::Grid;
        let seen = self.in_view();
        let bytes = |icon: &Icon| icon.picture.as_ref().map_or(0, |picture| picture.pixels().len());
        if self.icons.len() > if grid { TILE_ICONS.max(2 * seen.len()) } else { ICONS }
            || grid && self.icons.len() > seen.len() && self.icons.values().map(bytes).sum::<usize>() > THUMBNAILS
        {
            // Those in sight stay, or they would flash.
            let shown: HashSet<&OsStr> = self.entries[seen.clone()].iter().map(Entry::file_name).collect();
            self.icons.retain(|name, _| shown.contains(name.as_os_str()));
        }
        for entry in &self.entries[seen] {
            let pictured = self.is_pictured(entry);
            if !pictured && !entry.own_icon {
                continue;
            }
            let known = self.icons.get_mut(entry.file_name());
            if known.as_ref().is_some_and(|icon| icon.modified == entry.modified) {
                continue;
            }
            // Of a file that has changed, the old one stays until the new one is there.
            let picture = known.and_then(|icon| icon.picture.take());
            self.icons.insert(entry.file_name().to_os_string(), Icon { modified: entry.modified, picture });
            out[usize::from(pictured)].push((entry.file_name().to_os_string(), entry.modified));
        }
        out
    }

    /// An icon looked for in `folder` was found, or there is none.
    pub fn icon_found(&mut self, folder: &Path, name: &OsStr, modified: i64, picture: Option<Picture>) {
        if let Some(other) = &mut self.other {
            other.icon_found(folder, name, modified, picture.clone());
        }
        if self.arriving || folder != self.here() {
            return;
        }
        if let Some(icon) = self.icons.get_mut(name).filter(|icon| icon.modified == modified) {
            // The same folder beside this one may be asking for small ones.
            let smaller = picture.as_ref().zip(icon.picture.as_ref()).is_some_and(|(new, old)| new.side() < old.side());
            if !smaller {
                icon.picture = picture;
            }
        }
    }

    /// Looks for all icons again: they are to have another size.
    pub fn forget_icons(&mut self) {
        self.each(|state| state.icons.clear());
    }

    pub fn icon(&self, entry: &Entry) -> Option<&Picture> {
        self.icons.get(entry.file_name()).filter(|_| entry.own_icon || self.is_pictured(entry))?.picture.as_ref()
    }

    /// Counts the folders that are chosen and not counted yet. Those of an earlier count that did not get to its end
    /// begin anew.
    fn count(&mut self) -> Option<Ask> {
        if self.arriving {
            return None;
        }
        if let Some(other) = &mut self.other {
            other.forget_counts();
        }
        let mut names = Vec::new();
        for entry in &mut self.entries {
            let wanted = entry.chosen && entry.folder && entry.counted != Counted::Done;
            if wanted {
                names.push(entry.file_name().to_os_string());
            }
            if wanted || entry.counted == Counted::Going {
                entry.size = 0;
                entry.counted = if wanted { Counted::Going } else { Counted::No };
            }
        }
        self.tally();
        (!names.is_empty()).then_some(Ask::Count(names))
    }

    /// So much is in the folder `name` in `folder`, and more to come unless `done`.
    pub fn counted(&mut self, folder: &Path, name: &OsStr, count: Count, done: bool) {
        if let Some(other) = &mut self.other {
            other.counted(folder, name, count, done);
        }
        if self.arriving || folder != self.here() {
            return;
        }
        // One that changed meanwhile is not `Going` any more, and what was counted may be out of date.
        let entry = self.position(name).map(|index| &mut self.entries[index]);
        if let Some(entry) = entry.filter(|entry| entry.counted == Counted::Going) {
            entry.size = count.bytes;
            if done {
                entry.counted = if count.missed { Counted::Partly } else { Counted::Done };
            }
            self.tally();
        }
    }

    fn choose_none(&mut self) {
        let cursor = self.cursor.and_then(|cursor| self.entries.get_mut(cursor));
        if let (1, Some(only)) = (self.chosen.count, cursor.filter(|entry| entry.chosen)) {
            // Moving through a long list must not go through all of it each time.
            only.chosen = false;
            self.chosen = Chosen::default();
        } else if self.chosen.count > 0 {
            self.entries.iter_mut().for_each(|entry| entry.chosen = false);
            self.chosen = Chosen::default();
        }
    }

    fn toggle(&mut self, index: usize) {
        let Some(entry) = self.entries.get_mut(index) else { return };
        entry.chosen = !entry.chosen;
        self.anchor = Some(index);
        self.tally();
    }

    /// Chooses the entry at `index` and puts the cursor on it. Shift chooses all from the anchor to it; Ctrl leaves
    /// chosen what is.
    fn choose(&mut self, index: usize, held: Modifiers) {
        let Some(last) = self.entries.len().checked_sub(1) else { return };
        if !self.arriving {
            self.wanted = None;
        }
        let index = index.min(last);
        let from = self.anchor.or(self.cursor).filter(|_| held.shift).unwrap_or(index).min(last);
        if !held.ctrl {
            self.choose_none();
        }
        let range = from.min(index)..=from.max(index);
        self.entries[range.clone()].iter_mut().for_each(|entry| entry.chosen = true);
        self.anchor = Some(from);
        self.cursor = Some(index);
        if held.ctrl {
            self.tally();
        } else {
            self.chosen = Chosen::among(&self.entries[range]);
        }
    }

    /// The left button is held down at `at`, after `press`.
    pub fn hold(&mut self, at: Spot, held: Modifiers) {
        self.hold = Some(Hold { from: at, to: at, add: held.ctrl || held.shift, framing: false });
    }

    /// Whether the pointer drags a frame, the scroll bar, a tab, a column, a place, a button, the preview's
    /// edge or its time bar, or holds a name.
    pub fn is_held(&self) -> bool {
        let list = self.hold.is_some() || self.lift.is_some() || self.grip.is_some() || self.tabs.aside_held.is_some();
        let more = self.tabs.held || self.head.is_some() || self.carry.is_some() || self.hand.is_some();
        list || more || self.holds_play()
    }

    /// The pointer moved to `at` with the button down. False when that changes nothing.
    pub fn drag(&mut self, at: Spot) -> bool {
        let row = self.row();
        let from = self.hold.map(|hold| self.at(hold.from));
        let Some(hold) = &mut self.hold else { return false };
        hold.to = at;
        if !hold.framing {
            let (x, y) = (at.0 - hold.from.0, (at.1 - hold.from.1) * row);
            if x.abs().max(y.abs() as f32) < DRAG {
                return false;
            }
            hold.framing = true;
            let add = hold.add;
            self.entries.iter_mut().for_each(|entry| entry.kept = add && entry.chosen);
            self.anchor = from.filter(|&from| from < self.entries.len());
        }
        self.choose_framed();
        self.tally();
        if let Some(last) = self.entries.len().checked_sub(1) {
            self.cursor = Some(self.at(at).min(last));
        }
        true
    }

    /// The corners of the frame being dragged.
    pub fn frame(&self) -> Option<(Spot, Spot)> {
        self.hold.filter(|hold| hold.framing).map(|hold| (hold.from, hold.to))
    }

    fn choose_framed(&mut self) {
        let Some(((x1, from), (x2, to))) = self.frame() else { return };
        let lines = from.min(to).floor() as usize..from.max(to).ceil() as usize;
        let (across, tile) = (self.across(), self.width / self.across() as f32);
        // Rows are taken in as wide as they are, tiles where the frame touches them.
        let columns = match self.kind {
            Kind::Details | Kind::Columns => 0..1,
            Kind::Grid => (x1.min(x2) / tile).floor() as usize..(x1.max(x2) / tile).ceil() as usize,
        };
        for (i, entry) in self.entries.iter_mut().enumerate() {
            entry.chosen = entry.kept || (lines.contains(&(i / across)) && columns.contains(&(i % across)));
        }
    }

    /// The button is up, or something took the pointer away. What the frame took in stays chosen.
    pub fn let_go(&mut self) {
        self.hold = None;
        self.lift = None;
        self.grip = None;
        self.head = None;
        (self.carry, self.hand) = (None, None);
        self.tabs.held = false;
        self.let_aside_go();
        self.let_play_go();
    }

    fn cancel_frame(&mut self) {
        self.hold = None;
        self.entries.iter_mut().for_each(|entry| entry.chosen = entry.kept);
        self.tally();
    }

    /// There is a mistake in files.toml, so the settings stay as they were.
    pub fn settings_wrong(&mut self, problem: String) {
        self.tabs.mistake = Some(problem.clone());
        self.notice = Some(problem);
    }

    /// There is none any more. What else is said stays.
    pub fn settings_right(&mut self) {
        if let Some(mistake) = self.tabs.mistake.take() {
            self.notice.take_if(|notice| *notice == mistake);
        }
    }

    pub fn set_config(&mut self, config: Config) -> Option<Ask> {
        if let Some(other) = &mut self.other {
            other.set_config(config.clone());
        }
        let ruled = config.rules != self.config.rules;
        let reads = ruled || config.view.hidden != self.config.view.hidden;
        // Views that are not remembered any more still hold until the window closes.
        let first = self.goal / self.row();
        self.neighbours_mut().for_each(|near| near.config = config.clone());
        self.config = config;
        self.scroll_to(first * self.row());
        if ruled {
            self.forget_rule();
            let own = self.own.then_some(View { kind: self.coming, order: self.order });
            let view = self.dress(own);
            self.wear(view);
        }
        reads.then(|| self.refresh_all())
    }

    /// Shows hidden files or no longer, until the window closes or files.toml changes.
    fn turn_hidden(&mut self) -> Option<Ask> {
        if self.is_bin() {
            return None;
        }
        let mut config = self.config.clone();
        config.view.hidden = !config.view.hidden;
        self.set_config(config)
    }

    /// Takes how high the list is, DIPs, after a change of size.
    pub fn fit(&mut self, room: f32) {
        self.each(|state| {
            state.room = f64::from(room);
            state.scroll_to(state.goal);
            for near in state.neighbours_mut() {
                near.room = f64::from(room);
                near.scroll_to(near.goal);
            }
        });
    }

    /// Takes how wide the list is, DIPs, with the other columns if there are any. What is at its top stays there.
    pub fn widen(&mut self, width: f32) {
        self.each(|state| {
            let (top, across) = (state.first(), state.across());
            state.whole = width.max(1.0);
            state.measure();
            if state.across() != across {
                state.scroll_to((top / state.across()) as f64 * state.row());
            }
        });
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The view that the button for it changes to.
    pub fn next_kind(&self) -> Kind {
        match self.coming {
            Kind::Details => Kind::Grid,
            // What a search finds is in many folders.
            Kind::Grid if self.search.is_none() => Kind::Columns,
            Kind::Grid | Kind::Columns => Kind::Details,
        }
    }

    /// How folders are shown that have a way of their own.
    pub fn views(&self) -> &Views {
        &self.views
    }

    /// Shows the folder as `kind` from now on. What is at the top stays there, and the cursor stays in sight.
    fn set_kind(&mut self, kind: Kind) {
        if kind == Kind::Columns && self.search.is_some() {
            return;
        }
        self.coming = kind;
        self.remember();
        self.show_kind(kind);
    }

    /// The same without keeping it for this folder.
    fn show_kind(&mut self, kind: Kind) {
        self.coming = kind;
        if self.arriving || self.kind == kind {
            return;
        }
        let bring = self.cursor.is_some_and(|cursor| self.in_sight(cursor));
        let top = self.first();
        self.let_go();
        self.kind = kind;
        self.icons.clear();
        self.measure();
        self.lay(Vec::new());
        self.scroll_to((top / self.across()) as f64 * self.row());
        if bring {
            self.reveal();
        }
    }

    fn remember(&mut self) {
        let (here, usual) = (self.history.here(), self.usual());
        let kind = if self.coming == Kind::Columns { self.views.of(here).unwrap_or(usual).kind } else { self.coming };
        self.views.set(here, View { kind, order: self.order }, usual);
        self.own = self.views.of(here).is_some();
    }

    /// How many entries are beside one another.
    pub fn across(&self) -> usize {
        match self.kind {
            Kind::Details | Kind::Columns => 1,
            Kind::Grid => ((self.width / TILE.0) as usize).max(1),
        }
    }

    /// The first entry of the line at the top, or partly above it.
    fn first(&self) -> usize {
        (self.goal / self.row()) as usize * self.across()
    }

    /// The index at a spot, which may be past the last entry.
    fn at(&self, (x, line): Spot) -> usize {
        let across = self.across();
        let column = (x / self.width * across as f32) as usize;
        line.max(0.0) as usize * across + column.min(across - 1)
    }

    /// The index as many lines from `index` as `lines` says, or in the first or last line, as far along it.
    fn lines_on(&self, index: usize, lines: isize) -> usize {
        let across = self.across();
        let last = self.entries.len().saturating_sub(1);
        let line = (index / across).saturating_add_signed(lines).min(last / across);
        (line * across + index % across).min(last)
    }

    /// The height of a row, or of a line of tiles, DIPs.
    pub fn row(&self) -> f64 {
        match self.kind {
            Kind::Details | Kind::Columns => f64::from(*self.config.view.row_height.get_ref()),
            Kind::Grid => f64::from(TILE.1),
        }
    }

    /// How far the list can be scrolled.
    pub fn end(&self) -> f64 {
        (self.entries.len().div_ceil(self.across()) as f64 * self.row() - self.room).max(0.0)
    }

    /// Scrolls to `at` at once.
    pub fn scroll_to(&mut self, at: f64) {
        self.goal = at.clamp(0.0, self.end());
        self.scroll = self.goal;
    }

    /// Scrolls on by `dips`, down when above 0; gliding, when that is allowed at all.
    pub fn scroll_by(&mut self, dips: f64, glide: bool) {
        self.goal = (self.goal + dips).clamp(0.0, self.end());
        if !(glide && self.glides) {
            self.scroll = self.goal;
        }
    }

    /// Scrolls by as much as is in sight, less one row to go on from.
    pub fn page(&mut self, down: bool) {
        let page = (self.room - self.row()).max(self.row());
        self.scroll_by(if down { page } else { -page }, true);
    }

    pub fn is_gliding(&self) -> bool {
        let near = || self.neighbours().any(|(_, near)| near.scroll != near.goal);
        self.scroll != self.goal || near() || self.other().is_some_and(Self::is_gliding)
    }

    /// Glides on for the `seconds` since the last frame.
    pub fn glide(&mut self, seconds: f64) {
        if let Some(other) = &mut self.other {
            other.glide(seconds);
        }
        self.neighbours_mut().for_each(|near| near.glide(seconds));
        self.scroll += (self.goal - self.scroll) * (1.0 - (-seconds / GLIDE).exp());
        if (self.goal - self.scroll).abs() < 0.5 {
            self.scroll = self.goal;
        }
    }

    /// The entries of which at least a part is in sight.
    pub fn in_view(&self) -> Range<usize> {
        let first = (self.scroll / self.row()) as usize * self.across();
        let last = ((self.scroll + self.room) / self.row()).ceil() as usize * self.across();
        first.min(self.entries.len())..last.min(self.entries.len())
    }

    /// Whether the whole row is in sight, or will be after the glide.
    fn in_sight(&self, index: usize) -> bool {
        let top = (index / self.across()) as f64 * self.row() - self.goal;
        top > -0.5 && top + self.row() < self.room + 0.5
    }

    /// Scrolls no more than it takes for the whole row of the cursor to be in sight.
    fn reveal(&mut self) {
        if let Some(cursor) = self.cursor {
            self.show_row(cursor);
        }
    }

    /// The field that takes what is typed, if there is one: the name of a tab, a favourite or a file, what an action is
    /// looked for by, or the path.
    pub fn field(&mut self) -> Option<&mut Editor> {
        if self.many.is_some() {
            // A question lies over it.
            let asked = self.tabs.taken.is_some() || self.question.is_some();
            return if asked { None } else { self.many_field() };
        }
        if self.name_field().is_some() {
            return self.name_field();
        }
        if self.actions().is_some_and(|actions| actions.at == At::Middle) {
            return self.actions_mut().map(|actions| &mut actions.text);
        }
        if self.choosing.is_some() {
            return self.choosing.as_mut().map(|choosing| &mut choosing.text);
        }
        if self.typing.is_some() {
            return self.typing.as_mut().map(|typing| &mut typing.text);
        }
        self.search_field()
    }

    /// The same, but only for a name.
    fn name_field(&mut self) -> Option<&mut Editor> {
        let place = self.naming_place.as_mut().map(|(_, name)| name);
        self.tabs.naming.as_mut().or(place).or(self.renaming.as_mut().map(|(_, name)| name))
    }

    fn type_path(&mut self) {
        let text = Editor::selected(&self.here().display().to_string());
        self.typing = Some(Typing { text, offers: vec![], offer: None, of: None, folders: vec![], sought: None });
    }

    /// An editing key, while there is a `field`.
    pub fn edit(&mut self, edit: edit::Edit, clipboard: &dyn Clipboard) -> Option<Ask> {
        self.notice = None;
        if self.many.is_some() {
            self.edit_many(edit, clipboard);
            return None;
        }
        if let Some(name) = self.name_field() {
            name.apply(edit, clipboard);
            return None;
        }
        if let Some(actions) = self.actions_mut() {
            if actions.text.apply(edit, clipboard) == edit::Change::Text {
                self.first_action();
            }
            return None;
        }
        if self.choosing.is_some() {
            return self.edit_choosing(edit, clipboard);
        }
        let Some(typing) = &mut self.typing else { return self.edit_search(edit, clipboard) };
        (typing.text.apply(edit, clipboard) == edit::Change::Text).then(|| typing.changed()).flatten()
    }

    /// The folders in the one typed as `text` are known.
    pub fn offered(&mut self, text: &str, folders: Vec<String>) {
        if let Some(typing) = self.typing.as_mut().filter(|typing| typing.of.as_deref() == Some(text)) {
            typing.folders = folders;
            typing.look();
        }
    }

    fn seek(&mut self, text: Option<String>) -> Option<Ask> {
        let typing = self.typing.as_mut()?;
        typing.sought = Some(text.unwrap_or_else(|| typing.text.to_string()));
        typing.sought.clone().map(Ask::Find)
    }

    /// It is known where the path typed as `text` leads.
    pub fn found(&mut self, text: &str, found: Result<Found, String>) -> Option<Ask> {
        // Typed on or given up meanwhile.
        self.typing.as_ref().filter(|typing| typing.sought.as_deref() == Some(text))?;
        let Found { folder, name } = match found {
            Ok(found) => found,
            Err(problem) => {
                self.notice = Some(problem);
                return None;
            }
        };
        if self.history.go(folder) {
            return Some(self.arrive(name));
        }
        self.typing = None;
        self.area = Area::List;
        if let Some(index) = name.and_then(|name| self.position(&name)) {
            self.choose(index, Modifiers::default());
            self.reveal();
        }
        None
    }

    /// A key other than the editing ones, while the path is typed. False when it means what it always does.
    fn typing_key(&mut self, key: u16, held: Modifiers) -> (bool, Option<Ask>) {
        let Some(typing) = &mut self.typing else { return (false, None) };
        let count = typing.offers.len();
        match key {
            _ if held.alt => return (false, None),
            vk::F5 | vk::F6 => return (false, None),
            vk::ESCAPE => self.typing = None,
            vk::ENTER => {
                let text = typing.offer.and_then(|offer| typing.with(offer));
                return (true, self.seek(text));
            }
            vk::TAB => {
                if let Some(text) = typing.with(typing.offer.unwrap_or(0)) {
                    typing.text.set(&(text + r"\"));
                    return (true, typing.changed());
                }
            }
            // Round, with the typed text itself between the last and the first.
            vk::DOWN => typing.offer = Some(typing.offer.map_or(0, |offer| offer + 1)).filter(|&next| next < count),
            vk::UP => typing.offer = typing.offer.unwrap_or(count).checked_sub(1),
            vk::L if held.ctrl => self.type_path(),
            _ => {}
        }
        (true, None)
    }

    /// Goes to `index`, or the last entry before it, by keyboard. Ctrl alone moves the cursor and chooses nothing.
    fn put(&mut self, index: usize, held: Modifiers) {
        self.typed.clear();
        if held.ctrl && !held.shift {
            self.cursor = self.entries.len().checked_sub(1).map(|last| index.min(last));
        } else {
            self.choose(index, held);
        }
        self.reveal();
    }

    /// Puts the cursor on `index` and chooses nothing.
    pub fn move_to(&mut self, index: usize) {
        self.area = Area::List;
        self.put(index, Modifiers { ctrl: true, ..Modifiers::default() });
    }

    pub fn choose_only(&mut self, index: usize) {
        self.area = Area::List;
        self.put(index, Modifiers::default());
    }

    /// Chooses the entry at `index` beside what is chosen, or no longer.
    pub fn choose_too(&mut self, index: usize, chosen: bool) {
        if self.entries.get(index).is_some_and(|entry| entry.chosen != chosen) {
            self.toggle(index);
        }
    }

    /// Scrolls no more than it takes for the row at `index` to be in sight.
    pub fn show_row(&mut self, index: usize) {
        let top = (index / self.across()) as f64 * self.row();
        self.scroll_to(self.goal.clamp((top + self.row() - self.room).min(top), top));
    }

    /// Puts `text` in place of what is in the `field`.
    pub fn type_over(&mut self, text: &str) -> Option<Ask> {
        if self.many.is_some() {
            if self.many_field().is_some_and(|field| field.set(text)) {
                self.plan();
            }
            return None;
        }
        if let Some(name) = self.name_field() {
            name.set(text);
            return None;
        }
        if let Some(actions) = self.actions_mut() {
            if actions.text.set(text) {
                self.first_action();
            }
            return None;
        }
        if let Some(choosing) = &mut self.choosing {
            return choosing.text.set(text).then(|| self.choosing_changed()).flatten();
        }
        if self.typing.is_none() {
            return self.search_field()?.set(text).then(|| self.search_changed()).flatten();
        }
        let typing = self.typing.as_mut()?;
        typing.text.set(text).then(|| typing.changed()).flatten()
    }

    pub fn open(&mut self, index: usize) -> Option<Ask> {
        // Until something of the folder is read, the rows are those of the one before.
        let entry = self.entries.get(index).filter(|_| !self.arriving)?;
        let path = self.here().join(entry.file_name());
        if self.is_bin() {
            // Nothing is worked on in there. It can be looked at.
            self.choose(index, Modifiers::default());
            self.turn_preview();
            return None;
        }
        if self.leads_on(entry) { self.go(path) } else { Some(Ask::Open(path)) }
    }

    /// What Enter does: opens the entry under the cursor, or in the Recycle Bin puts back what is chosen.
    fn press_enter(&mut self) -> Option<Ask> {
        if self.is_bin() {
            self.put_back();
            return None;
        }
        self.cursor.and_then(|cursor| self.open(cursor))
    }

    /// Whether `entry` opens in the window: a folder, or an archive that is not in another one.
    fn leads_on(&self, entry: &Entry) -> bool {
        !self.is_bin() && (entry.folder || self.is_archive(entry))
    }

    fn is_archive(&self, entry: &Entry) -> bool {
        self.config.view.archives && !self.is_shut() && !entry.folder && names::archive_stem(&entry.name).is_some()
    }

    /// Whether nothing can be changed here, which is said then.
    fn is_closed(&mut self) -> bool {
        let words = if self.is_bin() { files_services::BINNED } else { files_services::CLOSED };
        if self.is_shut() {
            self.notice = Some(words.into());
        }
        self.is_shut()
    }

    /// The left button came down on `target`, for the `clicks`th time in a row.
    pub fn press(&mut self, target: &Target, clicks: u8, held: Modifiers) -> Option<Ask> {
        if self.tabs.taken.is_some() {
            return if let Target::Settle(line) = target { self.choose_answer(*line) } else { None };
        }
        if self.many.is_some() && self.question.is_none() {
            if let Target::Many(part) = target {
                self.press_many(*part);
            }
            return None;
        }
        if *target == Target::Again {
            return self.try_again();
        }
        self.notice = None;
        match target {
            Target::Pause(number) => return self.pause(*number),
            Target::Stop(number) => return self.stop(*number),
            Target::ShowJobs => {
                self.list_jobs();
                return None;
            }
            Target::Jobs => return None,
            Target::Job(line) => {
                self.look_at(*line);
                return None;
            }
            Target::Preview | Target::PreviewEdge | Target::PreviewBar => return None,
            Target::PreviewPlay => {
                self.turn_play();
                return None;
            }
            Target::PreviewPage(next) => {
                self.turn_page(if *next { 1 } else { -1 });
                return None;
            }
            Target::PreviewOpen => return self.press_enter(),
            Target::PreviewClose => {
                if self.looks_over() {
                    self.close_preview();
                } else {
                    self.turn_beside();
                }
                return None;
            }
            Target::Actions => return None,
            Target::Act(action) => return self.act(*action),
            Target::Programs => return None,
            Target::Program(line) => return self.open_with(*line),
            Target::Question => return None,
            Target::Answer(line) => {
                self.answer(*line);
                return None;
            }
            // Whatever else is done keeps the files.
            _ => self.question = None,
        }
        self.end_naming();
        self.close_preview();
        if let Target::There(inner) = target {
            if **inner == Target::ClosePane {
                return self.close_other();
            }
            return if self.switch() { self.press(inner, clicks, held) } else { None };
        }
        if let Target::Near(slot, inner) = target {
            let ask = self.visit(*slot)?;
            return self.press(inner, clicks, held).or(Some(ask));
        }
        if let Target::Pick(line) = *target {
            self.pick(line);
            return None;
        }
        if let Target::Line(line) = *target {
            return self.choose_line(line);
        }
        if matches!(target, Target::Picker | Target::Menu) {
            return None;
        }
        (self.picking, self.menu, self.tabs.looking) = (None, None, None);
        if let Target::Offer(index) = target {
            let text = self.typing.as_ref()?.with(*index);
            return self.seek(text);
        }
        self.typing = None;
        self.leave_field();
        match target {
            Target::Search => {
                self.find();
                None
            }
            Target::SearchClose => self.end_search(),
            Target::Path => {
                self.type_path();
                None
            }
            // What these do depends on where they were pressed: see `view::grip` and `hold_head`.
            Target::Bar | Target::Edge(_) => None,
            Target::Offer(_) | Target::There(_) | Target::Near(..) => None,
            Target::Picker | Target::Pick(_) | Target::Menu | Target::Line(_) => None,
            Target::Question | Target::Answer(_) | Target::Taken | Target::Settle(_) => None,
            Target::Pause(_) | Target::Stop(_) | Target::Again => None,
            Target::Actions | Target::Act(_) | Target::Programs | Target::Program(_) | Target::Many(_) => None,
            Target::Preview | Target::PreviewOpen | Target::PreviewClose => None,
            Target::PreviewPage(_) | Target::PreviewEdge | Target::PreviewPlay | Target::PreviewBar => None,
            Target::ShowJobs | Target::Jobs | Target::Job(_) => None,
            Target::Count => self.count(),
            Target::Tab(_) | Target::CloseTab(_) | Target::Pin | Target::NewTab => self.press_tab(target, clicks),
            Target::Row(index) => {
                self.area = Area::List;
                self.typed.clear();
                match (held.ctrl, held.shift) {
                    // Between the two clicks another file may have come under the pointer.
                    (false, false) if clicks == 2 && self.cursor == Some(*index) => return self.open(*index),
                    (true, false) => {
                        self.toggle(*index);
                        self.cursor = Some(*index);
                    }
                    _ => self.choose(*index, held),
                }
                None
            }
            Target::Space => {
                self.area = Area::List;
                if !held.ctrl && !held.shift {
                    self.choose_none();
                }
                None
            }
            _ if clicks > 1 && !matches!(target, Target::Step(_) | Target::Column(_)) => None,
            Target::Kind => {
                self.set_kind(self.next_kind());
                None
            }
            Target::Tool(action) => self.act(*action),
            Target::Split => self.split(),
            Target::ClosePane => self.close_pane(),
            Target::Step(step) => self.step(*step),
            Target::Crumb(path) => self.go(path.clone()),
            Target::Place(index) => {
                let path = self.places.get(*index)?.path.clone();
                self.go(path)
            }
            Target::Column(column) => {
                self.order = self.order.clicked(*column);
                self.remember();
                self.bring = true;
                if self.query().is_some() && !self.reading && self.entries.len() <= SORTS {
                    // Finding them again could take long.
                    let mut entries = self.entries.clone();
                    sort(&mut entries, self.order);
                    self.show(entries);
                    return None;
                }
                Some(self.refresh())
            }
        }
    }

    pub fn key(&mut self, key: u16, held: Modifiers) -> Option<Ask> {
        // These come alone before what they are held for, and must not take away what that is about.
        if matches!(key, vk::SHIFT | vk::CONTROL | vk::ALT) {
            return None;
        }
        if let Some(ask) = self.taken_key(key) {
            return ask;
        }
        if key == vk::R && held.ctrl && !held.shift && self.may_try_again() {
            return self.try_again();
        }
        self.notice = None;
        if self.question_key(key) || self.many_key(key, held) {
            return None;
        }
        if let Some(ask) = self.looking_key(key, held) {
            return ask;
        }
        if let Some(ask) = self.actions_key(key, held).or_else(|| self.programs_key(key, held)) {
            return ask;
        }
        self.by_shortcut(key, held)
    }

    /// The same where every key means what it usually does.
    fn usual_key(&mut self, key: u16, held: Modifiers) -> Option<Ask> {
        if self.choosing_key(key, held) {
            return None;
        }
        if self.preview_key(key, held) {
            return None;
        }
        if let (true, ask) = self.tabs_key(key, held) {
            return ask;
        }
        if let (true, ask) = self.typing_key(key, held) {
            return ask;
        }
        if self.picking_key(key, held) {
            return None;
        }
        if let (true, ask) = self.menu_key(key, held) {
            return ask;
        }
        if let (true, ask) = self.search_key(key, held) {
            return ask;
        }
        match (key, held.alt) {
            (vk::D, true) => {
                self.type_path();
                return None;
            }
            (vk::P, true) => {
                self.turn_beside();
                return None;
            }
            (vk::L, false) if held.ctrl => {
                self.type_path();
                return None;
            }
            (vk::LEFT, true) => return self.step(Step::Back),
            (vk::RIGHT, true) => return self.step(Step::Forward),
            (vk::UP, true) | (vk::BACKSPACE, false) => return self.step(Step::Up),
            (vk::ENTER, true) => return self.properties(),
            (vk::F5 | vk::F6, _) if held.shift && !held.ctrl => {
                // What is typed, or a place in the sidebar, has the keyboard and not the files.
                if self.area == Area::List && self.typing.is_none() {
                    self.bring_over(key == vk::F6);
                }
                return None;
            }
            (vk::F5, _) => return Some(self.refresh()),
            (vk::F6, _) => {
                self.switch();
                return None;
            }
            (_, true) => return None,
            (vk::ESCAPE, _) if self.carry.take().is_some() || self.hand.take().is_some() => return None,
            (vk::ESCAPE, _) => {
                if self.frame().is_some() {
                    self.cancel_frame()
                } else {
                    self.choose_none()
                }
                return None;
            }
            // Two and six are as in Explorer, which has no columns.
            (vk::TWO, _) if held.ctrl && held.shift => {
                self.set_kind(Kind::Grid);
                return None;
            }
            (vk::THREE, _) if held.ctrl && held.shift => {
                self.set_kind(Kind::Columns);
                return None;
            }
            (vk::SIX, _) if held.ctrl && held.shift => {
                self.set_kind(Kind::Details);
                return None;
            }
            (vk::N | vk::F, _) if held.ctrl && held.shift => {
                if self.is_closed() {
                    return None;
                }
                let here = self.here().to_path_buf();
                self.ask_for(if key == vk::N { Job::NewFolder(here) } else { Job::NewFile(here) });
                return None;
            }
            (vk::Z | vk::Y, _) if held.ctrl => {
                self.ask_for(if key == vk::Z && !held.shift { Job::Undo } else { Job::Redo });
                return None;
            }
            (vk::F, _) if held.ctrl => {
                self.find();
                return None;
            }
            (vk::K, _) if held.ctrl => {
                self.show_actions(At::Middle);
                return None;
            }
            (vk::C, _) if held.ctrl && held.shift => return Some(self.copy_path()),
            (vk::C | vk::X, _) if held.ctrl && !held.shift && self.area == Area::List => {
                return self.clip(key == vk::X);
            }
            (vk::V, _) if held.ctrl && !held.shift => {
                return (!self.is_closed()).then(|| Ask::Paste(self.here().to_path_buf()));
            }
            (vk::P, _) if held.ctrl && !held.shift => return self.with_only(Self::pause),
            (vk::PERIOD, _) if held.ctrl => return self.with_only(Self::stop),
            (vk::COMMA, _) if held.ctrl => return Some(Ask::Settings),
            (vk::J, _) if held.ctrl => {
                self.list_jobs();
                return None;
            }
            (vk::D, _) if held.ctrl && held.shift => {
                self.add_chosen();
                return None;
            }
            (vk::H, _) if held.ctrl && held.shift => {
                self.pick_columns(None);
                return None;
            }
            (vk::H, _) if held.ctrl => return self.turn_hidden(),
            (vk::I, _) if held.ctrl && held.shift => return (!self.is_shut()).then(|| Ask::Sizes(self.folder_meant())),
            (vk::I, _) if held.ctrl => return self.count(),
            (vk::A, _) if held.ctrl && held.shift => {
                self.begin_choosing();
                return None;
            }
            (vk::A, _) if held.ctrl => {
                self.area = Area::List;
                self.entries.iter_mut().for_each(|entry| entry.chosen = true);
                self.tally();
                return None;
            }
            _ => {}
        }
        match self.area {
            _ if key == vk::TAB => self.next_area(held.shift),
            Area::Places => {
                if self.place_key(key, held) {
                    return None;
                }
                self.bring_place = true;
                let last = self.places.len().saturating_sub(1);
                match key {
                    vk::UP => self.place = self.place.saturating_sub(1),
                    vk::DOWN => self.place = (self.place + 1).min(last),
                    vk::HOME => self.place = 0,
                    vk::END => self.place = last,
                    vk::ENTER => return self.press(&Target::Place(self.place), 1, held),
                    _ => {}
                }
            }
            Area::List => {
                let page = ((self.room / self.row()) as isize - 1).max(1);
                match (key, self.cursor) {
                    (vk::F2, _) => self.rename(),
                    (vk::SPACE, Some(cursor)) if held.ctrl => self.toggle(cursor),
                    (vk::DELETE, _) => self.delete(held.shift),
                    (vk::MENU, _) => self.show_actions(At::Cursor),
                    (vk::F10, _) if held.shift => self.show_actions(At::Cursor),
                    (vk::ENTER, Some(cursor)) if held.ctrl => return self.open_beside(cursor),
                    (vk::ENTER, _) => return self.press_enter(),
                    (vk::HOME, _) | (vk::UP | vk::DOWN | vk::PAGE_UP | vk::PAGE_DOWN, None) => self.put(0, held),
                    (vk::END, _) => self.put(usize::MAX, held),
                    (vk::UP, Some(cursor)) => self.put(self.lines_on(cursor, -1), held),
                    (vk::DOWN, Some(cursor)) => self.put(self.lines_on(cursor, 1), held),
                    (vk::PAGE_UP, Some(cursor)) => self.put(self.lines_on(cursor, -page), held),
                    (vk::PAGE_DOWN, Some(cursor)) => self.put(self.lines_on(cursor, page), held),
                    (vk::LEFT, _) if self.kind == Kind::Columns => return self.go_out(),
                    (vk::RIGHT, Some(cursor)) if self.kind == Kind::Columns => return self.go_in(cursor),
                    (vk::RIGHT, None) if self.kind == Kind::Columns => self.put(0, held),
                    (vk::LEFT | vk::RIGHT, None) if self.kind == Kind::Grid => self.put(0, held),
                    (vk::LEFT, Some(cursor)) if self.kind == Kind::Grid => self.put(cursor.saturating_sub(1), held),
                    (vk::RIGHT, Some(cursor)) if self.kind == Kind::Grid => self.put(cursor + 1, held),
                    _ => {}
                }
            }
        }
        None
    }

    /// A character typed at `now`: goes to the next name that starts with what was typed. A space that belongs to no
    /// name shows what is in the entry under the cursor, or chooses that first.
    pub fn type_char(&mut self, ch: char, now: Instant) -> Option<Ask> {
        if let Some(taken) = &self.tabs.taken {
            let line = taken.line;
            return if ch == ' ' { self.choose_answer(line) } else { None };
        }
        if let Some(question) = &self.question {
            if ch == ' ' {
                self.answer(question.line);
            }
            return None;
        }
        if self.many.is_some() {
            self.type_many(ch);
            return None;
        }
        if self.tabs.looking.is_some() {
            return if ch == ' ' { self.looking_key(vk::ENTER, Modifiers::default()).flatten() } else { None };
        }
        if let Some(name) = self.name_field() {
            name.type_char(ch);
            return None;
        }
        if let Some(choosing) = &mut self.choosing {
            return choosing.text.type_char(ch).then(|| self.choosing_changed()).flatten();
        }
        if let Some(typing) = &mut self.typing {
            return typing.text.type_char(ch).then(|| typing.changed()).flatten();
        }
        if let Some(field) = self.search_field() {
            return field.type_char(ch).then(|| self.search_changed()).flatten();
        }
        if let Some(line) = self.picking {
            if ch == ' ' {
                self.pick(line);
            }
            return None;
        }
        match self.menu {
            Some(Menu::Lines { line, .. }) => {
                return if ch == ' ' { self.choose_line(line) } else { None };
            }
            Some(Menu::Actions(_)) => return self.type_action(ch),
            Some(Menu::Programs(_)) => return None,
            None => {}
        }
        if ch.is_control() {
            return None;
        }
        if self.typed_at.is_none_or(|at| now.duration_since(at) > TYPING) {
            self.typed.clear();
        }
        if ch == ' ' && (self.typed.is_empty() || self.looks_over()) {
            match (self.area, self.cursor) {
                (Area::List, Some(cursor)) if self.entries[cursor].chosen => self.turn_preview(),
                _ if self.looks_over() => self.close_preview(),
                (Area::List, Some(cursor)) => self.toggle(cursor),
                _ => {}
            }
            return None;
        }
        self.typed_at = Some(now);
        self.typed.push(ch);
        // The same letter again goes on to the next name; more letters may still mean the name the cursor is on.
        let mut letters = self.typed.chars();
        let first = letters.next().unwrap_or(ch);
        let again = letters.all(|c| c == first);
        let from = self.cursor.map_or(0, |cursor| cursor + usize::from(again));
        let found = starting_with(&self.entries, &self.typed, from);
        let found = found.or_else(|| again.then(|| starting_with(&self.entries, &first.to_string(), from)).flatten());
        if let Some(index) = found {
            self.area = Area::List;
            self.choose(index, Modifiers::default());
            self.reveal();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f64 = 32.0;
    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect()
    }

    fn state(names: &[&str]) -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(3.0 * ROW as f32);
        state.listed(Ok(entries(names)));
        state
    }

    fn name(state: &State) -> &str {
        state.cursor.map_or("", |i| &state.entries[i].name)
    }

    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

    /// What is chosen; the count has to agree.
    fn chosen(state: &State) -> String {
        let names: Vec<&str> = state.entries.iter().filter(|e| e.chosen).map(|e| e.name.as_str()).collect();
        assert_eq!(state.chosen.count, names.len());
        names.join(" ")
    }

    #[test]
    fn ctrl_and_shift_choose_several() {
        let mut s = state(&["a", "b", "c", "d", "e"]);
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(3), 1, SHIFT);
        assert_eq!(chosen(&s), "b c d");
        s.press(&Target::Row(0), 1, SHIFT);
        assert_eq!(chosen(&s), "a b", "the range begins where it did");
        s.press(&Target::Row(4), 1, CTRL);
        s.press(&Target::Row(0), 1, CTRL);
        assert_eq!((chosen(&s).as_str(), name(&s)), ("b e", "a"));
        s.press(&Target::Row(0), 2, CTRL);
        assert_eq!((chosen(&s).as_str(), s.here()), ("a b e", Path::new(r"C:\work")), "and opens nothing");
        s.press(&Target::Space, 1, CTRL);
        assert_eq!(chosen(&s), "a b e");
        s.press(&Target::Space, 1, NONE);
        assert_eq!(chosen(&s), "");
    }

    #[test]
    fn the_keyboard_chooses_all_that_the_mouse_does() {
        let mut s = state(&["a", "b", "c", "d", "e"]);
        s.key(vk::DOWN, NONE);
        s.key(vk::DOWN, SHIFT);
        assert_eq!(chosen(&s), "a b");
        s.key(vk::DOWN, CTRL);
        s.key(vk::DOWN, CTRL);
        assert_eq!((chosen(&s).as_str(), name(&s)), ("a b", "d"));
        s.type_char(' ', Instant::now());
        assert_eq!(chosen(&s), "a b d");
        s.key(vk::END, Modifiers { ctrl: true, ..SHIFT });
        assert_eq!(chosen(&s), "a b d e");
        s.key(vk::A, CTRL);
        assert_eq!(chosen(&s), "a b c d e");
        s.key(vk::ESCAPE, NONE);
        assert_eq!((chosen(&s).as_str(), name(&s)), ("", "e"));
        s.key(vk::HOME, NONE);
        assert_eq!(chosen(&s), "a");
    }

    #[test]
    fn a_space_within_a_name_chooses_nothing() {
        let mut s = state(&["to", "to do", "x"]);
        let start = Instant::now();
        for ch in "to d".chars() {
            s.type_char(ch, start);
        }
        assert_eq!((chosen(&s).as_str(), name(&s)), ("to do", "to do"));
        assert!(s.preview.is_none());
        s.type_char(' ', start + Duration::from_secs(5));
        assert!(s.preview.is_some(), "by itself it shows what is in there");
        s.type_char(' ', start + Duration::from_secs(5));
        s.key(vk::SPACE, CTRL);
        assert_eq!(chosen(&s), "");
        s.type_char('t', start + Duration::from_secs(9));
        s.key(vk::DOWN, CTRL);
        s.type_char(' ', start + Duration::from_secs(9));
        assert_eq!(chosen(&s), "to to do", "after an arrow it is no longer typing");
    }

    #[test]
    fn a_frame_takes_in_the_rows_it_touches() {
        let mut s = state(&["a", "b", "c", "d", "e"]);
        let drag = |s: &mut State, from: f32, held| {
            let target = if from < 5.0 { Target::Row(from as usize) } else { Target::Space };
            s.press(&target, 1, held);
            s.hold((50.0, from.into()), held);
        };
        drag(&mut s, 1.5, NONE);
        assert!(!s.drag((52.0, 1.55)) && s.frame().is_none(), "a hand that trembles drags nothing");
        assert!(s.drag((60.0, 3.1)));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("b c d", "d"));
        s.drag((60.0, 1.9));
        assert_eq!(chosen(&s), "b");
        s.let_go();
        assert!(!s.drag((60.0, 4.0)) && chosen(&s) == "b");

        drag(&mut s, 9.0, CTRL);
        s.drag((0.0, 6.0));
        assert_eq!(chosen(&s), "b", "nothing there");
        s.drag((0.0, 3.5));
        assert_eq!(chosen(&s), "b d e");
        s.changed(vec![Change::Gone("b".into()), Change::Is(entries(&["cc"]).remove(0))]);
        assert_eq!(chosen(&s), "d e", "now a c cc d e");
        s.key(vk::ESCAPE, NONE);
        assert_eq!((chosen(&s).as_str(), s.frame()), ("", None));
        drag(&mut s, 0.2, NONE);
        s.drag((0.0, -3.0));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("a", "a"));
    }

    #[test]
    fn what_is_chosen_stays_so_in_any_order_and_whatever_is_gone() {
        for (listed, expected) in [
            ("a b c d e", "a c d"),
            ("e d c b a", "d c a"),
            ("aa b c cc d e", "c d"),
            ("a b cc d", "a d"),
            ("d a c", "d a c"),
            ("b e", ""),
        ] {
            let mut s = state(&["a", "b", "c", "d", "e"]);
            for row in [0, 2, 3] {
                s.press(&Target::Row(row), 1, CTRL);
            }
            s.entries[2].counted = Counted::Done;
            s.entries[2].size = 7;
            s.listed(Ok(entries(&listed.split(' ').collect::<Vec<_>>())));
            assert_eq!(chosen(&s), expected, "{listed}");
            assert!(s.entries.iter().all(|entry| (entry.size == 7) == (entry.name == "c")), "{listed}");
        }
    }

    #[test]
    fn what_is_chosen_and_the_rows_in_sight_stay_when_the_folder_changes() {
        let mut s = state(&["b", "c", "d", "e", "f", "g"]);
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(4), 1, CTRL);
        s.scroll_by(2.25 * ROW, false);
        let to = entries(&["ff"]).remove(0);
        s.changed(vec![Change::Is(entries(&["a"]).remove(0)), Change::Renamed { from: "f".into(), to }]);
        assert_eq!((chosen(&s).as_str(), name(&s), s.entries[s.in_view().start].name.as_str()), ("c ff", "ff", "d"));
        assert_eq!(s.scroll, 3.25 * ROW, "to the pixel");
        s.refresh();
        s.listed(Ok(entries(&["a", "c", "d", "ff"])));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("c ff", "ff"));
        s.changed(vec![Change::Gone("ff".into())]);
        assert_eq!((chosen(&s).as_str(), name(&s)), ("c", "d"), "what took its place is not chosen by itself");
        s.changed(["a", "c", "d"].map(|name| Change::Gone(name.into())).into());
        assert_eq!((s.cursor, s.scroll, s.chosen), (None, 0.0, Chosen::default()));

        let mut s = state(&["b", "c", "d", "e"]);
        s.changed(vec![Change::Is(entries(&["a"]).remove(0))]);
        assert_eq!(s.scroll, 0.0, "at the top, what is new there shows");
    }

    #[test]
    fn a_row_that_moved_under_the_pointer_does_not_open() {
        let mut s = state(&["b.txt", "c.txt"]);
        s.press(&Target::Row(0), 1, NONE);
        s.changed(vec![Change::Is(entries(&["a.txt"]).remove(0))]);
        assert_eq!(s.press(&Target::Row(0), 2, NONE), None);
        assert_eq!(chosen(&s), "a.txt");
    }

    #[test]
    fn names_that_are_not_unicode_are_told_apart_and_open() {
        use std::os::windows::ffi::OsStringExt;
        let half = |last: char| OsString::from_wide(&[0xD83C, last as u16]);
        let mut s = State::new(r"C:\work".into());
        s.listed(Ok(['a', 'b'].map(|last| Entry::new(half(last), last == 'b', 0, 0, false)).into()));
        assert_eq!(s.press(&Target::Row(0), 1, NONE), None);
        assert_eq!(s.press(&Target::Row(0), 2, NONE), Some(Ask::Open(Path::new(r"C:\work").join(half('a')))));
        s.key(vk::END, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read));
        assert_eq!(s.here(), Path::new(r"C:\work").join(half('b')));
        s.listed(Ok(Vec::new()));
        s.key(vk::BACKSPACE, NONE);
        s.listed(Ok(['a', 'b'].map(|last| Entry::new(half(last), last == 'b', 0, 0, false)).into()));
        assert_eq!(s.cursor, Some(1));
    }

    #[test]
    fn going_up_lands_on_the_folder_just_left() {
        let mut s = state(&["a", "b", "c", "d", "e.txt"]);
        s.key(vk::END, NONE);
        s.key(vk::UP, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read));
        assert_eq!(s.here(), Path::new(r"C:\work\d"));
        assert_eq!(s.key(vk::ENTER, NONE), None, "the rows are still the old folder's");
        s.listed(Ok(Vec::new()));
        assert_eq!(s.key(vk::BACKSPACE, NONE), Some(Ask::Read));
        s.listed(Ok(entries(&["a", "b", "c", "d", "e.txt"])));
        assert_eq!((name(&s), s.scroll), ("d", ROW), "and in sight");
        assert_eq!(s.key(vk::LEFT, ALT), Some(Ask::Read));
        assert_eq!(s.here(), Path::new(r"C:\work\d"));
    }

    #[test]
    fn the_cursor_stays_with_its_entry_when_the_folder_changes() {
        let mut s = state(&["a", "c", "e.txt"]);
        s.press(&Target::Row(1), 1, NONE);
        s.refresh();
        s.listed(Ok(entries(&["a", "b", "c", "e.txt"])));
        assert_eq!(name(&s), "c");
        s.refresh();
        s.listed(Ok(entries(&["a", "b"])));
        assert_eq!(name(&s), "b", "gone: what is nearest");
        s.refresh();
        s.listed(Err("This folder is gone".into()));
        assert_eq!((s.cursor, s.entries.len()), (None, 0));
        s.key(vk::DOWN, NONE);
        assert_eq!(s.cursor, None);
    }

    #[test]
    fn files_open_and_only_the_second_click_does_it() {
        let mut s = state(&["a", "e.txt"]);
        assert_eq!(s.press(&Target::Row(1), 1, NONE), None);
        assert_eq!(s.press(&Target::Row(1), 2, NONE), Some(Ask::Open(r"C:\work\e.txt".into())));
        assert_eq!(s.press(&Target::Row(1), 3, NONE), None);
    }

    #[test]
    fn typing_goes_to_names() {
        let mut s = state(&["bar", "baz", "bob", "x.txt"]);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (ch, ms, expected) in [('b', 0, "bar"), ('b', 100, "baz"), ('b', 200, "bob"), ('b', 300, "bar")] {
            s.type_char(ch, at(ms));
            assert_eq!(name(&s), expected);
        }
        for (ch, ms, expected) in [('b', 5000, "baz"), ('o', 5100, "bob"), ('q', 5200, "bob"), ('x', 9000, "x.txt")] {
            s.type_char(ch, at(ms));
            assert_eq!(name(&s), expected);
        }
    }

    #[test]
    fn paths_split_into_folders_to_go_to() {
        let of = |path: &str| State::new(path.into()).crumbs();
        let local = of(r"C:\Users\me");
        assert_eq!(local[0], ("C:".into(), r"C:\".into()));
        assert_eq!(local[2], ("me".into(), r"C:\Users\me".into()));
        let server = of(r"\\nas\films\new");
        assert_eq!(server[0], (r"nas\films".into(), r"\\nas\films\".into()));
        assert_eq!(server.len(), 2);
        assert_eq!(State::new(r"C:\".into()).title(), "C:");
    }

    #[test]
    fn scrolling_stops_at_the_ends() {
        let mut s = state(&["a", "b", "c", "d", "e"]);
        s.scroll_by(-3.0, false);
        assert_eq!(s.scroll, 0.0);
        s.scroll_by(f64::MAX, false);
        assert_eq!((s.scroll, s.in_view()), (2.0 * ROW, 2..5));
        s.scroll_by(-1.0, false);
        assert_eq!(s.in_view(), 1..5, "parts of rows count");
        s.fit(9.0 * ROW as f32);
        assert_eq!((s.scroll, s.in_view()), (0.0, 0..5));
    }

    #[test]
    fn a_glide_ends_where_it_goes_and_only_where_motion_is_wanted() {
        let mut s = state(&["a", "b", "c", "d", "e", "f"]);
        s.scroll_by(ROW, true);
        assert!(!s.is_gliding() && s.scroll == ROW, "motion is off");
        s.glides = true;
        s.scroll_by(ROW, true);
        s.glide(0.016);
        assert!(s.is_gliding() && s.scroll > ROW && s.scroll < 2.0 * ROW);
        s.scroll_by(ROW, true);
        for _ in 0..60 {
            s.glide(0.016);
        }
        assert_eq!((s.scroll, s.is_gliding()), (3.0 * ROW, false), "two notches go twice as far");
        s.scroll_by(-3.0 * ROW, true);
        s.key(vk::END, NONE);
        assert_eq!((s.scroll, s.is_gliding()), (3.0 * ROW, false), "a key is there at once");
    }

    #[test]
    fn a_folder_in_parts_can_be_used_before_it_is_complete() {
        let mut s = state(&["a", "z"]);
        s.key(vk::END, NONE);
        s.key(vk::ENTER, NONE);
        s.listed(Ok(Vec::new()));
        s.key(vk::BACKSPACE, NONE);
        assert!(s.is_arriving());
        s.part(entries(&["b", "c", "d", "e"]));
        assert!(s.partial && !s.is_arriving() && s.cursor.is_none());
        s.part(entries(&["b", "c", "d", "e", "z"]));
        assert_eq!((name(&s), chosen(&s).as_str(), s.scroll), ("z", "z", 2.0 * ROW), "found once it is there");
        s.press(&Target::Row(1), 1, NONE);
        s.listed(Ok(entries(&["a", "b", "c", "d", "e", "z"])));
        assert_eq!((name(&s), chosen(&s).as_str(), s.partial), ("c", "c", false), "but the user has gone on");

        s.key(vk::BACKSPACE, NONE);
        s.part(entries(&["b", "c"]));
        assert_eq!(s.key(vk::HOME, NONE), None);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read), "opens at once");
        assert_eq!(s.here(), Path::new(r"C:\b"));
    }

    #[test]
    fn arrows_go_through_the_grid_as_it_looks() {
        let names: Vec<String> = (10..21).map(|i| format!("{i}")).collect();
        let mut s = state(&names.iter().map(String::as_str).collect::<Vec<_>>());
        // Four beside one another, and three in the last line.
        s.widen(4.5 * TILE.0);
        s.fit(2.0 * TILE.1);
        s.key(vk::TWO, Modifiers { shift: true, ..CTRL });
        let steps = [
            (vk::RIGHT, "10"),
            (vk::RIGHT, "11"),
            (vk::DOWN, "15"),
            (vk::DOWN, "19"),
            (vk::DOWN, "19"),
            (vk::UP, "15"),
            (vk::LEFT, "14"),
            (vk::LEFT, "13"),
            (vk::UP, "13"),
            (vk::PAGE_DOWN, "17"),
            (vk::DOWN, "20"),
            (vk::RIGHT, "20"),
            (vk::HOME, "10"),
            (vk::LEFT, "10"),
        ];
        for (i, (key, expected)) in steps.into_iter().enumerate() {
            s.key(key, NONE);
            assert_eq!(name(&s), expected, "step {i}");
        }
        assert_eq!((s.end(), s.in_view()), (f64::from(TILE.1), 0..8));
        s.key(vk::RIGHT, SHIFT);
        s.key(vk::DOWN, SHIFT);
        assert_eq!(chosen(&s), "10 11 12 13 14 15", "a range is as they are read");
    }

    #[test]
    fn a_frame_takes_the_tiles_it_touches() {
        let mut s = state(&["0", "1", "2", "3", "4", "5", "6"]);
        s.widen(3.0 * TILE.0);
        s.fit(1000.0);
        s.press(&Target::Kind, 1, NONE);
        s.hold((TILE.0 * 1.5, 0.5), NONE);
        s.drag((TILE.0 * 2.5, 1.5));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("1 2 4 5", "5"));
        s.drag((TILE.0 * 0.5, 0.6));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("0 1", "0"));
    }

    #[test]
    fn what_is_at_the_top_stays_there_in_another_view_and_width() {
        let names: Vec<String> = (100..400).map(|i| format!("{i}")).collect();
        let mut s = state(&names.iter().map(String::as_str).collect::<Vec<_>>());
        s.widen(5.0 * TILE.0);
        s.scroll_to(100.0 * ROW);
        s.press(&Target::Kind, 1, NONE);
        assert_eq!((s.across(), s.in_view().start), (5, 100));
        s.widen(4.0 * TILE.0);
        assert_eq!((s.across(), s.in_view().start), (4, 100));
        // Five new ones above push it on by one line.
        let new = |i: usize| Change::Is(Entry::new(format!("0{i}").into(), true, 0, 0, false));
        s.changed((0..5).map(new).collect());
        assert!(s.entries[s.in_view()].iter().any(|entry| entry.name == "200"));
        s.press(&Target::Kind, 1, NONE);
        assert_eq!(s.across(), 1);
        assert!(s.entries[s.in_view().start].name.as_str() >= "195");
    }

    #[test]
    fn pictures_of_files_are_for_the_grid_and_those_in_sight_stay_when_there_are_many() {
        let mut s = state(&["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.exe"]);
        s.entries
            .iter_mut()
            .for_each(|entry| (entry.pictured, entry.own_icon) = (entry.name != "e.exe", entry.name == "e.exe"));
        s.widen(2.0 * TILE.0);
        s.fit(2.0 * TILE.1);
        assert_eq!(s.icons_to_find()[1], [], "rows have none");
        s.press(&Target::Kind, 1, NONE);
        let count = |s: &mut State| s.icons_to_find().map(|names| names.len());
        assert_eq!(count(&mut s), [0, 4]);
        let large = Picture::new(1024, vec![1; 4 << 20], None);
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
            s.icon_found(Path::new(r"C:\work"), name.as_ref(), s.entries[0].modified, Some(large.clone()));
        }
        assert_eq!(count(&mut s), [0, 0], "too much, but all of it is seen");
        s.key(vk::END, NONE);
        s.scroll_to(s.end());
        assert_eq!(count(&mut s), [1, 0]);
        assert!(s.icon(&s.entries[2]).is_some() && !s.icons.contains_key(OsStr::new("a.jpg")));
        s.config.view.thumbnails = false;
        assert!(s.icon(&s.entries[2]).is_none());
    }

    #[test]
    fn icons_are_looked_for_once_and_only_in_sight() {
        let mut s = State::new(r"C:\work".into());
        s.fit(2.0 * ROW as f32);
        let program = |name: &str, modified| {
            let mut entry = Entry::new(name.into(), false, 0, modified, false);
            entry.own_icon = true;
            entry
        };
        let names = |s: &mut State| s.icons_to_find()[0].iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
        s.listed(Ok(["a", "b", "c", "d"].map(|name| program(name, 1)).into()));
        assert_eq!(names(&mut s), ["a", "b"]);
        assert!(names(&mut s).is_empty());
        s.scroll_by(1.5 * ROW, false);
        assert_eq!(names(&mut s), ["c", "d"], "b is asked for already");
        let (here, picture) = (Path::new(r"C:\work"), Picture::new(1, vec![1; 4], None));
        s.icon_found(Path::new(r"C:\other"), "b".as_ref(), 1, Some(picture.clone()));
        assert!(s.icon(&s.entries[1]).is_none());
        s.icon_found(here, "b".as_ref(), 1, Some(picture.clone()));
        assert_eq!(s.icon(&s.entries[1]), Some(&picture));
        s.changed(vec![Change::Is(program("b", 2))]);
        assert_eq!(names(&mut s), ["b"], "it has changed");
        assert_eq!(s.icon(&s.entries[1]), Some(&picture), "and keeps its old one until then");
        s.icon_found(here, "b".as_ref(), 1, None);
        assert_eq!(s.icon(&s.entries[1]), Some(&picture), "an answer from before");
        s.icon_found(here, "b".as_ref(), 2, None);
        assert_eq!(s.icon(&s.entries[1]), None);
        s.go(r"C:\next".into());
        assert!(names(&mut s).is_empty(), "these are the old folder's");
    }

    #[test]
    fn folders_are_counted_when_asked_and_forgotten_when_they_change() {
        let mut s = state(&["a", "b", "c", "x.txt"]);
        let here = PathBuf::from(r"C:\work");
        let count = |bytes| Count { bytes, missed: false };
        s.press(&Target::Row(3), 1, NONE);
        assert_eq!(s.key(vk::I, CTRL), None, "a file's size is known");
        s.press(&Target::Row(0), 1, SHIFT);
        assert_eq!(s.chosen.uncounted, 3);
        assert_eq!(s.key(vk::I, CTRL), Some(Ask::Count(vec!["a".into(), "b".into(), "c".into()])));
        s.counted(&here, "a".as_ref(), count(5), false);
        assert_eq!((s.chosen.bytes, s.chosen.counting, s.chosen.uncounted), (5, 3, 0));
        s.counted(&here, "a".as_ref(), count(7), true);
        s.counted(&here, "b".as_ref(), Count { bytes: 1, missed: true }, true);
        assert_eq!((s.chosen.bytes, s.chosen.counting, s.chosen.partly), (8, 1, 1));
        s.refresh();
        s.listed(Ok(entries(&["a", "b", "c", "x.txt"])));
        assert_eq!((s.chosen.bytes, s.chosen.counting), (8, 1), "reading again forgets nothing");
        s.changed(vec![Change::Is(entries(&["c"]).remove(0))]);
        s.counted(&here, "c".as_ref(), count(100), true);
        assert_eq!((s.chosen.bytes, s.chosen.uncounted), (8, 1), "it changed while it was counted");
        assert_eq!(s.press(&Target::Count, 1, NONE), Some(Ask::Count(vec!["b".into(), "c".into()])));
        s.press(&Target::Row(1), 1, NONE);
        assert_eq!(s.key(vk::I, CTRL), Some(Ask::Count(vec!["b".into()])), "one count at a time");
        assert_eq!(s.entries[2].counted, Counted::No);
        s.counted(Path::new(r"C:\"), "b".as_ref(), count(100), true);
        assert_eq!(s.chosen.bytes, 0, "another folder's");
    }

    fn type_text(s: &mut State, text: &str) -> Vec<Ask> {
        text.chars().filter_map(|ch| s.type_char(ch, Instant::now())).collect()
    }

    fn offers(s: &State) -> Vec<&str> {
        s.typing.as_ref().unwrap().offers.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_typed_path_is_completed_folder_by_folder() {
        let mut s = state(&["a"]);
        s.key(vk::L, CTRL);
        assert_eq!(s.typing.as_ref().unwrap().text, r"C:\work");
        assert_eq!(type_text(&mut s, r"C:\pro"), [Ask::Folders("".into()), Ask::Folders(r"C:\".into())]);
        s.offered("", vec!["C:ut".into()]);
        assert!(offers(&s).is_empty(), "too late");
        s.offered(r"C:\", ["Data", "Program Files", "ProgramData"].map(String::from).into());
        assert_eq!(offers(&s), ["Program Files", "ProgramData"]);
        assert_eq!(type_text(&mut s, "gramd"), []);
        assert_eq!(offers(&s), ["ProgramData"]);
        assert_eq!(s.key(vk::TAB, NONE), Some(Ask::Folders(r"C:\ProgramData\".into())));
        s.offered(r"C:\ProgramData\", vec!["x".into(), "y".into()]);
        assert_eq!(s.typing.as_ref().unwrap().text, r"C:\ProgramData\");
        for expected in [Some(0), Some(1), None, Some(0)] {
            s.key(vk::DOWN, NONE);
            assert_eq!(s.typing.as_ref().unwrap().offer, expected);
        }
        s.key(vk::UP, NONE);
        s.key(vk::UP, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Find(r"C:\ProgramData\y".into())));
        assert_eq!((s.here(), chosen(&s).as_str()), (Path::new(r"C:\work"), ""), "and the list hears no keys");
        assert_eq!(s.press(&Target::Offer(0), 1, NONE), Some(Ask::Find(r"C:\ProgramData\x".into())));
        s.key(vk::ESCAPE, NONE);
        assert!(s.typing.is_none());
    }

    #[test]
    fn a_typed_path_leads_to_its_folder_or_says_why_not() {
        let mut s = state(&["a", "b.txt"]);
        let found = |folder: &str, name: Option<&str>| Ok(Found { folder: folder.into(), name: name.map(Into::into) });
        let seek = |s: &mut State, text: &str| {
            s.key(vk::D, ALT);
            type_text(s, text);
            assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Find(text.into())));
        };
        seek(&mut s, "x");
        assert_eq!(s.found("x", Err("nothing".into())), None);
        assert!(s.typing.is_some() && s.notice.as_deref() == Some("nothing"));
        seek(&mut s, "b.txt");
        assert_eq!(s.found("x", found(r"D:\", None)), None, "an answer to an earlier one");
        assert_eq!(s.found("b.txt", found(r"C:\work", Some("b.txt"))), None);
        assert_eq!((name(&s), s.typing.is_none()), ("b.txt", true), "here already");
        seek(&mut s, r"D:\f\new.txt");
        assert_eq!(s.found(r"D:\f\new.txt", found(r"D:\f", Some("new.txt"))), Some(Ask::Read));
        s.listed(Ok(entries(&["a", "new.txt"])));
        assert_eq!((s.here(), name(&s)), (Path::new(r"D:\f"), "new.txt"));
        seek(&mut s, "a");
        s.key(vk::ESCAPE, NONE);
        assert_eq!(s.found("a", found(r"D:\f\a", None)), None, "given up");
        seek(&mut s, "a");
        s.key(vk::LEFT, ALT);
        assert_eq!((s.here(), s.typing.is_none()), (Path::new(r"C:\work"), true));
    }
}
