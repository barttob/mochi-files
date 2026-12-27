//! Tabs: folders open beside the one shown. The tab shown is the `State` itself; the others wait with theirs, and are
//! read again when they are turned to.

use std::path::{Path, PathBuf};

use files_core::arranged::Kept;
use files_core::config::Config;
use files_core::entry::{Entry, Order};
use files_core::session::{self, Beside, Session};
use files_core::views::{Kind, View, Views};
use files_services::{Clash, Group, Job, Place};
use mochi_core::time::LocalTime;
use mochi_ui::edit::{Editor, Modifiers};

use super::change::Again;
use super::drag::{Drag, Lifted};
use super::{Action, Ask, Going, State, Taken, Target, Tool, vk};

/// Closed tabs that can come back.
const CLOSED: usize = 20;

#[derive(Clone, Debug)]
struct Tab {
    /// The same as long as the tab lives, wherever it is moved.
    id: u64,
    name: Option<String>,
    pinned: bool,
    /// None for the tab shown.
    state: Option<Box<State>>,
}

/// Gives the day of a time, in seconds since 1970-01-01 UTC, as it goes into names.
#[derive(Clone, Copy, Debug)]
pub struct Day(pub fn(i64) -> String);

impl Default for Day {
    /// Of UTC, since only Windows knows the user's own.
    fn default() -> Self {
        Self(|utc| LocalTime::from_epoch_seconds(utc).to_iso().chars().take(10).collect())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tabs {
    pub day: Day,
    /// This copy can be updated.
    pub updates: bool,
    /// So many files wait beside their places since a job was cut off.
    pub unfinished: usize,
    /// They were seen to just now.
    pub(super) finished: bool,
    /// Folders are opened with this program instead of Explorer; None when this copy cannot do that.
    pub instead: Option<bool>,
    /// Mochi Shell runs, as far as is known.
    pub shell: bool,
    /// The user's folders and the drives as they are found, and the order that the user has them in.
    pub(super) found: Vec<Place>,
    pub(super) kept: Vec<Kept>,
    /// The buttons on the bar; None for the usual ones.
    pub(super) tools: Option<Vec<Tool>>,
    /// How wide the user wants the preview beside the list, DIPs, and how wide it is and can be in this window.
    pub(super) aside: Option<u16>,
    pub aside_now: (f32, f32),
    /// Its edge is held, so far from the pointer.
    pub(super) aside_held: Option<f32>,
    /// What went well, as long as this is the notice shown.
    pub glad: Option<String>,
    /// The pinned ones first.
    list: Vec<Tab>,
    at: usize,
    /// The last is the last one closed, each with the place it had.
    closed: Vec<(usize, Tab)>,
    next: u64,
    /// Tabs opened beside the one shown since it was turned to; the next goes after them.
    beside: usize,
    /// The name of the tab shown, while it is typed.
    pub naming: Option<Editor>,
    /// The pointer holds the tab shown and may move it.
    pub held: bool,
    /// Entries nobody will see again.
    pub(super) spent: Vec<Entry>,
    /// Whether something can be undone, and something done again.
    pub steps: (bool, bool),
    /// What is wrong in files.toml, as it was said.
    pub(super) mistake: Option<String>,
    /// Changes of files that are still to be asked for.
    pub(super) jobs: Vec<Job>,
    /// Those that are not over.
    pub(super) going: Vec<Going>,
    /// Their list is shown, with the keyboard on the one with this number.
    pub(super) looking: Option<Option<u64>>,
    /// What may go well when it is tried again, as long as this notice about it is shown.
    pub(super) again: Option<(String, Again)>,
    /// A job waits to hear what to do where a name is taken, and others behind it, by their numbers.
    pub taken: Option<Taken>,
    pub(super) clashes: Vec<(u64, Clash)>,
    /// Files over the window, and those that are dragged from here, wherever they are.
    pub(super) drag: Option<Drag>,
    pub(super) lifted: Option<Lifted>,
    /// The window was to close meanwhile, and does when asked again.
    pub(super) leaving: bool,
    /// In the sidebar: how many there is room for, and how many are above those in sight.
    room: usize,
    above: f64,
    /// The tab shown, its place, the room and the count when it was last brought into sight.
    seen: (u64, usize, usize, usize),
}

/// A tab as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: u64,
    pub title: String,
    pub pinned: bool,
}

impl Tabs {
    /// With the tab shown and no other.
    pub(super) fn one() -> Self {
        Self { list: vec![Tab { id: 1, name: None, pinned: false, state: None }], next: 2, ..Self::default() }
    }

    pub fn at(&self) -> usize {
        self.at
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// The index of the first one in sight in the sidebar.
    pub fn first(&self) -> usize {
        self.above.round() as usize
    }

    /// The sidebar has room for so many. Brings the tab shown into sight when it is another, or elsewhere, than before.
    pub fn fit(&mut self, room: usize) {
        self.room = room.max(1);
        let seen = (self.list[self.at].id, self.at, self.room, self.count());
        if seen != self.seen {
            self.seen = seen;
            self.above = self.above.min(self.at as f64).max((self.at + 1).saturating_sub(self.room) as f64);
        }
        self.scroll(0.0);
    }

    /// Scrolls those in the sidebar by this many.
    pub fn scroll(&mut self, by: f64) {
        self.above = (self.above + by).clamp(0.0, self.count().saturating_sub(self.room) as f64);
    }

    /// The tabs that are not shown, closed ones too.
    pub(super) fn waiting(&mut self) -> impl Iterator<Item = &mut State> {
        let closed = self.closed.iter_mut().map(|(_, tab)| tab);
        self.list.iter_mut().chain(closed).filter_map(|tab| tab.state.as_deref_mut())
    }

    /// Whether the tab shown is pinned.
    pub(super) fn is_pinned(&self) -> bool {
        self.list[self.at].pinned
    }

    pub(super) fn may_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    fn pinned(&self) -> usize {
        self.list.iter().filter(|tab| tab.pinned).count()
    }

    fn add(&mut self, at: usize, name: Option<String>, pinned: bool, state: State) {
        self.next += 1;
        self.list.insert(at, Tab { id: self.next, name, pinned, state: Some(Box::new(state)) });
        self.at += usize::from(at <= self.at);
    }
}

impl State {
    /// The tabs of an earlier run, with the shown one still to be read; None when there were none.
    pub fn of_session(session: Session, mut views: Views, config: Config) -> Option<Self> {
        let at = session.at.min(session.tabs.len().checked_sub(1)?);
        let (mut tabs, mut shown) = (Tabs::default(), None);
        for (i, tab) in session.tabs.into_iter().enumerate() {
            let mut state = Self::new(tab.folder);
            state.recall(&mut views, &config, tab.order, tab.in_columns);
            if let Some(beside) = tab.beside {
                let mut other = Self::new(beside.folder);
                other.recall(&mut views, &config, beside.order, beside.in_columns);
                other.right = !beside.left;
                (state.other, state.right) = (Some(Box::new(other)), beside.left);
            }
            tabs.next += 1;
            let state = if i == at {
                shown = Some(state);
                None
            } else {
                Some(Box::new(state))
            };
            tabs.list.push(Tab { id: tabs.next, name: tab.name, pinned: tab.pinned, state });
        }
        tabs.at = at;
        // Whatever the file says, the pinned ones are first.
        let id = tabs.list[at].id;
        tabs.list.sort_by_key(|tab| !tab.pinned);
        tabs.at = tabs.list.iter().position(|tab| tab.id == id)?;
        shown.map(|shown| Self { tabs, views, ..shown })
    }

    /// Is shown as `views` have it. A folder they do not know keeps `order`, and they know it from now on; unless there are
    /// rules, one of which that order may be from.
    fn recall(&mut self, views: &mut Views, config: &Config, order: Order, in_columns: bool) {
        self.config = config.clone();
        if in_columns {
            (self.kind, self.coming) = (Kind::Columns, Kind::Columns);
        }
        let own = views.of(self.here());
        let mut view = self.dress(own);
        if own.is_none() && !(config.view.remember && !config.rules.is_empty()) {
            views.set(self.here(), View { order, ..view }, view);
            view = self.dress(views.of(self.here()));
        }
        self.show_as(view);
    }

    fn show_as(&mut self, mut view: View) {
        self.order = view.order;
        if self.coming == Kind::Columns {
            view.kind = Kind::Columns;
        }
        if self.kind != view.kind {
            // They have another size now.
            self.icons.clear();
        }
        (self.kind, self.coming) = (view.kind, view.kind);
        self.scroll_to(self.goal);
    }

    /// Showing `folder` as it was shown last; it is still to be read.
    pub(super) fn begin(&self, folder: PathBuf) -> Self {
        let own = self.views.of(&folder);
        let mut state = Self::new(folder);
        state.config = self.config.clone();
        let view = state.dress(own);
        state.show_as(view);
        state
    }

    pub fn session(&self) -> Session {
        let tabs = self.tabs.list.iter().map(|tab| {
            let state = tab.state.as_deref().unwrap_or(self);
            let folder = state.here().to_path_buf();
            let beside = state.other().map(|other| Beside {
                folder: other.here().to_path_buf(),
                order: other.order,
                in_columns: other.coming == Kind::Columns,
                left: !other.right,
            });
            let in_columns = state.coming == Kind::Columns;
            let (name, order) = (tab.name.clone(), state.order);
            session::Tab { folder, name, pinned: tab.pinned, order, in_columns, beside }
        });
        Session { tabs: tabs.collect(), at: self.tabs.at }
    }

    /// What a tab without a name of its own is called: its folder, or both from left to right.
    fn tab_title(&self) -> String {
        match self.other() {
            Some(other) if self.right => format!("{} | {}", other.title(), self.title()),
            Some(other) => format!("{} | {}", self.title(), other.title()),
            None => self.title(),
        }
    }

    /// The folder in use in the tab at `index`.
    pub(super) fn tab_folder(&self, index: usize) -> Option<PathBuf> {
        let tab = self.tabs.list.get(index)?;
        Some(tab.state.as_deref().unwrap_or(self).here().to_path_buf())
    }

    pub fn shown_tabs(&self) -> Vec<Shown> {
        let shown = |tab: &Tab| {
            let title = tab.name.clone().unwrap_or_else(|| tab.state.as_deref().unwrap_or(self).tab_title());
            Shown { id: tab.id, title, pinned: tab.pinned }
        };
        self.tabs.list.iter().map(shown).collect()
    }

    /// Entries that are not shown any more, to be freed elsewhere.
    pub fn spent(&mut self) -> Vec<Entry> {
        let mut spent = std::mem::take(&mut self.tabs.spent);
        if let Some(other) = &mut self.other {
            spent.append(&mut other.tabs.spent);
        }
        spent
    }

    /// Turns to the tab at `to`, which is then read again.
    pub fn turn_to(&mut self, to: usize) -> Option<Ask> {
        let next = self.tabs.list.get_mut(to)?.state.take()?;
        // What is under way ends here.
        self.end_choosing();
        self.typing = None;
        self.picking = None;
        self.menu = None;
        self.leave_field();
        self.close_preview();
        self.question = None;
        self.notice = None;
        self.let_go();
        self.each(|state| {
            state.scroll_to(state.goal);
            state.forget_counts();
        });

        let mut last = std::mem::replace(self, *next);
        self.take_window(&mut last);
        // The settings may have changed since this one was shown last. It is read in any case.
        let _ = self.set_config(last.config.clone());
        self.fit(last.room as f32);
        // So may the way the folder is shown, in another tab.
        let views = std::mem::take(&mut self.views);
        self.each(|state| {
            let view = state.dress(views.of(state.here()));
            state.show_as(view);
        });
        self.views = views;
        let from = std::mem::replace(&mut self.tabs.at, to);
        self.tabs.list[from].state = Some(Box::new(last));
        self.tabs.naming = None;
        self.naming_place = None;
        self.renaming = None;
        self.tabs.beside = 0;
        self.each(|state| {
            state.reading = true;
            state.unask();
        });
        Some(Ask::Turn)
    }

    /// Opens `folder` in a tab beside this one, and turns to it when `show`.
    pub fn open_tab(&mut self, folder: PathBuf, show: bool) -> Option<Ask> {
        let mut state = self.begin(folder);
        if self.coming == Kind::Columns {
            (state.kind, state.coming) = (Kind::Columns, Kind::Columns);
        }
        let at = (self.tabs.at + 1 + self.tabs.beside).max(self.tabs.pinned()).min(self.tabs.count());
        self.tabs.add(at, None, false, state);
        self.tabs.beside += 1;
        if show { self.turn_to(at) } else { None }
    }

    /// Shows a folder that came from elsewhere: in the tab that has it, or in a new one.
    pub fn show_folder(&mut self, folder: PathBuf) -> Option<Ask> {
        self.notice = None;
        self.end_naming();
        if self.here() != folder && self.other().is_some_and(|other| other.here() == folder) {
            self.switch();
            return None;
        }
        let has = |tab: &Tab| tab.state.as_deref().unwrap_or(self).here() == folder;
        match self.tabs.list.iter().position(has) {
            Some(index) => self.turn_to(index),
            None => self.open_tab(folder, true),
        }
    }

    /// Shows the folder of a file that another program means, with that chosen.
    pub fn show_file(&mut self, file: &Path) -> Option<Ask> {
        let (folder, name) = (file.parent()?, file.file_name()?);
        let ask = self.show_folder(folder.into());
        if self.question.is_some() || self.many.is_some() || self.menu.is_some() {
            // They are about what is chosen now.
            return ask;
        }
        if self.search.is_some() {
            let read = self.arrive(Some(name.into()));
            return ask.or(Some(read));
        }
        match self.position(name).filter(|_| !self.arriving) {
            Some(index) => {
                self.choose_only(index);
                self.show_row(index);
            }
            None => {
                self.choose_none();
                (self.cursor, self.anchor) = (None, None);
                (self.wanted, self.bring) = (Some(name.into()), true);
            }
        }
        ask
    }

    /// Closes the tab at `index`; the window with the last one.
    pub fn close_tab(&mut self, index: usize) -> Option<Ask> {
        if self.tabs.list.get(index)?.pinned {
            let words = match self.key_words(Action::PinTab) {
                key if key.is_empty() => "This tab is pinned. Unpin it to close it".into(),
                key => format!("This tab is pinned. Unpin it with {key} to close it"),
            };
            self.notice = Some(words);
            return None;
        }
        if self.tabs.count() == 1 {
            return Some(Ask::Close);
        }
        let shown = index == self.tabs.at;
        let ask =
            if shown { self.turn_to(if index + 1 < self.tabs.count() { index + 1 } else { index - 1 }) } else { None };
        let mut tab = self.tabs.list.remove(index);
        self.tabs.at -= usize::from(index < self.tabs.at);
        self.tabs.beside = 0;
        if let Some(state) = &mut tab.state {
            // Where it was is enough to bring it back.
            self.tabs.spent.append(&mut state.put_away());
        }
        if self.tabs.closed.len() == CLOSED {
            self.tabs.closed.remove(0);
        }
        self.tabs.closed.push((index, tab));
        ask
    }

    /// Brings back the tab closed last, with the folders it had been to.
    fn reopen_tab(&mut self) -> Option<Ask> {
        let (index, tab) = self.tabs.closed.pop()?;
        let at = index.max(self.tabs.pinned()).min(self.tabs.count());
        self.tabs.add(at, tab.name, false, *tab.state?);
        self.turn_to(at)
    }

    /// Moves the tab shown to `to`, among the pinned ones or among the others.
    pub fn move_tab(&mut self, to: usize) {
        let pinned = self.tabs.pinned();
        let tabs = &mut self.tabs;
        let at = tabs.at;
        let to = if tabs.list[at].pinned { to.min(pinned - 1) } else { to.clamp(pinned, tabs.list.len() - 1) };
        let tab = tabs.list.remove(at);
        tabs.list.insert(to, tab);
        tabs.at = to;
        tabs.beside = 0;
    }

    /// Pins the tab shown, or no longer: it goes to the end of the pinned ones, or before all others.
    pub fn pin_tab(&mut self) {
        let tabs = &mut self.tabs;
        let mut tab = tabs.list.remove(tabs.at);
        tab.pinned = !tab.pinned;
        tabs.at = tabs.pinned();
        tabs.list.insert(tabs.at, tab);
        tabs.beside = 0;
    }

    pub fn name_tab(&mut self) {
        self.end_choosing();
        self.typing = None;
        let title = self.shown_tabs().swap_remove(self.tabs.at).title;
        self.tabs.naming = Some(Editor::selected(&title));
    }

    /// Takes the name that was typed; without one the tab is called like its folder again. What was chosen by typing stays so.
    pub(super) fn end_naming(&mut self) {
        self.end_choosing();
        self.end_naming_place();
        let _ = self.end_renaming();
        let Some(name) = self.tabs.naming.take() else { return };
        let name = name.trim();
        let own = !name.is_empty() && name != self.tab_title();
        self.tabs.list[self.tabs.at].name = own.then(|| name.to_string());
    }

    /// The left button came down on something of the tabs.
    pub(super) fn press_tab(&mut self, target: &Target, clicks: u8) -> Option<Ask> {
        match *target {
            Target::Tab(index) if index == self.tabs.at && clicks == 2 => {
                self.name_tab();
                None
            }
            Target::Tab(index) => {
                let ask = self.turn_to(index);
                self.tabs.held = true;
                ask
            }
            Target::CloseTab(index) => self.close_tab(index),
            Target::NewTab => self.new_tab(),
            Target::Pin => {
                self.pin_tab();
                None
            }
            _ => None,
        }
    }

    fn new_tab(&mut self) -> Option<Ask> {
        let home = self.places.iter().find(|place| place.group == Group::Own && !files_core::bin::is(&place.path));
        let folder = home.map_or_else(|| self.here().to_path_buf(), |home| home.path.clone());
        self.open_tab(folder, true)
    }

    /// The middle button came down on `target`: folders open in a tab of their own, and tabs close.
    pub fn press_middle(&mut self, target: &Target) -> Option<Ask> {
        self.notice = None;
        let folder = match target {
            Target::There(inner) => return if self.switch() { self.press_middle(inner) } else { None },
            Target::Near(slot, inner) => {
                let Target::Row(index) = **inner else { return None };
                let near = self.neighbour(*slot)?;
                let entry = near.entries.get(index).filter(|entry| near.leads_on(entry) && !near.arriving)?;
                near.here().join(entry.file_name())
            }
            Target::Tab(index) | Target::CloseTab(index) => return self.close_tab(*index),
            Target::Row(index) => return self.open_beside(*index),
            Target::Place(index) => self.places.get(*index)?.path.clone(),
            Target::Crumb(path) => path.clone(),
            _ => return None,
        };
        self.open_tab(folder, false)
    }

    /// Opens the folder at `index` in a tab of its own, which waits. Files do nothing.
    pub(super) fn open_beside(&mut self, index: usize) -> Option<Ask> {
        let entry = self.entries.get(index).filter(|entry| self.leads_on(entry) && !self.arriving)?;
        self.open_tab(self.here().join(entry.file_name()), false)
    }

    /// A key that is for the tabs, whatever else goes on. False when it is not.
    pub(super) fn tabs_key(&mut self, key: u16, held: Modifiers) -> (bool, Option<Ask>) {
        if self.name_field().is_some() {
            match key {
                vk::ENTER if self.renaming.is_some() => self.renaming = self.end_renaming(),
                vk::ENTER => self.end_naming(),
                vk::ESCAPE => (self.tabs.naming, self.naming_place, self.renaming) = (None, None, None),
                _ if held.ctrl || held.alt => {
                    self.end_naming();
                    return self.tabs_key(key, held);
                }
                _ => {}
            }
            return (true, None);
        }
        if !held.ctrl || held.alt {
            return (false, None);
        }
        let (at, count) = (self.tabs.at, self.tabs.count());
        let ask = match (key, held.shift) {
            (vk::TAB, false) => self.turn_to((at + 1) % count),
            (vk::TAB, true) => self.turn_to((at + count - 1) % count),
            (vk::N, false) => Some(Ask::Window),
            (vk::T, false) => self.new_tab(),
            (vk::T, true) => self.reopen_tab(),
            (vk::W, false) => self.close_tab(at),
            (vk::S, true) => self.split(),
            (vk::P, true) => {
                self.pin_tab();
                None
            }
            (vk::R, true) => {
                self.name_tab();
                None
            }
            (vk::PAGE_UP, true) => {
                self.move_tab(at.saturating_sub(1));
                None
            }
            (vk::PAGE_DOWN, true) => {
                self.move_tab(at + 1);
                None
            }
            _ => return (false, None),
        };
        (true, ask)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::logic::Area;
    use files_core::entry::Column;
    use files_services::{Group, Place};

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect()
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.places = vec![Place { name: "Home".into(), path: r"C:\me".into(), group: Group::Own }];
        state.fit(96.0);
        state.listed(Ok(entries(&["a", "b", "c", "d", "e.txt"])));
        state
    }

    /// The titles, the one shown in brackets and pinned ones with a star.
    fn tabs(state: &State) -> String {
        let shown = |(i, tab): (usize, Shown)| {
            let title = if tab.pinned { tab.title + "*" } else { tab.title };
            if i == state.tabs.at() { format!("[{title}]") } else { title }
        };
        state.shown_tabs().into_iter().enumerate().map(shown).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_tab_is_as_it_was_left() {
        let mut s = state();
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(3), 1, CTRL);
        s.scroll_to(40.0);
        assert_eq!(s.key(vk::T, CTRL), Some(Ask::Turn));
        assert_eq!((tabs(&s).as_str(), s.here()), ("work [me]", Path::new(r"C:\me")));
        assert!(s.is_arriving() && s.places.len() == 1);
        s.listed(Ok(entries(&["x"])));
        s.fit(64.0);
        assert_eq!(s.key(vk::TAB, CTRL), Some(Ask::Turn));
        assert_eq!((tabs(&s).as_str(), s.chosen.count, s.cursor, s.scroll), ("[work] me", 2, Some(3), 40.0));
        assert!(!s.is_arriving() && s.places.len() == 1, "its rows show at once");
        assert_eq!(s.end(), 5.0 * 32.0 - 64.0, "the window has another size now");
        s.listed(Ok(entries(&["b", "c", "d"])));
        assert_eq!(s.chosen.count, 2);
        s.key(vk::TAB, BOTH);
        assert_eq!(tabs(&s), "work [me]");
    }

    #[test]
    fn closing_goes_to_the_neighbour_and_can_be_taken_back() {
        let mut s = state();
        for i in 0..3 {
            assert_eq!(s.press_middle(&Target::Row(i)), None);
        }
        assert_eq!(tabs(&s), "[work] a b c", "in the order they were opened");
        assert_eq!(s.press_middle(&Target::Row(4)), None);
        assert_eq!(s.tabs.count(), 4, "a file is no folder");
        s.press(&Target::Tab(2), 1, NONE);
        s.listed(Ok(entries(&["x", "y"])));
        s.key(vk::END, NONE);
        s.go(r"C:\work\b\y".into());
        assert_eq!(s.key(vk::W, CTRL), Some(Ask::Turn));
        assert_eq!(tabs(&s), "work a [c]");
        assert_eq!(s.press_middle(&Target::Tab(0)), None);
        assert_eq!(s.press(&Target::CloseTab(0), 1, NONE), None);
        assert_eq!(tabs(&s), "[c]");
        assert_eq!(s.key(vk::T, BOTH), Some(Ask::Turn));
        s.key(vk::T, BOTH);
        s.key(vk::T, BOTH);
        assert_eq!(tabs(&s), "work a [y] c");
        assert!(s.is_arriving());
        s.key(vk::BACKSPACE, NONE);
        assert_eq!(s.here(), Path::new(r"C:\work\b"), "with where it had been");
        assert_eq!(s.key(vk::T, BOTH), None, "no more");
        for _ in 0..3 {
            s.key(vk::W, CTRL);
        }
        assert_eq!(s.key(vk::W, CTRL), Some(Ask::Close), "the last one is the window");
    }

    #[test]
    fn pinned_tabs_come_first_and_stay() {
        let mut s = state();
        for i in 0..3 {
            s.press_middle(&Target::Row(i));
        }
        s.key(vk::TAB, BOTH);
        s.key(vk::P, BOTH);
        assert_eq!(tabs(&s), "[c*] work a b");
        assert_eq!(s.key(vk::W, CTRL), None);
        assert!(s.notice.is_some() && s.tabs.count() == 4);
        s.key(vk::PAGE_DOWN, BOTH);
        assert_eq!(tabs(&s), "[c*] work a b", "not among the others");
        s.key(vk::TAB, CTRL);
        s.key(vk::PAGE_UP, BOTH);
        assert_eq!(tabs(&s), "c* [work] a b");
        s.move_tab(99);
        assert_eq!(tabs(&s), "c* a b [work]");
        s.turn_to(0);
        s.press(&Target::Pin, 1, NONE);
        assert_eq!(tabs(&s), "[c] a b work");
    }

    #[test]
    fn a_tab_keeps_its_name_until_it_is_taken_away() {
        let mut s = state();
        let rename = |s: &mut State, text: &str, end| {
            s.key(vk::R, BOTH);
            for ch in text.chars() {
                s.type_char(ch, std::time::Instant::now());
            }
            s.key(end, NONE);
        };
        rename(&mut s, "Mine", vk::ENTER);
        s.go(r"C:\other".into());
        assert_eq!(tabs(&s), "[Mine]");
        rename(&mut s, "No", vk::ESCAPE);
        assert_eq!(tabs(&s), "[Mine]");
        s.press(&Target::Tab(0), 2, NONE);
        s.type_char('X', std::time::Instant::now());
        assert_eq!(s.press(&Target::Space, 1, NONE), None);
        assert_eq!(tabs(&s), "[X]", "a click elsewhere takes it");
        rename(&mut s, " ", vk::ENTER);
        assert_eq!(tabs(&s), "[other]");
    }

    #[test]
    fn a_folder_from_elsewhere_goes_to_the_tab_that_has_it() {
        let mut s = state();
        s.press_middle(&Target::Row(0));
        s.key(vk::R, BOTH);
        s.type_char('X', std::time::Instant::now());
        assert_eq!(s.show_folder(r"C:\work".into()), None);
        assert_eq!(tabs(&s), "[X] a", "what was typed is not lost");
        assert_eq!(s.show_folder(r"C:\work\a".into()), Some(Ask::Turn));
        assert_eq!(tabs(&s), "X [a]");
        assert_eq!(s.show_folder(r"D:\new".into()), Some(Ask::Turn));
        assert_eq!(tabs(&s), "X a [new]");
    }

    #[test]
    fn a_file_that_another_program_means_is_chosen_once_its_folder_is_there() {
        let mut s = state();
        let chosen = |s: &State| {
            let name = |entry: &Entry| entry.name.clone();
            s.entries.iter().filter(|entry| entry.chosen).map(name).collect::<Vec<_>>()
        };
        // In the folder shown, in place of what is chosen there.
        s.press(&Target::Row(0), 1, NONE);
        assert_eq!(s.show_file(Path::new(r"C:\work\b")), None);
        assert_eq!((chosen(&s), s.cursor), (vec!["b".to_string()], Some(1)));
        // One that is not there yet: downloads get their name last.
        s.show_file(Path::new(r"C:\work\new"));
        assert!(chosen(&s).is_empty());
        s.listed(Ok(entries(&["a", "b", "new"])));
        assert_eq!(chosen(&s), ["new"]);
        // Elsewhere: the folder comes first, and the file is told while it is read.
        assert_eq!(s.show_folder(r"D:\far".into()), Some(Ask::Turn));
        assert_eq!(s.show_file(Path::new(r"D:\far\y")), None);
        s.listed(Ok(entries(&["x", "y"])));
        assert_eq!(chosen(&s), ["y"]);
        // What a list of actions is about stays.
        s.key(vk::K, CTRL);
        s.show_file(Path::new(r"D:\far\x"));
        assert_eq!(chosen(&s), ["y"]);
    }

    #[test]
    fn many_tabs_scroll_in_the_sidebar_and_the_one_shown_comes_into_sight() {
        let mut s = state();
        for i in 0..19 {
            s.open_tab(format!(r"C:\{i}").into(), false);
        }
        s.tabs.fit(5);
        s.tabs.scroll(99.0);
        s.tabs.fit(5);
        assert_eq!(s.tabs.first(), 15, "scrolled away from the one shown it stays there");
        s.turn_to(17);
        s.tabs.fit(5);
        assert_eq!(s.tabs.first(), 15, "one in sight moves nothing");
        s.turn_to(3);
        s.tabs.fit(5);
        assert_eq!(s.tabs.first(), 3);
        s.move_tab(10);
        s.tabs.fit(5);
        assert_eq!(s.tabs.first(), 6);
        s.tabs.fit(50);
        assert_eq!(s.tabs.first(), 0);
    }

    #[test]
    fn a_session_brings_back_everything_but_the_entries() {
        let mut s = state();
        s.press_middle(&Target::Row(0));
        s.press_middle(&Target::Row(1));
        s.key(vk::TAB, BOTH);
        s.press(&Target::Column(Column::Size), 1, NONE);
        s.key(vk::P, BOTH);
        let session = s.session();
        let back = State::of_session(session.clone(), Views::default(), Config::default()).unwrap();
        assert_eq!((back.session(), tabs(&back).as_str()), (session, "[b*] work a"));
        assert_eq!(back.order, Order { column: Column::Size, descending: false });
        assert!(back.is_arriving() && back.area == Area::List);
        assert!(State::of_session(Session::default(), Views::default(), Config::default()).is_none());
    }

    #[test]
    fn a_folder_is_shown_in_its_own_way_in_every_tab() {
        let mut s = state();
        s.key(vk::TWO, BOTH);
        s.press(&Target::Column(Column::Size), 1, NONE);
        s.go(r"C:\work\a".into());
        assert_eq!((s.kind(), s.order), (Kind::Grid, Order::default()), "rows of the last folder stay as they are");
        s.listed(Ok(entries(&["x"])));
        assert_eq!(s.kind(), Kind::Details);
        s.open_tab(r"C:\work".into(), true);
        assert_eq!((s.kind(), s.order.column), (Kind::Grid, Column::Size));
        s.listed(Ok(entries(&["a", "b"])));
        s.key(vk::SIX, BOTH);
        s.key(vk::TAB, CTRL);
        s.key(vk::BACKSPACE, NONE);
        s.listed(Ok(entries(&["a", "b"])));
        assert_eq!((s.kind(), s.order.column), (Kind::Details, Column::Size), "changed in the other tab");
        let back = State::of_session(s.session(), s.views().clone(), Config::default()).unwrap();
        assert_eq!((back.kind(), back.order.column), (Kind::Details, Column::Size));
    }
}
