//! The Recycle Bin as a folder in the window: what is in it goes back to where it was, or for good, and nothing else is done
//! with it.

use std::path::{Path, PathBuf};

use files_core::bin;
use files_core::entry::Column;
use files_core::views::View;
use files_services::Job;

use super::{Action, Ask, State, question};

impl State {
    /// Whether the folder shown, or being read, is the Recycle Bin.
    pub fn is_bin(&self) -> bool {
        bin::is(self.here())
    }

    /// Whether nothing can be put into the folder shown or changed in it.
    pub(super) fn is_shut(&self) -> bool {
        self.archived || self.is_bin()
    }

    /// The bin with what was deleted last at the top.
    pub(super) fn bin_view() -> View {
        View { order: bin::ORDER, ..View::default() }
    }

    /// What the heading of `column` says. In the bin the date is that of deleting.
    pub fn heading(&self, column: Column) -> &'static str {
        if column == Column::Modified && self.is_bin() { "Deleted" } else { column.title() }
    }

    /// What the footer offers in the bin, and among duplicates.
    pub fn footer_action(&self) -> Option<Action> {
        let action = match self.chosen.count {
            0 if self.finds_same() => Action::ChooseCopies,
            0 => Action::EmptyBin,
            _ => Action::PutBack,
        };
        (self.notice.is_none() && !self.arriving && self.can(action)).then_some(action)
    }

    /// What Enter does with the entry under the cursor.
    pub fn enter_words(&self) -> &'static str {
        if self.is_bin() { "Put it back" } else { "Open" }
    }

    /// Has what is chosen put back to where it was.
    pub(super) fn put_back(&mut self) {
        if !self.is_bin() || self.arriving {
            return;
        }
        let paths = self.chosen_paths();
        if paths.is_empty() {
            self.notice = Some("Nothing is chosen".into());
        } else {
            self.ask_for(Job::PutBack(paths));
        }
    }

    /// Asks whether everything in the bin is to be deleted for good: what is in the list, and nothing that comes later.
    pub(super) fn empty_bin(&mut self) {
        if !self.is_bin() || self.arriving || self.query().is_some() {
            return;
        }
        if self.entries.is_empty() {
            return self.did("There is nothing in the Recycle Bin".into());
        }
        let paths: Vec<PathBuf> = self.entries.iter().map(|entry| self.here().join(entry.file_name())).collect();
        let count = match paths.len() {
            1 => "1 item".into(),
            count => format!("{count} items"),
        };
        self.ask_about(Job::Delete { paths, for_good: true }, "This cannot be undone.");
        if let Some(question) = &mut self.question {
            question.what = format!("Everything in the Recycle Bin, {count}");
        }
    }

    /// Goes to the bin and asks whether to empty it, once it is seen what is in there.
    pub(super) fn go_and_empty_bin(&mut self) -> Option<Ask> {
        self.end_naming();
        if self.is_bin() && self.query().is_none() {
            self.empty_bin();
            return None;
        }
        let ask = if self.is_bin() { self.end_search() } else { self.go(bin::PLACE.into()) };
        self.empties = true;
        ask
    }

    /// The name of the one, or how many there are. One in the bin has the name it had.
    pub(super) fn called(&self, paths: &[PathBuf]) -> String {
        let one = if let [one] = paths { one } else { return question::what(paths) };
        let known = self.entries.iter().filter(|_| bin::holds(one)).find(|entry| Path::new(entry.file_name()) == one);
        known.map_or_else(|| question::what(paths), |entry| entry.name.clone())
    }

    /// These are back from the bin: says where, when that shows nowhere here.
    pub(super) fn say_back(&mut self, back: &[PathBuf]) {
        if !self.is_bin() || self.notice.is_some() {
            return;
        }
        let words = match back {
            [] => return,
            [one] => {
                let folder = one.parent().unwrap_or(one).display();
                format!("{} is back in {folder}", question::what(back))
            }
            all => format!("{} items are back where they were", all.len()),
        };
        self.did(words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::drag::Wants;
    use crate::logic::{Target, vk};
    use files_core::entry::Entry;
    use files_core::history::Step;
    use files_core::views::Kind;
    use files_services::{Group, Place, Told};
    use mochi_ui::edit::Modifiers;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
    const KEPT: &str = r"C:\$Recycle.Bin\S-1\";

    fn at(name: &str) -> PathBuf {
        Path::new(KEPT).join(name)
    }

    fn deleted() -> Vec<Entry> {
        let one = |was: &str, kept: &str, folder| Entry::binned(Path::new(was), at(kept), folder, 5, 7);
        vec![one(r"C:\work\a.txt", "$R1.txt", false), one(r"D:\b", "$R2", true), one(r"C:\old\a.txt", "$R3.txt", false)]
    }

    fn state() -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.listed(Ok(vec![Entry::new("c.txt".into(), false, 1, 0, false)]));
        let place = |name: &str, path: &str| Place { name: name.into(), path: path.into(), group: Group::Own };
        s.set_places(vec![place("Home", r"C:\me"), place(bin::NAME, bin::PLACE)]);
        s
    }

    /// The bin, opened from the sidebar.
    fn bin() -> State {
        let mut s = state();
        assert_eq!(s.press(&Target::Place(1), 1, NONE), Some(Ask::Read));
        s.listed(Ok(deleted()));
        s
    }

    #[test]
    fn it_is_a_place_with_a_name_and_nothing_above_it() {
        let mut s = bin();
        assert_eq!((s.title().as_str(), s.crumbs().len(), s.at_place()), ("Recycle Bin", 1, Some(1)));
        assert!(!s.can_go(Step::Up) && s.key(vk::BACKSPACE, NONE).is_none());
        assert_eq!((s.order, s.heading(Column::Modified)), (bin::ORDER, "Deleted"));
        // The program can be started with it.
        let mut session = files_core::session::Session::default();
        session.show(bin::PLACE.into());
        assert_eq!(State::of_session(session, Default::default(), Default::default()).unwrap().order, bin::ORDER);
        s.key(vk::THREE, Modifiers { shift: true, ..CTRL });
        assert_eq!((s.kind(), s.neighbours().count()), (Kind::Columns, 0));
        s.key(vk::DOWN, NONE);
        s.key(vk::DOWN, NONE);
        assert!(!s.follow_cursor() && s.key(vk::RIGHT, NONE).is_none() && s.is_bin(), "nobody goes into what is in it");
        assert_eq!(s.key(vk::LEFT, Modifiers { alt: true, ..NONE }), Some(Ask::Read));
        assert_eq!(s.heading(Column::Modified), "Modified");
    }

    #[test]
    fn enter_puts_back_and_a_double_click_only_looks() {
        let mut s = bin();
        s.press(&Target::Row(0), 1, NONE);
        assert!(s.press(&Target::Row(0), 2, NONE).is_none() && s.looks_over());
        s.key(vk::ESCAPE, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        assert!(s.key(vk::ENTER, NONE).is_none());
        assert_eq!(s.jobs(), [Job::PutBack(vec![at("$R1.txt"), at("$R3.txt")])]);
        let entry = Entry::new("a.txt".into(), false, 1, 0, false);
        s.told(Told::Restored { back: vec![(r"C:\work\a.txt".into(), entry)], problem: None });
        assert_eq!(s.notice.as_deref(), Some(r"a.txt is back in C:\work"));
    }

    #[test]
    fn deleting_there_is_for_good_and_always_asked() {
        let mut s = bin();
        for held in [NONE, SHIFT] {
            s.press(&Target::Row(1), 1, NONE);
            s.key(vk::DELETE, held);
            assert_eq!(s.question.as_ref().unwrap().what, "b", "by the name it had");
            assert!(s.jobs().is_empty());
            s.press(&Target::Answer(1), 1, NONE);
            assert_eq!(s.jobs(), [Job::Delete { paths: vec![at("$R2")], for_good: true }]);
        }
    }

    #[test]
    fn emptying_it_from_the_sidebar_shows_first_what_goes() {
        let mut s = state();
        s.press_right(Some(&Target::Place(1)));
        assert_eq!(s.press(&Target::Line(0), 1, NONE), Some(Ask::Read));
        assert!(s.question.is_none(), "not before it is known what is in there");
        s.listed(Ok(deleted()));
        assert_eq!(s.question.as_ref().unwrap().what, "Everything in the Recycle Bin, 3 items");
        // Something else is deleted while the question is there.
        let mut more = deleted();
        more.push(Entry::binned(Path::new(r"C:\new"), at("$R4"), false, 1, 9));
        s.listed(Ok(more));
        s.key(vk::TAB, NONE);
        s.key(vk::ENTER, NONE);
        let paths = ["$R1.txt", "$R2", "$R3.txt"].map(at).to_vec();
        assert_eq!(s.jobs(), [Job::Delete { paths, for_good: true }], "only what was shown");
        s.listed(Ok(Vec::new()));
        assert!(s.question.is_none() && !s.can(Action::EmptyBin));
        // Given up on the way there.
        let mut s = state();
        s.press_right(Some(&Target::Place(1)));
        s.key(vk::ENTER, NONE);
        s.press(&Target::Place(0), 1, NONE);
        s.listed(Ok(deleted()));
        assert!(s.question.is_none());
    }

    #[test]
    fn nothing_else_is_done_with_what_is_in_it() {
        let mut s = bin();
        s.key(vk::A, CTRL);
        for (key, held) in [(vk::C, CTRL), (vk::X, CTRL), (vk::V, CTRL), (vk::F2, NONE)] {
            s.notice = None;
            assert!(s.key(key, held).is_none() && s.notice.is_some(), "{key}");
        }
        s.press(&Target::Row(1), 1, NONE);
        for key in [vk::N, vk::F, vk::D, vk::I] {
            assert!(s.key(key, Modifiers { shift: true, ..CTRL }).is_none());
        }
        assert!(s.key(vk::ENTER, CTRL).is_none() && s.key(vk::ENTER, Modifiers { alt: true, ..NONE }).is_none());
        assert!(s.jobs().is_empty() && s.places.len() == 2 && s.renaming().is_none());
        assert!(s.lift(1, (0.0, 0.0)) && s.pull((50.0, 0.0)).is_none(), "nor dragged out by the name Windows gave it");
        let words = Ask::Text(r"D:\b".into());
        assert_eq!(s.key(vk::C, Modifiers { shift: true, ..CTRL }), Some(words), "where it was");
    }

    #[test]
    fn what_is_dropped_on_it_is_deleted_whatever_drive_it_is_on() {
        let wants = Wants { ctrl: false, shift: false, copy: true, moves: true };
        let dropped = |s: &mut State, target: Target, wants| {
            s.drag_enters(vec![r"E:\x".into()]);
            let moves = s.drag_over(Some(&target), None, (0.0, 0.0), wants, Instant::now());
            let words = s.drag_words().unwrap().0;
            s.dropped();
            (moves, words)
        };
        let job = [Job::Delete { paths: vec![r"E:\x".into()], for_good: false }];
        let mut s = state();
        assert_eq!(dropped(&mut s, Target::Place(1), wants), (Some(true), "Move x to Recycle Bin".into()));
        assert_eq!(s.jobs(), job);
        let mut s = bin();
        for target in [Target::Space, Target::Row(1)] {
            assert_eq!(dropped(&mut s, target, wants).0, Some(true));
            assert_eq!(s.jobs(), job, "beside what is in there, not into it");
        }
        // Whoever has the files lets them be copied only, or the user wants just that.
        for wants in [Wants { moves: false, ..wants }, Wants { ctrl: true, ..wants }] {
            assert_eq!(dropped(&mut s, Target::Space, wants).0, None);
        }
        assert!(s.jobs().is_empty());
    }
}
