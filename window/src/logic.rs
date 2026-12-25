//! What the window shows and what keys, clicks and news do to it. Pure: anything to be done outside comes back as an
//! `Ask`.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use files_core::changes::{Change, Mark, apply};
use files_core::config::Config;
use files_core::entry::{Column, Entry, Order, starting_with};
use files_core::history::{History, Step};
use files_services::Place;
use mochi_ui::edit::Modifiers;

/// Letters typed closer together than this look for one name.
const TYPING: Duration = Duration::from_millis(900);
/// How far the pointer moves with the button down before it drags a frame, DIPs. As in Mochi Tune.
const DRAG: f32 = 4.0;

mod vk {
    pub const BACKSPACE: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESCAPE: u16 = 0x1B;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const A: u16 = 0x41;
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
    /// The list where it has no rows.
    Space,
}

/// A point in the list: DIPs from its left, and rows from the first entry's top, whatever is in sight.
pub type Spot = (f32, f32);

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
    pub folders: usize,
    /// Of the files.
    pub bytes: u64,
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
    /// Where a range chosen with Shift begins.
    anchor: Option<usize>,
    /// Counts the entries that are `Entry::chosen`.
    pub chosen: Chosen,
    hold: Option<Hold>,
    /// The first row in sight.
    pub top: usize,
    /// Rows that fit.
    pub visible: usize,
    pub places: Vec<Place>,
    /// Where the keyboard is among the places.
    pub place: usize,
    pub area: Area,
    pub config: Config,
    /// The folder being read is another one than that of `entries`.
    arriving: bool,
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
            history: History::new(folder),
            order: Order::default(),
            entries: Vec::new(),
            problem: None,
            notice: None,
            reading: true,
            cursor: None,
            anchor: None,
            chosen: Chosen::default(),
            hold: None,
            top: 0,
            visible: 1,
            places: Vec::new(),
            place: 0,
            area: Area::default(),
            config: Config::default(),
            arriving: true,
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
        moved.then(|| self.arrive(name))
    }

    fn arrive(&mut self, wanted: Option<OsString>) -> Ask {
        self.arriving = true;
        self.wanted = wanted;
        self.bring = true;
        self.hold = None;
        self.choose_none();
        self.cursor = None;
        self.anchor = None;
        self.top = 0;
        self.area = Area::List;
        self.reading = true;
        Ask::Read
    }

    /// Reads the folder again. The cursor and what is chosen stay on their entries.
    pub fn refresh(&mut self) -> Ask {
        self.reading = true;
        Ask::Read
    }

    /// The folder has been read, for the first time or again.
    pub fn listed(&mut self, entries: Result<Vec<Entry>, String>) {
        self.reading = false;
        let bring = std::mem::take(&mut self.bring) || self.cursor.is_some_and(|cursor| self.in_sight(cursor));
        let (entries, problem) = match entries {
            Ok(entries) => (entries, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        self.problem = problem;
        let old = std::mem::replace(&mut self.entries, entries);
        if std::mem::take(&mut self.arriving) {
            self.cursor = self.wanted.take().and_then(|name| self.position(&name));
            self.anchor = self.cursor;
            if let Some(cursor) = self.cursor {
                self.entries[cursor].chosen = true;
            }
        } else {
            let chosen: HashMap<&OsStr, &Entry> =
                old.iter().filter(|e| e.chosen || e.kept).map(|entry| (entry.file_name(), entry)).collect();
            if !chosen.is_empty() {
                for entry in &mut self.entries {
                    if let Some(before) = chosen.get(entry.file_name()) {
                        (entry.chosen, entry.kept) = (before.chosen, before.kept);
                    }
                }
            }
            let found = |mark: Option<usize>| self.position(old.get(mark?)?.file_name());
            let (cursor, anchor) = (found(self.cursor), found(self.anchor));
            // Its entry was deleted or renamed: the one that took its place.
            let beside = || Some(self.cursor?.min(self.entries.len().checked_sub(1)?));
            (self.cursor, self.anchor) = (cursor.or_else(beside), anchor);
        }
        self.settle();
        if bring {
            self.reveal();
        }
    }

    /// The folder shown has changed. Nothing in sight moves more than it must.
    pub fn changed(&mut self, changes: Vec<Change>) {
        let mark = |index: Option<usize>| index.map(Mark::on_entry);
        // At the very top, what is new there is to be seen.
        let top = (self.top > 0).then(|| Mark::at_place(self.top));
        let marks = [mark(self.cursor), mark(self.anchor), top];
        let mut kept: Vec<Mark> = marks.into_iter().flatten().collect();
        apply(&mut self.entries, changes, self.order, &mut kept);
        let last = self.entries.len().checked_sub(1);
        let mut kept = kept.into_iter();
        let [cursor, anchor, top] = marks.map(|mark| mark.and_then(|_| Some(kept.next()?.index.min(last?))));
        (self.cursor, self.anchor) = (cursor, anchor);
        self.top = top.unwrap_or(0);
        self.settle();
    }

    /// Brings what depends on the entries up to date with them.
    fn settle(&mut self) {
        self.top = self.top.min(self.last_top());
        if self.frame().is_some() {
            self.choose_framed();
        }
        self.tally();
    }

    fn position(&self, name: &OsStr) -> Option<usize> {
        self.entries.iter().position(|entry| entry.file_name() == name)
    }

    fn tally(&mut self) {
        let mut chosen = Chosen::default();
        for entry in self.entries.iter().filter(|entry| entry.chosen) {
            chosen.count += 1;
            chosen.folders += usize::from(entry.folder);
            chosen.bytes += entry.size;
        }
        self.chosen = chosen;
    }

    fn choose_none(&mut self) {
        if self.chosen.count > 0 {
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
        let index = index.min(last);
        let from = self.anchor.or(self.cursor).filter(|_| held.shift).unwrap_or(index).min(last);
        if !held.ctrl {
            self.choose_none();
        }
        self.entries[from.min(index)..=from.max(index)].iter_mut().for_each(|entry| entry.chosen = true);
        self.anchor = Some(from);
        self.cursor = Some(index);
        self.tally();
    }

    /// The left button is held down at `at`, after `press`.
    pub fn hold(&mut self, at: Spot, held: Modifiers) {
        self.hold = Some(Hold { from: at, to: at, add: held.ctrl || held.shift, framing: false });
    }

    pub fn is_held(&self) -> bool {
        self.hold.is_some()
    }

    /// The pointer moved to `at` with the button down. False when that changes nothing.
    pub fn drag(&mut self, at: Spot) -> bool {
        let row = *self.config.view.row_height.get_ref();
        let Some(hold) = &mut self.hold else { return false };
        hold.to = at;
        if !hold.framing {
            let (x, y) = (at.0 - hold.from.0, (at.1 - hold.from.1) * row);
            if x.abs().max(y.abs()) < DRAG {
                return false;
            }
            hold.framing = true;
            let add = hold.add;
            self.entries.iter_mut().for_each(|entry| entry.kept = add && entry.chosen);
            self.anchor = Some(hold.from.1 as usize).filter(|&from| from < self.entries.len());
        }
        self.choose_framed();
        self.tally();
        if let Some(last) = self.entries.len().checked_sub(1) {
            self.cursor = Some((at.1.max(0.0) as usize).min(last));
        }
        true
    }

    /// The corners of the frame being dragged.
    pub fn frame(&self) -> Option<(Spot, Spot)> {
        self.hold.filter(|hold| hold.framing).map(|hold| (hold.from, hold.to))
    }

    fn choose_framed(&mut self) {
        let Some(((_, from), (_, to))) = self.frame() else { return };
        let taken = from.min(to).floor() as usize..from.max(to).ceil() as usize;
        for (i, entry) in self.entries.iter_mut().enumerate() {
            entry.chosen = entry.kept || taken.contains(&i);
        }
    }

    /// The button is up, or something took the pointer away. What the frame took in stays chosen.
    pub fn let_go(&mut self) {
        self.hold = None;
    }

    fn cancel_frame(&mut self) {
        self.hold = None;
        self.entries.iter_mut().for_each(|entry| entry.chosen = entry.kept);
        self.tally();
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

    fn in_sight(&self, index: usize) -> bool {
        (self.top..self.top + self.visible).contains(&index)
    }

    fn reveal(&mut self) {
        let Some(cursor) = self.cursor else { return };
        self.top = self.top.clamp((cursor + 1).saturating_sub(self.visible), cursor);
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

    fn open(&mut self, index: usize) -> Option<Ask> {
        // Until the folder is read, the rows are those of the one before.
        let entry = self.entries.get(index).filter(|_| !self.reading)?;
        let path = self.here().join(entry.file_name());
        if entry.folder { self.go(path) } else { Some(Ask::Open(path)) }
    }

    /// The left button came down on `target`, for the `clicks`th time in a row.
    pub fn press(&mut self, target: &Target, clicks: u8, held: Modifiers) -> Option<Ask> {
        self.notice = None;
        match target {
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
            Target::Step(step) => self.step(*step),
            Target::Crumb(path) => self.go(path.clone()),
            Target::Place(index) => {
                let path = self.places.get(*index)?.path.clone();
                self.go(path)
            }
            Target::Column(column) => {
                self.order = self.order.clicked(*column);
                self.bring = true;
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
            (vk::ESCAPE, _) => {
                if self.frame().is_some() {
                    self.cancel_frame()
                } else {
                    self.choose_none()
                }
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
                    vk::ENTER => return self.press(&Target::Place(self.place), 1, held),
                    _ => {}
                }
            }
            Area::List => {
                let page = self.visible.saturating_sub(1).max(1);
                match (key, self.cursor) {
                    (vk::ENTER, Some(cursor)) => return self.open(cursor),
                    (vk::HOME, _) | (vk::UP | vk::DOWN | vk::PAGE_UP | vk::PAGE_DOWN, None) => self.put(0, held),
                    (vk::END, _) => self.put(usize::MAX, held),
                    (vk::UP, Some(cursor)) => self.put(cursor.saturating_sub(1), held),
                    (vk::DOWN, Some(cursor)) => self.put(cursor + 1, held),
                    (vk::PAGE_UP, Some(cursor)) => self.put(cursor.saturating_sub(page), held),
                    (vk::PAGE_DOWN, Some(cursor)) => self.put(cursor + page, held),
                    _ => {}
                }
            }
        }
        None
    }

    /// A character typed at `now`: goes to the next name that starts with what was typed. A space that belongs to no
    /// name chooses the entry under the cursor, or no longer.
    pub fn type_char(&mut self, ch: char, now: Instant) {
        if ch.is_control() {
            return;
        }
        if self.typed_at.is_none_or(|at| now.duration_since(at) > TYPING) {
            self.typed.clear();
        }
        if ch == ' ' && self.typed.is_empty() {
            if let (Area::List, Some(cursor)) = (self.area, self.cursor) {
                self.toggle(cursor);
            }
            return;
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect()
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
        s.type_char(' ', start + Duration::from_secs(5));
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
            s.hold((50.0, from), held);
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
    fn what_is_chosen_and_the_rows_in_sight_stay_when_the_folder_changes() {
        let mut s = state(&["b", "c", "d", "e", "f", "g"]);
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(4), 1, CTRL);
        s.scroll(2);
        let to = entries(&["ff"]).remove(0);
        s.changed(vec![Change::Is(entries(&["a"]).remove(0)), Change::Renamed { from: "f".into(), to }]);
        assert_eq!((chosen(&s).as_str(), name(&s), s.entries[s.top].name.as_str()), ("c ff", "ff", "d"));
        s.refresh();
        s.listed(Ok(entries(&["a", "c", "d", "ff"])));
        assert_eq!((chosen(&s).as_str(), name(&s)), ("c ff", "ff"));
        s.changed(vec![Change::Gone("ff".into())]);
        assert_eq!((chosen(&s).as_str(), name(&s)), ("c", "d"), "what took its place is not chosen by itself");
        s.changed(["a", "c", "d"].map(|name| Change::Gone(name.into())).into());
        assert_eq!((s.cursor, s.top, s.chosen), (None, 0, Chosen::default()));

        let mut s = state(&["b", "c", "d", "e"]);
        s.changed(vec![Change::Is(entries(&["a"]).remove(0))]);
        assert_eq!(s.top, 0, "at the top, what is new there shows");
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
        assert_eq!((name(&s), s.top), ("d", 1), "and in sight");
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
        s.scroll(-3);
        assert_eq!(s.top, 0);
        s.scroll(isize::MAX);
        assert_eq!(s.top, 2);
        s.fit(9);
        assert_eq!(s.top, 0);
    }
}
