//! Choosing files in the list by what is typed: a part of the name, `*.jpg`, or `type:`, `size:` and `date:` as in a
//! search. The choice is seen while typing; Enter keeps it, and Escape brings back the one from before.

use files_core::search::{Filter, Query};
use mochi_ui::edit::{self, Clipboard, Editor, Modifiers};

use super::{Area, Ask, State, vk};

/// The field for it, while it is there. What was chosen before is `Entry::kept`.
#[derive(Clone, Debug, Default)]
pub struct Choosing {
    pub text: Editor,
    /// What is wrong with the text. The choice stays that of the last one that was right.
    pub problem: Option<String>,
    /// Something is asked for.
    asks: bool,
}

impl State {
    pub(super) fn begin_choosing(&mut self) {
        self.end_naming();
        self.let_go();
        self.close_preview();
        (self.typing, self.picking, self.menu) = (None, None, None);
        self.leave_field();
        self.area = Area::List;
        self.typed.clear();
        if self.arriving || self.entries.is_empty() {
            return;
        }
        self.entries.iter_mut().for_each(|entry| entry.kept = entry.chosen);
        self.choosing = Some(Choosing::default());
    }

    pub(super) fn edit_choosing(&mut self, edit: edit::Edit, clipboard: &dyn Clipboard) -> Option<Ask> {
        let changed = self.choosing.as_mut()?.text.apply(edit, clipboard) == edit::Change::Text;
        changed.then(|| self.choosing_changed()).flatten()
    }

    /// The text is another: what fits it is to be chosen.
    pub(super) fn choosing_changed(&mut self) -> Option<Ask> {
        let choosing = self.choosing.as_mut()?;
        let query = match Query::parse(&choosing.text) {
            Ok(query) if query.finds_same() => {
                choosing.problem = Some("Find duplicates with Ctrl+F, and choose among those".into());
                return None;
            }
            Ok(query) if query.looks_inside() => {
                choosing.problem =
                    Some("Files would have to be read for text:. Find them with Ctrl+F, and choose among those".into());
                return None;
            }
            Ok(query) => query,
            Err(problem) => {
                choosing.problem = Some(problem);
                return None;
            }
        };
        (choosing.problem, choosing.asks) = (None, !query.is_empty());
        if query.is_empty() {
            self.choose_kept();
            return None;
        }
        Some(Ask::Choose(query))
    }

    /// Chooses what `filter` lets through, and nothing else, with the first of it in sight.
    pub fn choose_fitting(&mut self, filter: &Filter) {
        if self.choosing.is_none() {
            return;
        }
        for entry in &mut self.entries {
            entry.chosen = filter.has(&(&*entry).into());
        }
        self.tally();
        if let Some(first) = self.entries.iter().position(|entry| entry.chosen) {
            self.show_row(first);
        }
    }

    fn choose_kept(&mut self) {
        self.entries.iter_mut().for_each(|entry| entry.chosen = entry.kept);
        self.tally();
    }

    /// The field goes and the choice stays, with the cursor on something of it.
    pub(super) fn end_choosing(&mut self) {
        if self.choosing.take().is_none() {
            return;
        }
        let on = self.cursor.and_then(|cursor| self.entries.get(cursor)).is_some_and(|entry| entry.chosen);
        if !on && let Some(first) = self.entries.iter().position(|entry| entry.chosen) {
            (self.cursor, self.anchor) = (Some(first), Some(first));
            self.show_row(first);
        }
    }

    /// A key other than the editing ones, while there is the field. False when it means what it always does, for what is
    /// chosen by now.
    pub(super) fn choosing_key(&mut self, key: u16, held: Modifiers) -> bool {
        if self.choosing.is_none() {
            return false;
        }
        match key {
            vk::ESCAPE => {
                self.choosing = None;
                self.choose_kept();
            }
            _ if held.ctrl || held.alt || (vk::F1..=vk::F24).contains(&key) => {
                self.end_choosing();
                return false;
            }
            vk::ENTER | vk::TAB | vk::DOWN | vk::PAGE_DOWN => self.end_choosing(),
            _ => {}
        }
        true
    }

    /// Something was asked for that no file here is like.
    pub fn fits_nothing(&self) -> bool {
        self.chosen.count == 0 && self.choosing.as_ref().is_some_and(|choosing| choosing.asks)
    }

    /// Chooses what is not chosen, in place of what is.
    pub(super) fn choose_others(&mut self) {
        self.entries.iter_mut().for_each(|entry| entry.chosen = !entry.chosen);
        self.tally();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Action, Target};
    use files_core::entry::Entry;
    use files_core::search::Clock;
    use files_services::Job;
    use mochi_ui::edit::{Edit, To};
    use std::cell::RefCell;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        let entry = |name: &str| Entry::new(name.into(), !name.contains('.'), 2000, 0, false);
        state.listed(Ok(["photos", "a.jpg", "b.txt", "c.JPG", "d.txt"].map(entry).into()));
        state
    }

    /// Does what the window does with what comes back.
    fn answer(s: &mut State, ask: Option<Ask>) {
        match ask {
            Some(Ask::Choose(query)) => s.choose_fitting(&query.by(&Clock { today: 0, begins: &|day| day * 86_400 })),
            ask => assert_eq!(ask, None),
        }
    }

    fn write(s: &mut State, text: &str) {
        for ch in text.chars() {
            let ask = s.type_char(ch, Instant::now());
            answer(s, ask);
        }
    }

    fn chosen(s: &State) -> String {
        let names: Vec<&str> = s.entries.iter().filter(|e| e.chosen).map(|e| e.name.as_str()).collect();
        assert_eq!(s.chosen.count, names.len());
        names.join(" ")
    }

    #[test]
    fn what_fits_is_chosen_while_typing_and_stays_with_enter() {
        let mut s = state();
        s.press(&Target::Row(4), 1, NONE);
        s.key(vk::A, BOTH);
        write(&mut s, "*.jpg");
        assert_eq!(chosen(&s), "a.jpg c.JPG", "and what was chosen before is not among them");
        s.key(vk::ENTER, NONE);
        assert!(s.choosing.is_none());
        assert_eq!((chosen(&s).as_str(), s.cursor), ("a.jpg c.JPG", Some(1)), "opens nothing");
        s.key(vk::DELETE, NONE);
        let paths = vec![r"C:\work\a.jpg".into(), r"C:\work\c.JPG".into()];
        assert_eq!(s.jobs(), [Job::Delete { paths, for_good: false }]);
    }

    #[test]
    fn escape_and_an_empty_field_bring_back_what_was_chosen() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.press(&Target::Row(4), 1, CTRL);
        s.key(vk::A, BOTH);
        assert_eq!(chosen(&s), "photos d.txt", "until something is typed");
        write(&mut s, "type:photo");
        assert_eq!(chosen(&s), "a.jpg c.JPG");
        let ask = s.edit(Edit::Erase(To::Start), &RefCell::default());
        answer(&mut s, ask);
        assert_eq!(chosen(&s), "photos d.txt");
        write(&mut s, "zzz");
        assert!(chosen(&s).is_empty() && s.fits_nothing());
        s.key(vk::ESCAPE, NONE);
        assert_eq!((chosen(&s).as_str(), s.cursor, s.choosing.is_none()), ("photos d.txt", Some(4), true));
    }

    #[test]
    fn a_mistake_is_said_and_changes_nothing() {
        let mut s = state();
        s.key(vk::A, BOTH);
        write(&mut s, "size:1kb");
        assert_eq!(chosen(&s), "a.jpg b.txt c.JPG d.txt");
        write(&mut s, "x");
        assert!(s.problem_typed().is_some());
        assert_eq!(chosen(&s), "a.jpg b.txt c.JPG d.txt");
    }

    #[test]
    fn no_file_is_read_to_choose_it() {
        let mut s = state();
        s.key(vk::A, BOTH);
        write(&mut s, "*.txt text:a");
        assert!(s.problem_typed().is_some_and(|words| words.contains("Ctrl+F")));
        assert_eq!(chosen(&s), "b.txt d.txt", "as before that word");
    }

    #[test]
    fn a_shortcut_or_a_click_is_about_what_is_chosen_by_then() {
        let mut s = state();
        s.key(vk::A, BOTH);
        write(&mut s, ".txt");
        s.key(vk::F2, NONE);
        assert!(s.many.is_some() && s.choosing.is_none());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::A, BOTH);
        write(&mut s, ".jpg");
        s.right_click(Some(&Target::Row(3)), (100.0, 100.0));
        assert_eq!((s.subject().as_str(), s.choosing.is_none()), ("2 items", true));
        s.key(vk::ESCAPE, NONE);
        s.key(vk::A, BOTH);
        s.press(&Target::Row(2), 1, NONE);
        assert_eq!((chosen(&s).as_str(), s.choosing.is_none()), ("b.txt", true));
    }

    #[test]
    fn it_chooses_among_what_a_search_has_found() {
        let mut s = state();
        s.key(vk::F, CTRL);
        let _ = s.type_char('a', Instant::now());
        let below = |name: &str| Entry::new(name.into(), false, 0, 0, false).below("x".as_ref());
        s.listed(Ok(vec![below("a.jpg"), below("a.txt")]));
        s.key(vk::ENTER, NONE);
        s.key(vk::A, BOTH);
        write(&mut s, "*.txt");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.asked(), Some("a"), "the search is still there");
        assert_eq!(s.chosen_paths(), [std::path::PathBuf::from(r"C:\work\x\a.txt")]);
    }

    #[test]
    fn the_field_goes_with_the_folder() {
        let mut s = state();
        s.key(vk::A, BOTH);
        s.key(vk::UP, Modifiers { alt: true, ..NONE });
        assert!(s.choosing.is_none());
        s.key(vk::A, BOTH);
        assert!(s.choosing.is_none(), "the rows are still those of the folder before");
        s.listed(Ok(vec![]));
        s.key(vk::A, BOTH);
        assert!(s.choosing.is_none(), "nothing to choose");
    }

    #[test]
    fn the_others_are_chosen_instead() {
        let mut s = state();
        assert!(!s.can(Action::ChooseOthers), "of nothing they are everything");
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        s.act(Action::ChooseOthers);
        assert_eq!(chosen(&s), "photos c.JPG d.txt");
        s.act(Action::ChooseOthers);
        assert_eq!(chosen(&s), "a.jpg b.txt");
        s.key(vk::A, CTRL);
        assert!(!s.can(Action::ChooseOthers));
    }

    #[test]
    fn hidden_files_are_shown_and_not_again_in_both_folders() {
        let mut s = state();
        s.wide = true;
        s.split();
        assert_eq!(s.key(vk::H, CTRL), Some(Ask::All));
        assert!(s.config.view.hidden && s.other().unwrap().config.view.hidden);
        assert_eq!(s.action_words(Action::Hidden), "Do not show hidden files");
        assert_eq!(s.key(vk::H, CTRL), Some(Ask::All));
        assert!(!s.config.view.hidden && !s.other().unwrap().config.view.hidden);
    }
}
