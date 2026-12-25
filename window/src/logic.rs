//! What the window shows and what keys, clicks and news do to it. Pure: anything to be done outside comes back as an
//! `Ask`.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use files_core::config::Config;
use files_core::entry::{Column, Entry, Order, starting_with};
use files_core::history::{History, Step};
use files_services::Place;
use mochi_ui::edit::Modifiers;

/// Letters typed closer together than this look for one name.
const TYPING: Duration = Duration::from_millis(900);

mod vk {
    pub const BACKSPACE: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const F5: u16 = 0x74;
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
    /// By its index in `State::places`.
    Place(usize),
    /// By its index in `State::entries`.
    Row(usize),
}

/// What the window is to have done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Read `State::here` in `State::order`.
    Read,
    /// Open a file with its program.
    Open(PathBuf),
}

#[derive(Clone, Debug)]
pub struct State {
    history: History,
    pub order: Order,
    pub entries: Vec<Entry>,
    /// Why there is nothing to show.
    pub problem: Option<String>,
    /// Something that went wrong beside the list; the next key or click takes it away.
    pub notice: Option<String>,
    /// The entries shown are not those of `here` in `order` yet.
    pub reading: bool,
    pub cursor: Option<usize>,
    /// The first row in sight.
    pub top: usize,
    /// Rows that fit.
    pub visible: usize,
    pub places: Vec<Place>,
    /// Where the keyboard is among the places.
    pub place: usize,
    pub area: Area,
    pub config: Config,
    /// The name to put the cursor on once the folder is read.
    wanted: Option<String>,
    typed: String,
    typed_at: Option<Instant>,
}

impl State {
    /// Showing `folder`, which is still to be read.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            history: History::new(folder),
            order: Order::default(),
            entries: Vec::new(),
            problem: None,
            notice: None,
            reading: true,
            cursor: None,
            top: 0,
            visible: 1,
            places: Vec::new(),
            place: 0,
            area: Area::default(),
            config: Config::default(),
            wanted: None,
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
        let name = left.then(|| Some(from.file_name()?.to_string_lossy().into_owned())).flatten();
        moved.then(|| self.arrive(name))
    }

    fn arrive(&mut self, wanted: Option<String>) -> Ask {
        self.wanted = wanted;
        self.cursor = None;
        self.top = 0;
        self.area = Area::List;
        self.reading = true;
        Ask::Read
    }

    /// Reads the folder again, keeping the cursor on its entry.
    pub fn refresh(&mut self) -> Ask {
        if self.wanted.is_none() {
            self.wanted = self.cursor.and_then(|i| self.entries.get(i)).map(|entry| entry.name.clone());
        }
        self.reading = true;
        Ask::Read
    }

    /// The folder has been read.
    pub fn listed(&mut self, entries: Result<Vec<Entry>, String>) {
        self.reading = false;
        let wanted = self.wanted.take();
        let before = self.cursor;
        (self.entries, self.problem) = match entries {
            Ok(entries) => (entries, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        let found = wanted.as_ref().and_then(|name| self.entries.iter().position(|entry| entry.name == *name));
        // Its entry was deleted or renamed: the one that took its place.
        let beside = || Some(before?.min(self.entries.len().checked_sub(1)?));
        self.cursor = found.or_else(beside);
        self.top = self.top.min(self.last_top());
        if found.is_some() {
            self.reveal();
        }
    }

    pub fn set_config(&mut self, config: Config) -> Option<Ask> {
        let reads = config.view.hidden != self.config.view.hidden;
        self.config = config;
        reads.then(|| self.refresh())
    }

    /// Takes how many rows fit, after a change of size.
    pub fn fit(&mut self, visible: usize) {
        self.visible = visible.max(1);
        self.top = self.top.min(self.last_top());
    }

    fn last_top(&self) -> usize {
        self.entries.len().saturating_sub(self.visible)
    }

    pub fn scroll(&mut self, rows: isize) {
        self.top = self.top.saturating_add_signed(rows).min(self.last_top());
    }

    fn reveal(&mut self) {
        let Some(cursor) = self.cursor else { return };
        self.top = self.top.clamp((cursor + 1).saturating_sub(self.visible), cursor);
    }

    /// Puts the cursor on `index`, or the last entry before it.
    fn put(&mut self, index: usize) {
        self.cursor = self.entries.len().checked_sub(1).map(|last| index.min(last));
        self.reveal();
    }

    fn open(&mut self, index: usize) -> Option<Ask> {
        // Until the folder is read, the rows are those of the one before.
        let entry = self.entries.get(index).filter(|_| !self.reading)?;
        let path = self.here().join(&entry.name);
        if entry.folder { self.go(path) } else { Some(Ask::Open(path)) }
    }

    /// The left button came down on `target`, for the `clicks`th time in a row.
    pub fn press(&mut self, target: &Target, clicks: u8) -> Option<Ask> {
        self.notice = None;
        match target {
            Target::Row(index) => {
                self.area = Area::List;
                self.cursor = Some(*index);
                if clicks == 2 { self.open(*index) } else { None }
            }
            _ if clicks > 1 && !matches!(target, Target::Step(_) | Target::Column(_)) => None,
            Target::Step(step) => self.step(*step),
            Target::Crumb(path) => self.go(path.clone()),
            Target::Place(index) => {
                let path = self.places.get(*index)?.path.clone();
                self.go(path)
            }
            Target::Column(column) => {
                self.order = self.order.clicked(*column);
                Some(self.refresh())
            }
        }
    }

    pub fn key(&mut self, key: u16, held: Modifiers) -> Option<Ask> {
        self.notice = None;
        match (key, held.alt) {
            (vk::LEFT, true) => return self.step(Step::Back),
            (vk::RIGHT, true) => return self.step(Step::Forward),
            (vk::UP, true) | (vk::BACKSPACE, false) => return self.step(Step::Up),
            (vk::F5, _) => return Some(self.refresh()),
            (_, true) => return None,
            _ => {}
        }
        match self.area {
            _ if key == vk::TAB => {
                self.area = if self.area == Area::List && !self.places.is_empty() { Area::Places } else { Area::List };
                self.place = self.at_place().unwrap_or(self.place).min(self.places.len().saturating_sub(1));
            }
            Area::Places => {
                let last = self.places.len().saturating_sub(1);
                match key {
                    vk::UP => self.place = self.place.saturating_sub(1),
                    vk::DOWN => self.place = (self.place + 1).min(last),
                    vk::HOME => self.place = 0,
                    vk::END => self.place = last,
                    vk::ENTER => return self.press(&Target::Place(self.place), 1),
                    _ => {}
                }
            }
            Area::List => {
                let page = self.visible.saturating_sub(1).max(1);
                match (key, self.cursor) {
                    (vk::ENTER, Some(cursor)) => return self.open(cursor),
                    (vk::HOME, _) | (vk::UP | vk::DOWN | vk::PAGE_UP | vk::PAGE_DOWN, None) => self.put(0),
                    (vk::END, _) => self.put(usize::MAX),
                    (vk::UP, Some(cursor)) => self.put(cursor.saturating_sub(1)),
                    (vk::DOWN, Some(cursor)) => self.put(cursor + 1),
                    (vk::PAGE_UP, Some(cursor)) => self.put(cursor.saturating_sub(page)),
                    (vk::PAGE_DOWN, Some(cursor)) => self.put(cursor + page),
                    _ => {}
                }
            }
        }
        None
    }

    /// A character typed at `now`: goes to the next name that starts with what was typed.
    pub fn type_char(&mut self, ch: char, now: Instant) {
        if ch.is_control() || (ch == ' ' && self.typed.is_empty()) {
            return;
        }
        if self.typed_at.is_none_or(|at| now.duration_since(at) > TYPING) {
            self.typed.clear();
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
            self.put(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.to_string(), !name.contains('.'), 0, 0, false)).collect()
    }

    fn state(names: &[&str]) -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(3);
        state.listed(Ok(entries(names)));
        state
    }

    fn name(state: &State) -> &str {
        state.cursor.map_or("", |i| &state.entries[i].name)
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
        assert_eq!((name(&s), s.top), ("d", 1), "and in sight");
        assert_eq!(s.key(vk::LEFT, ALT), Some(Ask::Read));
        assert_eq!(s.here(), Path::new(r"C:\work\d"));
    }

    #[test]
    fn the_cursor_stays_with_its_entry_when_the_folder_changes() {
        let mut s = state(&["a", "c", "e.txt"]);
        s.press(&Target::Row(1), 1);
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
        assert_eq!(s.press(&Target::Row(1), 1), None);
        assert_eq!(s.press(&Target::Row(1), 2), Some(Ask::Open(r"C:\work\e.txt".into())));
        assert_eq!(s.press(&Target::Row(1), 3), None);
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
        s.scroll(-3);
        assert_eq!(s.top, 0);
        s.scroll(isize::MAX);
        assert_eq!(s.top, 2);
        s.fit(9);
        assert_eq!(s.top, 0);
    }
}
