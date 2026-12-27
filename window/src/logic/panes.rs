//! Two folders side by side in a tab. The one in use is the `State` itself, as with tabs; the other is kept in it.

use std::path::PathBuf;

use files_core::bin;
use files_core::entry::{Counted, Entry};
use files_services::Job;

use super::{Area, Ask, State, Target};

impl State {
    /// The folder beside the one in use.
    pub fn other(&self) -> Option<&Self> {
        self.other.as_deref()
    }

    pub fn other_mut(&mut self) -> Option<&mut Self> {
        self.other.as_deref_mut()
    }

    /// Whether this is the folder on the right of two.
    pub fn is_right(&self) -> bool {
        self.right
    }

    /// The folder on the right, or on the left, which is also where one alone is.
    pub fn pane(&mut self, right: bool) -> Option<&mut Self> {
        if self.right == right { Some(self) } else { self.other_mut() }
    }

    pub(super) fn each(&mut self, mut change: impl FnMut(&mut Self)) {
        change(self);
        if let Some(other) = &mut self.other {
            change(other);
        }
    }

    /// Takes over from `last` what belongs to the window and not to a folder in it.
    pub(super) fn take_window(&mut self, last: &mut Self) {
        self.tabs = std::mem::take(&mut last.tabs);
        self.places = std::mem::take(&mut last.places);
        self.views = std::mem::take(&mut last.views);
        self.place = last.place;
        self.above = last.above;
        self.wide = last.wide;
        self.beside_fits = last.beside_fits;
        self.preview = last.preview.take();
        self.set_glides(last.glides);
    }

    /// Whether scrolling may glide.
    pub fn set_glides(&mut self, glides: bool) {
        self.each(|state| {
            state.glides = glides;
            state.neighbours_mut().for_each(|near| near.glides = glides);
        });
    }

    /// Goes to the other folder. False when there is none.
    pub fn switch(&mut self) -> bool {
        let Some(next) = self.other.take() else { return false };
        self.end_choosing();
        self.typing = None;
        self.renaming = None;
        self.picking = None;
        self.menu = None;
        self.leave_field();
        self.close_preview();
        self.question = None;
        self.notice = None;
        self.let_go();
        let mut last = std::mem::replace(self, *next);
        self.take_window(&mut last);
        self.area = Area::List;
        self.other = Some(Box::new(last));
        true
    }

    /// Shows the folder a second time beside itself, on the right and in use from now on; or no longer two.
    pub(super) fn split(&mut self) -> Option<Ask> {
        if self.other.is_some() {
            return self.close_other();
        }
        if !self.wide {
            self.notice = Some("The window is too narrow for two folders side by side".into());
            return None;
        }
        let mut new = self.begin(self.here().to_path_buf());
        new.right = true;
        new.set_config(self.config.clone());
        new.fit(self.room as f32);
        self.other = Some(Box::new(new));
        self.switch();
        self.set_glides(self.glides);
        self.read_all()
    }

    /// Leaves only the folder in use.
    pub(super) fn close_other(&mut self) -> Option<Ask> {
        let mut other = self.other.take()?;
        self.tabs.spent.append(&mut other.entries);
        self.tabs.spent.append(&mut other.drain_near());
        self.right = false;
        self.read_all()
    }

    /// Leaves only the folder that is not in use.
    pub(super) fn close_pane(&mut self) -> Option<Ask> {
        if self.switch() { self.close_other() } else { None }
    }

    /// Where files go that are brought to the other folder. None while it is not seen, or takes nothing.
    pub(super) fn other_takes(&self) -> Option<PathBuf> {
        let other = self.other().filter(|_| self.wide)?;
        // Putting something into the bin is deleting, which has a key of its own.
        other.leads(&Target::Space).filter(|folder| !bin::is(folder))
    }

    /// Copies or moves what is chosen into the other folder. What cannot go there is said by the job.
    pub(super) fn bring_over(&mut self, moves: bool) {
        if self.arriving || ((moves || self.is_bin()) && self.is_closed()) {
            return;
        }
        let paths = self.chosen_paths();
        let why = match self.other_takes() {
            _ if self.other.is_none() || !self.wide => "There is no other folder beside this one",
            None => "Nothing can be put into the other folder",
            Some(_) if paths.is_empty() => "Nothing is chosen",
            Some(into) => {
                self.ask_for(if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } });
                return;
            }
        };
        self.notice = Some(why.into());
    }

    fn read_all(&mut self) -> Option<Ask> {
        self.each(|state| {
            state.reading = true;
            state.forget_counts();
        });
        Some(Ask::Turn)
    }

    /// Reads both folders again. What is chosen stays.
    pub fn refresh_all(&mut self) -> Ask {
        self.each(|state| {
            state.reading = true;
            state.unask();
        });
        if self.other.is_some() { Ask::All } else { Ask::Read }
    }

    /// A count that has not got to its end never will.
    pub(super) fn forget_counts(&mut self) {
        for entry in self.entries.iter_mut().filter(|entry| entry.counted == Counted::Going) {
            (entry.size, entry.counted) = (0, Counted::No);
        }
        self.tally();
    }

    /// Goes on with Tab from the folder on the left to the one on the right and to the places; `back` the other way.
    pub(super) fn next_area(&mut self, back: bool) {
        let panes = 1 + usize::from(self.other.is_some());
        let count = panes + usize::from(!self.places.is_empty());
        let at = if self.area == Area::Places { panes } else { usize::from(self.right) };
        let to = (at + if back { count - 1 } else { 1 }) % count;
        if to == panes {
            self.area = Area::Places;
            self.place = self.at_place().unwrap_or(self.place).min(self.places.len() - 1);
            self.bring_place = true;
            return;
        }
        self.area = Area::List;
        if to != usize::from(self.right) {
            self.switch();
        }
    }

    /// Keeps where both folders were and gives their entries, which are not needed until they are read again.
    pub(super) fn put_away(&mut self) -> Vec<Entry> {
        let mut spent = self.other.as_mut().map_or_else(Vec::new, |other| other.put_away());
        let cursor = self.cursor.and_then(|cursor| self.entries.get(cursor));
        let cursor = cursor.map(|entry| entry.file_name().to_os_string());
        let wanted = if self.arriving { self.wanted.take() } else { cursor };
        spent.append(&mut self.entries);
        spent.append(&mut self.drain_near());
        self.icons.clear();
        self.arrive(wanted);
        spent
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::logic::{Action, vk};
    use files_services::{Count, Group, Place};
    use mochi_ui::edit::Modifiers;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn entries(names: &[&str]) -> Result<Vec<Entry>, String> {
        Ok(names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect())
    }

    /// `C:\work` on the left and `C:\work\b` on the right, in use.
    fn two() -> State {
        let mut state = State::new(r"C:\work".into());
        state.places = vec![Place { name: "Home".into(), path: r"C:\me".into(), group: Group::Own }];
        state.fit(96.0);
        state.listed(entries(&["a", "b", "c.txt"]));
        state.press(&Target::Row(0), 1, NONE);
        assert_eq!(state.key(vk::S, BOTH), Some(Ask::Turn));
        state.listed(entries(&["a", "b", "c.txt"]));
        state.go(r"C:\work\b".into());
        state.listed(entries(&["x", "y"]));
        state
    }

    fn there(target: Target) -> Target {
        Target::There(Box::new(target))
    }

    #[test]
    fn each_folder_goes_its_own_way() {
        let mut s = two();
        assert_eq!((s.here(), s.is_right()), (Path::new(r"C:\work\b"), true));
        assert_eq!(
            s.other().map(|o| (o.here(), o.chosen.count, o.is_right())),
            Some((Path::new(r"C:\work"), 1, false))
        );
        assert!(s.switch());
        assert_eq!((s.here(), s.cursor, s.chosen.count, s.is_right()), (Path::new(r"C:\work"), Some(0), 1, false));
        assert_eq!((s.places.len(), s.tabs.count()), (1, 1), "the window's own things go along");
        assert_eq!(s.pane(true).unwrap().here(), Path::new(r"C:\work\b"));
        assert_eq!(s.shown_tabs()[0].title, "work | b", "the same whichever is in use");
        s.switch();
        assert_eq!(s.shown_tabs()[0].title, "work | b");
    }

    #[test]
    fn a_click_in_the_other_folder_is_one_there() {
        let mut s = two();
        s.press(&there(Target::Row(1)), 1, NONE);
        assert_eq!((s.here(), s.cursor), (Path::new(r"C:\work"), Some(1)));
        assert_eq!(s.press(&Target::Row(1), 2, NONE), Some(Ask::Read), "the second click finds it in use");
        assert_eq!(s.here(), Path::new(r"C:\work\b"));
        assert_eq!(s.press(&there(Target::ClosePane), 1, NONE), Some(Ask::Turn));
        assert!(s.other().is_none() && !s.is_right() && s.here() == Path::new(r"C:\work\b"));
        assert_eq!(s.press(&there(Target::Row(0)), 1, NONE), None, "gone meanwhile");
    }

    #[test]
    fn closing_leaves_the_one_that_was_meant() {
        let mut s = two();
        assert_eq!(s.press(&Target::ClosePane, 1, NONE), Some(Ask::Turn));
        assert_eq!((s.here(), s.is_right()), (Path::new(r"C:\work"), false));
        let mut s = two();
        assert_eq!(s.key(vk::S, BOTH), Some(Ask::Turn));
        assert_eq!((s.here(), s.is_right()), (Path::new(r"C:\work\b"), false));
        assert_eq!(s.spent().len(), 3);
        s.wide = false;
        assert_eq!(s.key(vk::S, BOTH), None);
        assert!(s.notice.is_some() && s.other().is_none());
    }

    #[test]
    fn tab_goes_round_and_f6_only_between_the_two() {
        let mut s = two();
        let mut seen = Vec::new();
        for shift in [false, false, false, true, true, true] {
            s.key(vk::TAB, Modifiers { shift, ..NONE });
            seen.push(match s.area {
                Area::Places => 'p',
                Area::List if s.is_right() => 'r',
                Area::List => 'l',
            });
        }
        assert_eq!(seen.iter().collect::<String>(), "plrlpr");
        s.key(vk::TAB, NONE);
        s.key(vk::F6, NONE);
        assert!(!s.is_right() && s.area == Area::List);
    }

    #[test]
    fn what_is_chosen_goes_to_the_other_folder() {
        const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
        let at = |path: &str| Path::new(r"C:\work").join(path);
        let mut s = two();
        s.press(&Target::Row(0), 1, NONE);
        s.press(&Target::Row(1), 1, CTRL);
        let (paths, into) = (vec![at(r"b\x"), at(r"b\y")], at(""));
        s.key(vk::F5, SHIFT);
        s.key(vk::F6, SHIFT);
        let copy = Job::Copy { paths: paths.clone(), into: into.clone() };
        assert_eq!(s.jobs(), [copy.clone(), Job::Move { paths, into, cut: None }]);
        assert!(s.is_right() && s.chosen.count == 2, "the same folder stays in use");
        s.key(vk::K, CTRL);
        "copy to".chars().for_each(|ch| drop(s.type_char(ch, std::time::Instant::now())));
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [copy], "from the list of actions too");

        // From the left one to the right one.
        s.key(vk::F6, NONE);
        s.key(vk::F5, SHIFT);
        assert_eq!(s.jobs(), [Job::Copy { paths: vec![at("a")], into: at("b") }]);
        s.key(vk::L, CTRL);
        s.key(vk::F6, SHIFT);
        assert!(s.jobs().is_empty(), "a path is typed");
        s.key(vk::ESCAPE, NONE);
        s.area = Area::Places;
        s.key(vk::F6, SHIFT);
        assert!(s.jobs().is_empty(), "the keyboard is on a place");
    }

    #[test]
    fn nothing_goes_to_a_folder_that_is_not_seen_or_takes_nothing() {
        const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
        let refused = |s: &mut State, why: &str| {
            for (key, action) in [(vk::F5, Action::CopyOver), (vk::F6, Action::MoveOver)] {
                s.notice = None;
                s.key(key, SHIFT);
                assert!(s.jobs().is_empty() && s.notice.is_some() && !s.can(action), "{why}");
            }
        };
        let mut s = two();
        refused(&mut s, "nothing is chosen");
        s.press(&Target::Row(0), 1, NONE);
        s.wide = false;
        refused(&mut s, "the window is narrow, so the other is hidden");
        s.wide = true;
        s.other_mut().unwrap().archived = true;
        refused(&mut s, "it is an archive");
        s.other_mut().unwrap().archived = false;
        s.other_mut().unwrap().go(bin::PLACE.into());
        s.other_mut().unwrap().listed(entries(&["gone"]));
        refused(&mut s, "it is the Recycle Bin");
        s.other_mut().unwrap().go(r"C:\else".into());
        refused(&mut s, "it is not read yet");
        s.other_mut().unwrap().listed(Err("no".into()));
        refused(&mut s, "it cannot be read");
        s.close_other();
        refused(&mut s, "there is none");

        // Out of an archive files are copied, and never moved.
        let mut s = two();
        s.press(&Target::Row(0), 1, NONE);
        s.archived = true;
        assert!(s.can(Action::CopyOver) && !s.can(Action::MoveOver));
        s.key(vk::F6, SHIFT);
        assert!(s.jobs().is_empty() && s.notice.is_some());
        s.key(vk::F5, SHIFT);
        assert_eq!(s.jobs().len(), 1);
        // Out of the bin they are put back.
        s.archived = false;
        s.go(bin::PLACE.into());
        s.listed(entries(&["gone"]));
        s.press(&Target::Row(0), 1, NONE);
        refused(&mut s, "from the Recycle Bin");
    }

    #[test]
    fn a_count_in_one_folder_ends_that_in_the_other() {
        let mut s = two();
        s.key(vk::F6, NONE);
        assert!(matches!(s.key(vk::I, CTRL), Some(Ask::Count(_))));
        s.key(vk::F6, NONE);
        s.counted(Path::new(r"C:\work"), "a".as_ref(), Count { bytes: 5, missed: false }, false);
        assert_eq!(s.other().unwrap().chosen.counting, 1, "it goes on while the other is in use");
        s.press(&Target::Row(0), 1, NONE);
        assert!(matches!(s.key(vk::I, CTRL), Some(Ask::Count(_))));
        assert_eq!((s.chosen.counting, s.other().unwrap().chosen.counting), (1, 0));
    }

    #[test]
    fn both_come_back_with_the_tab_and_after_a_restart() {
        let mut s = two();
        let session = s.session();
        let back = State::of_session(session.clone(), Default::default(), Default::default()).unwrap();
        assert_eq!((back.session(), back.is_right()), (session, true));
        assert_eq!(back.other().unwrap().here(), Path::new(r"C:\work"));

        s.key(vk::T, CTRL);
        assert!(s.other().is_none() && !s.is_right());
        s.key(vk::TAB, CTRL);
        assert!(s.is_right() && s.other().unwrap().entries.len() == 3);
        s.key(vk::W, CTRL);
        assert_eq!(s.spent().len(), 5, "the entries of both");
        s.key(vk::T, BOTH);
        assert!(s.is_arriving() && s.other().unwrap().is_arriving());
        assert_eq!(s.shown_tabs()[s.tabs.at()].title, "work | b");
    }

    #[test]
    fn what_the_window_changes_changes_both() {
        let mut s = two();
        let mut config = s.config.clone();
        config.view.hidden = true;
        assert_eq!(s.set_config(config), Some(Ask::All));
        s.fit(32.0);
        let other = s.other().unwrap();
        assert!(other.config.view.hidden && other.reading);
        assert_eq!(other.end(), 2.0 * 32.0);
    }
}
