//! The view in columns: the folders that hold the one in use at its left, each with the way to it chosen, and the folder
//! under the cursor at its right. The one in use is the `State` itself, as with tabs and panes; the others are kept in it
//! and hand their rows over when they are gone to.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use files_core::entry::Entry;
use files_core::views::Kind;
use mochi_ui::edit::Modifiers;

use super::{Ask, State};
use crate::view;

impl State {
    /// The folders shown beside this one, each with its place among the columns, from the left. That of this one is
    /// left out.
    pub fn neighbours(&self) -> impl Iterator<Item = (usize, &Self)> {
        let next = self.next.as_deref().map(|next| (self.near.len() + 1, next));
        self.near.iter().enumerate().chain(next)
    }

    /// Which column this folder is in.
    pub fn slot(&self) -> usize {
        self.near.len()
    }

    pub fn neighbour(&self, slot: usize) -> Option<&Self> {
        self.neighbours().find(|(at, _)| *at == slot).map(|(_, near)| near)
    }

    pub fn neighbour_mut(&mut self, slot: usize) -> Option<&mut Self> {
        let next = self.near.len() + 1;
        if slot == next { self.next.as_deref_mut() } else { self.near.get_mut(slot) }
    }

    pub fn neighbours_mut(&mut self) -> impl Iterator<Item = &mut Self> {
        self.near.iter_mut().chain(self.next.as_deref_mut())
    }

    /// The folder beside this one, or beside the other of two, whose read has the number `asked`.
    pub fn near_of(&mut self, asked: u64) -> Option<&mut Self> {
        let Self { near, next, other, .. } = self;
        let mine = near.iter_mut().chain(next.as_deref_mut()).find(|near| near.asked == asked);
        mine.or_else(|| other.as_deref_mut()?.near_of(asked))
    }

    /// Has the folders beside this one read again.
    pub(super) fn unask(&mut self) {
        self.neighbours_mut().for_each(|near| near.asked = 0);
    }

    /// Works out how wide the list is, and how many columns there is room for.
    pub(super) fn measure(&mut self) {
        let (fits, wide) = view::columns_in(self.whole);
        let other = std::mem::replace(&mut self.fits, fits) != fits;
        self.width = if self.kind == Kind::Columns { wide } else { self.whole };
        let (whole, width) = (self.whole, self.width);
        self.neighbours_mut().for_each(|near| (near.whole, near.width) = (whole, width));
        if other {
            // As many as fit now, whichever were in sight before.
            self.top = 0;
            self.lay(Vec::new());
        }
    }

    /// `path` as one of the columns, still to be read.
    fn column(&self, path: PathBuf) -> Self {
        let mut near = Self::new(path);
        near.order = self.view_of(near.here()).order;
        (near.kind, near.coming, near.leads) = (Kind::Columns, Kind::Columns, false);
        (near.whole, near.width, near.room) = (self.whole, self.width, self.room);
        (near.glides, near.config) = (self.glides, self.config.clone());
        near
    }

    /// The folder that is being left with its rows, as one of the columns.
    pub(super) fn leave(&mut self) -> Self {
        let mut left = self.column(self.of.clone());
        left.order = self.order;
        left.entries = std::mem::take(&mut self.entries);
        left.problem = self.problem.take();
        left.partial = self.partial;
        // One without rows is as good as unread.
        left.arriving = left.entries.is_empty();
        left.scroll_to(self.goal);
        left.forget_counts();
        left.choose_none();
        left
    }

    /// Takes the rows of the folder gone to from its column, if it had one, and lays the columns anew. `left` is the
    /// one just left.
    pub(super) fn enter(&mut self, left: Self) {
        let mut known: Vec<Self> = std::mem::take(&mut self.near);
        known.extend(self.next.take().map(|next| *next));
        known.push(left);
        let found = known.iter().position(|near| near.here() == self.here() && !near.arriving);
        if let Some(mut found) = found.map(|index| known.swap_remove(index)) {
            found.choose_none();
            self.entries = std::mem::take(&mut found.entries);
            self.problem = found.problem;
            self.partial = found.partial;
            self.of = self.here().to_path_buf();
            self.arriving = false;
            self.scroll_to(found.goal);
            if let Some(name) = self.wanted.take() {
                self.point_at(&name);
            }
        }
        self.lay(known);
    }

    /// Puts the folders that hold this one into columns, as many as there is room for, from those `known` or to be
    /// read. In any other view there are none.
    pub(super) fn lay(&mut self, mut known: Vec<Self>) {
        known.append(&mut self.near);
        known.extend(self.next.take().map(|next| *next));
        if self.leads && self.kind == Kind::Columns && self.coming == Kind::Columns {
            let mut above: Vec<PathBuf> = {
                let above = self.here().ancestors().filter(|above| !above.as_os_str().is_empty());
                above.map(Path::to_path_buf).collect()
            };
            above.reverse();
            let depth = above.len() - 1;
            // Columns stay where they are as long as there is one for this folder and one for the next.
            self.top = self.top.clamp((depth + 2).saturating_sub(self.fits).min(depth), depth);
            for pair in above[self.top..].windows(2) {
                let at = known.iter().position(|near| near.here() == pair[0]);
                let mut near = at.map_or_else(|| self.column(pair[0].clone()), |at| known.swap_remove(at));
                if let Some(name) = pair[1].file_name() {
                    near.point_at(name);
                }
                self.near.push(near);
            }
            let next = known.iter().position(|near| self.fits > 1 && near.here().parent() == Some(self.here()));
            self.next = next.map(|at| {
                let mut next = known.swap_remove(at);
                next.choose_none();
                next.cursor = None;
                Box::new(next)
            });
        }
        // Freed elsewhere.
        for mut near in known {
            self.tabs.spent.append(&mut near.entries);
        }
    }

    /// Chooses the entry `name` and nothing else, now or once it is there.
    fn point_at(&mut self, name: &OsStr) {
        let cursor = self.cursor.and_then(|cursor| self.entries.get(cursor));
        if self.chosen.count == 1 && cursor.is_some_and(|entry| entry.chosen && entry.file_name() == name) {
            return;
        }
        self.choose_none();
        self.cursor = None;
        match self.position(name).filter(|_| !self.arriving) {
            Some(index) => {
                self.choose(index, Modifiers::default());
                self.reveal();
            }
            None => self.wanted = Some(OsString::from(name)),
        }
    }

    /// The folder to be shown at the right of this one: the one under the cursor.
    fn ahead(&self) -> Option<PathBuf> {
        if self.kind != Kind::Columns || self.is_bin() || self.arriving || self.fits < 2 || self.chosen.count > 1 {
            return None;
        }
        let entry = self.entries.get(self.cursor?).filter(|entry| entry.folder)?;
        Some(self.here().join(entry.file_name()))
    }

    /// Takes the folder at the right away when the cursor has left it. Whether another is to be looked into, once the
    /// cursor rests: `look_ahead`.
    pub fn follow_cursor(&mut self) -> bool {
        let ahead = self.ahead();
        if ahead.is_some() && self.next.as_ref().map(|next| next.here()) == ahead.as_deref() {
            self.awaited = None;
            return false;
        }
        if let Some(mut next) = self.next.take() {
            self.tabs.spent.append(&mut next.entries);
        }
        let new = ahead.is_some() && ahead != self.awaited;
        self.awaited = ahead;
        new
    }

    /// The cursor has rested: shows the folder under it at the right, which is still to be read.
    pub fn look_ahead(&mut self) {
        if let Some(path) = self.awaited.take() {
            self.next = Some(Box::new(self.column(path)));
        }
    }

    /// Goes to the folder in the column `slot`.
    pub(super) fn visit(&mut self, slot: usize) -> Option<Ask> {
        let path = self.neighbour(slot)?.here().to_path_buf();
        self.go(path)
    }

    /// Goes into the folder at `index`, onto its first entry.
    pub(super) fn go_in(&mut self, index: usize) -> Option<Ask> {
        self.entries.get(index).filter(|entry| entry.folder && !self.is_bin())?;
        let ask = self.open(index)?;
        self.begin = true;
        self.start();
        Some(ask)
    }

    /// Puts the cursor on the first entry, if it was to go there and there is one.
    pub(super) fn start(&mut self) {
        if self.begin && !self.arriving && !self.entries.is_empty() {
            self.begin = false;
            if self.cursor.is_none() {
                self.choose(0, Modifiers::default());
                self.reveal();
            }
        }
    }

    /// Goes to the folder that holds this one, and keeps the one that holds that in sight when there is room.
    pub(super) fn go_out(&mut self) -> Option<Ask> {
        let ask = self.step(files_core::history::Step::Up)?;
        if self.near.is_empty() && self.fits > 2 && self.top > 0 {
            self.top -= 1;
            self.lay(Vec::new());
        }
        Some(ask)
    }

    /// Takes the other columns away and gives their entries.
    pub(super) fn drain_near(&mut self) -> Vec<Entry> {
        let mut spent = Vec::new();
        self.neighbours_mut().for_each(|near| spent.append(&mut near.entries));
        self.near.clear();
        self.next = None;
        spent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Target, vk};

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };
    /// Wide enough for three columns.
    const WIDE: f32 = 850.0;

    fn entries(names: &[&str]) -> Result<Vec<Entry>, String> {
        Ok(names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect())
    }

    /// `C:\a\b` in columns, with everything read.
    fn state() -> State {
        let mut s = State::new(r"C:\a\b".into());
        s.fit(320.0);
        s.widen(WIDE);
        s.listed(entries(&["c", "d", "e.txt"]));
        s.key(vk::THREE, BOTH);
        read(&mut s);
        s
    }

    /// Answers all reads of the columns that are open.
    fn read(s: &mut State) {
        for near in s.neighbours_mut().filter(|near| near.asked == 0) {
            near.asked = 7;
            let names: &[&str] = match near.here().to_str().unwrap() {
                r"C:\" => &["a", "z"],
                r"C:\a" => &["b", "b2", "x.txt"],
                r"C:\a\b" => &["c", "d", "e.txt"],
                _ => &["inside", "inside 2", "y.txt"],
            };
            near.listed(entries(names));
        }
    }

    /// The columns from the left, with what is chosen in each; the one in use in brackets.
    fn shown(s: &State) -> String {
        let one = |s: &State| {
            let chosen: Vec<&str> = s.entries.iter().filter(|e| e.chosen).map(|e| e.name.as_str()).collect();
            assert_eq!(chosen.len(), s.chosen.count);
            format!("{}:{}", s.title(), chosen.join("+"))
        };
        let mut all: Vec<(usize, String)> = s.neighbours().map(|(slot, near)| (slot, one(near))).collect();
        all.push((s.slot(), format!("[{}]", one(s))));
        all.sort();
        all.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join(" ")
    }

    /// The cursor rests.
    fn rest(s: &mut State) {
        s.follow_cursor();
        s.look_ahead();
        read(s);
    }

    #[test]
    fn the_folder_that_holds_this_one_is_at_its_left_and_the_next_at_its_right() {
        let mut s = state();
        assert_eq!(shown(&s), "a:b [b:]");
        s.key(vk::DOWN, NONE);
        assert!(s.follow_cursor() && !s.follow_cursor(), "asked for once");
        s.look_ahead();
        assert_eq!(shown(&s), "a:b [b:c] c:");
        s.key(vk::DOWN, NONE);
        assert!(s.follow_cursor());
        assert_eq!(shown(&s), "a:b [b:d]", "what was at the right is no longer");
        rest(&mut s);
        s.key(vk::END, NONE);
        assert!(!s.follow_cursor() && shown(&s) == "a:b [b:e.txt]", "a file has nothing in it");
    }

    #[test]
    fn right_and_left_go_in_and_out_and_rows_that_are_known_are_there_at_once() {
        let mut s = state();
        s.key(vk::DOWN, NONE);
        rest(&mut s);
        assert_eq!(s.key(vk::RIGHT, NONE), Some(Ask::Read));
        assert!(!s.is_arriving() && s.reading);
        assert_eq!((shown(&s).as_str(), s.here()), ("b:c [c:inside]", Path::new(r"C:\a\b\c")));
        rest(&mut s);
        assert_eq!(shown(&s), "b:c [c:inside] inside:");
        s.key(vk::LEFT, NONE);
        read(&mut s);
        assert_eq!(shown(&s), "a:b [b:c] c:", "what holds it is in sight again");
        s.key(vk::LEFT, NONE);
        read(&mut s);
        assert_eq!(shown(&s), "C::a [a:b] b:");
        s.key(vk::LEFT, NONE);
        assert_eq!((shown(&s).as_str(), s.key(vk::LEFT, NONE)), ("[C::a] a:", None));
        s.key(vk::END, NONE);
        rest(&mut s);
        assert_eq!(shown(&s), "[C::z] z:");

        // One that is not known yet goes onto its first entry once it is.
        s.follow_cursor();
        s.next = None;
        s.key(vk::RIGHT, NONE);
        assert!(s.is_arriving() && s.entries.is_empty(), "the rows of another folder would be in the wrong column");
        s.listed(entries(&["one", "two"]));
        assert_eq!(shown(&s), "C::z [z:one]");
    }

    #[test]
    fn a_click_goes_to_the_column_it_is_in() {
        let mut s = state();
        s.key(vk::DOWN, NONE);
        rest(&mut s);
        let near = |slot, target| Target::Near(slot, Box::new(target));
        assert_eq!(s.press(&near(2, Target::Row(1)), 1, NONE), Some(Ask::Read));
        assert_eq!(shown(&s), "b:c [c:inside 2]");
        s.press(&near(0, Target::Row(1)), 1, NONE);
        assert_eq!((shown(&s).as_str(), s.here()), ("[b:d] c:", Path::new(r"C:\a\b")));
        assert!(s.follow_cursor() && shown(&s) == "[b:d]");
        s.press(&Target::Row(1), 2, NONE);
        assert_eq!(s.here(), Path::new(r"C:\a\b\d"), "a double click opens");
        assert_eq!(s.press(&near(9, Target::Row(1)), 1, NONE), None);

        let mut s = state();
        s.press_middle(&near(0, Target::Row(1)));
        assert_eq!((s.tabs.count(), s.here()), (2, Path::new(r"C:\a\b")));
        assert_eq!(s.shown_tabs()[1].title, "b2");
    }

    #[test]
    fn columns_stay_until_another_view_is_chosen() {
        let mut s = state();
        s.go(r"D:\far\away\from\here".into());
        assert_eq!((s.kind(), shown(&s).as_str(), s.is_arriving()), (Kind::Columns, "from: [here:]", true));
        s.open_tab(r"C:\a".into(), true);
        assert_eq!(s.kind(), Kind::Columns);
        let session = s.session();
        assert_eq!(session.tabs.iter().filter(|tab| tab.in_columns).count(), 2);
        let back = State::of_session(session, Default::default(), Default::default()).unwrap();
        assert_eq!(back.kind(), Kind::Columns);
        assert!(s.views().is_empty(), "no folder remembers it for itself");
        s.turn_to(0);
        assert!(s.kind() == Kind::Columns && s.neighbours().all(|(_, near)| near.asked == 0), "read again");
        s.listed(entries(&["x"]));
        s.key(vk::SIX, BOTH);
        assert_eq!((s.kind(), s.neighbours().count(), s.width), (Kind::Details, 0, WIDE));
        s.go(r"C:\a".into());
        s.listed(entries(&["b"]));
        assert_eq!(s.kind(), Kind::Details);
    }

    #[test]
    fn as_many_columns_as_there_is_room_for() {
        let mut s = State::new(r"C:\1\2\3\4\5".into());
        s.fit(320.0);
        s.widen(WIDE);
        s.listed(entries(&["6"]));
        s.key(vk::THREE, BOTH);
        for (wide, titles) in [(300.0, "[5:]"), (640.0, "[5:]"), (WIDE, "4: [5:]"), (1300.0, "2: 3: 4: [5:]")] {
            s.widen(wide);
            let shown: String = shown(&s).split(' ').map(|c| c.replace(":", "")).collect::<Vec<_>>().join(" ");
            assert_eq!(shown, titles.replace(':', ""), "{wide}");
        }
        s.widen(9000.0);
        assert_eq!(s.neighbours().count(), 5, "from the drive on");
        // Going down a column at a time, none is lost and there is always one for what comes next.
        s.widen(WIDE);
        for _ in 0..4 {
            s.key(vk::HOME, NONE);
            rest(&mut s);
            assert_eq!((s.slot(), s.neighbours().count()), (1, 2), "{}", shown(&s));
            s.key(vk::RIGHT, NONE);
        }
        assert_eq!(s.here(), Path::new(r"C:\1\2\3\4\5\6\inside\inside\inside"));
    }

    #[test]
    fn changes_and_settings_reach_all_columns() {
        let mut s = state();
        s.near[0].asked = 42;
        let gone = files_core::changes::Change::Gone("x.txt".into());
        s.near_of(42).unwrap().changed(vec![gone]);
        assert_eq!(s.near[0].entries.len(), 2);
        assert!(s.near_of(41).is_none());
        s.refresh();
        assert_eq!(s.near[0].asked, 0);
        s.press(&Target::Split, 1, NONE);
        s.other_mut().unwrap().widen(1300.0);
        s.other_mut().unwrap().near[0].asked = 43;
        assert!(s.near_of(43).is_some(), "beside the other of two");
    }
}
