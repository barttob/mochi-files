//! Files that are there more than once, as Ctrl+F finds them with `is:duplicate`: which of them are too many, choosing those, and
//! that nobody deletes the last one without having been asked.

use std::ops::Range;
use std::path::Path;

use files_core::entry::Entry;
use files_core::sizes;
use files_services::{Job, Stamp};
use mochi_ui::edit::Editor;

use super::{Area, Ask, State};

/// What finds them.
const ASKED: &str = "is:duplicate ";

/// Where in `entries` those are that are the same, one range for each; some have only one left.
fn groups(entries: &[Entry]) -> impl Iterator<Item = Range<usize>> {
    let mut at = 0;
    entries.chunk_by(|a, b| a.same == b.same).filter_map(move |same| {
        at += same.len();
        (same[0].same > 0).then_some(at - same.len()..at)
    })
}

/// The one of `same` that people would call the first: in the fewest folders, then with the shortest name, as copies have
/// something added to theirs.
fn first(entries: &[Entry], same: Range<usize>) -> usize {
    let least = |i: &usize| {
        let entry = &entries[*i];
        (Path::new(entry.file_name()).components().count(), entry.name.chars().count(), *i)
    };
    same.clone().min_by_key(least).unwrap_or(same.start)
}

impl State {
    /// Whether the list is of duplicates.
    pub fn finds_same(&self) -> bool {
        self.query().is_some_and(|query| query.finds_same())
    }

    /// Looks for duplicates here and below. More can be typed behind what asks for them.
    pub(super) fn find_same(&mut self) -> Option<Ask> {
        self.find();
        self.search.as_mut()?.text = Editor::from(ASKED);
        self.search_changed()
    }

    /// Whether some of the list could go, and one of each would be left.
    pub(super) fn has_copies(&self) -> bool {
        self.finds_same()
            && !self.arriving
            && self.entries.windows(2).any(|two| two[0].same > 0 && two[0].same == two[1].same)
    }

    /// Chooses all but one of each.
    pub(super) fn choose_copies(&mut self) {
        if !self.has_copies() {
            return;
        }
        self.entries.iter_mut().for_each(|entry| entry.chosen = true);
        let kept: Vec<usize> = groups(&self.entries).map(|same| first(&self.entries, same)).collect();
        for i in kept {
            self.entries[i].chosen = false;
        }
        // Not known to be a copy of anything any more.
        self.entries.iter_mut().filter(|entry| entry.same == 0).for_each(|entry| entry.chosen = false);
        self.tally();
        self.leave_field();
        self.area = Area::List;
        let on = self.entries.iter().position(|entry| entry.chosen);
        (self.cursor, self.anchor) = (on, on);
        if let Some(on) = on {
            self.show_row(on);
        }
    }

    /// Which copy of its file the entry at `index` is, of how many. None when it is the only one.
    pub fn copy_of(&self, index: usize) -> Option<(usize, usize)> {
        let same = self.entries.get(index).map(|entry| entry.same).filter(|same| *same > 0)?;
        let alike = |entry: &&Entry| entry.same == same;
        let before = self.entries[..index].iter().rev().take_while(alike).count();
        let count = before + self.entries[index..].iter().take_while(alike).count();
        (count > 1).then_some((before + 1, count))
    }

    /// Whether other files begin with the entry at `index` than those before it.
    pub fn begins_others(&self, index: usize) -> bool {
        let same = |index: usize| self.entries.get(index).map_or(0, |entry| entry.same);
        index > 0 && same(index) != same(index - 1)
    }

    /// The job that deletes what is chosen among duplicates, and whether none would be left of some of them. The job looks
    /// first whether those that stay are still there.
    pub(super) fn delete_copies(&self, for_good: bool) -> (Job, bool) {
        let (mut all, mut last) = (Vec::new(), false);
        for same in groups(&self.entries).map(|same| &self.entries[same]) {
            let count = same.iter().filter(|entry| entry.chosen).count();
            last |= count == same.len();
            if count > 0 && count < same.len() {
                all.extend(same.iter().map(|entry| Stamp {
                    path: self.here().join(entry.file_name()),
                    size: entry.size,
                    modified: entry.modified,
                }));
            }
        }
        let paths = self.chosen_paths();
        (
            if all.is_empty() { Job::Delete { paths, for_good } } else { Job::DeleteCopies { paths, for_good, all } },
            last,
        )
    }

    /// How many there are too many, in words, once or as far as they are known.
    pub(super) fn same_words(&self) -> String {
        let (mut files, mut copies, mut bytes) = (0, 0, 0);
        for same in groups(&self.entries).filter(|same| same.len() > 1) {
            let more = same.len() - 1;
            files += 1;
            copies += more;
            bytes += self.entries[same.start].size * more as u64;
        }
        let of = if files == 1 { "1 file".into() } else { format!("{files} files") };
        let what = if copies == 1 { "1 copy".into() } else { format!("{copies} copies") };
        match copies {
            0 if self.reading => "Comparing files…".into(),
            _ if self.reading => format!("Comparing files… {what} of {of} so far"),
            0 if self.entries.is_empty() => "No duplicates".into(),
            0 => "No duplicates left".into(),
            _ => format!("{what} more than needed of {of}, {}", sizes::words(bytes)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Action, Target, vk};
    use files_services::{Searched, Told};
    use mochi_ui::edit::Modifiers;
    use std::path::PathBuf;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

    fn entry(path: &str, same: u32) -> Entry {
        let path = Path::new(path);
        let mut entry = Entry::new(path.file_name().unwrap().into(), false, 1 << 20, 5, false);
        entry.same = same;
        entry.below(path.parent().unwrap())
    }

    /// Three of one photo and two of a text.
    fn found() -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.listed(Ok(vec![entry("x.txt", 0)]));
        assert_eq!(s.act(Action::Duplicates), Some(Ask::Read));
        assert_eq!((s.asked(), s.found_words().as_deref()), (Some(ASKED), Some("Comparing files…")));
        let mut all = vec![
            entry(r"backup\a.jpg", 1),
            entry("a (2).jpg", 1),
            entry("a.jpg", 1),
            entry(r"b\t.txt", 4),
            entry(r"c\t.txt", 4),
        ];
        files_core::entry::sort(&mut all, s.order);
        s.part(all);
        s.searched(Searched::default());
        s
    }

    fn at(path: &str) -> PathBuf {
        Path::new(r"C:\work").join(path)
    }

    fn chosen(s: &State) -> Vec<String> {
        s.entries.iter().filter(|e| e.chosen).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn all_but_the_first_of_each_are_chosen_and_deleted_after_a_look() {
        let mut s = found();
        assert_eq!(s.found_words().unwrap(), "3 copies more than needed of 2 files, 3.0 MB");
        assert_eq!(s.footer_action(), Some(Action::ChooseCopies));
        s.act(Action::ChooseCopies);
        assert_eq!(chosen(&s), ["a (2).jpg", r"backup\a.jpg", r"c\t.txt"], "a.jpg and the first t.txt stay");
        s.key(vk::DELETE, NONE);
        let [Job::DeleteCopies { paths, for_good: false, all }] = &s.jobs()[..] else { panic!() };
        assert_eq!((paths.len(), all.len()), (3, 5), "all of them have to be as they were");
        assert_eq!(all[1], Stamp { path: at("a.jpg"), size: 1 << 20, modified: 5 });
        s.told(Told::Deleted { gone: paths.clone(), no_bin: vec![], back: vec![], problem: None });
        assert_eq!((s.entries.len(), s.found_words().unwrap().as_str()), (2, "No duplicates left"));
        assert!(!s.can(Action::ChooseCopies) && s.footer_action().is_none(), "one of each is left, and is not offered");
        s.act(Action::ChooseCopies);
        assert!(chosen(&s).is_empty());
    }

    #[test]
    fn the_last_one_goes_only_after_a_question() {
        for (held, for_good) in [(NONE, false), (SHIFT, true)] {
            let mut s = found();
            s.press(&Target::Row(0), 1, NONE);
            s.key(vk::A, CTRL);
            s.key(vk::DELETE, held);
            let question = s.question.clone().expect("none would be left");
            assert!(s.jobs().is_empty() && question.more.starts_with("Every copy"));
            assert_eq!(question.title(), if for_good { "Delete for good?" } else { "Delete every copy?" });
            s.key(vk::ENTER, NONE);
            assert!(s.jobs().is_empty(), "the keyboard is on what changes nothing");
            s.key(vk::DELETE, held);
            s.key(vk::RIGHT, NONE);
            s.key(vk::ENTER, NONE);
            assert!(
                matches!(&s.jobs()[..], [Job::Delete { paths, for_good: is }] if paths.len() == 5 && *is == for_good)
            );
        }
        // Of one all, and of the other some.
        let mut s = found();
        s.press(&Target::Row(3), 1, NONE);
        s.press(&Target::Row(4), 1, CTRL);
        s.press(&Target::Row(0), 1, CTRL);
        s.key(vk::DELETE, NONE);
        s.key(vk::RIGHT, NONE);
        s.key(vk::ENTER, NONE);
        assert!(matches!(&s.jobs()[..], [Job::DeleteCopies { paths, all, .. }] if paths.len() == 3 && all.len() == 3));
    }

    #[test]
    fn groups_stay_together_and_are_told_apart() {
        let mut s = found();
        s.press(&Target::Column(files_core::entry::Column::Size), 1, NONE);
        s.press(&Target::Column(files_core::entry::Column::Size), 1, NONE);
        assert_eq!(s.entries.iter().map(|entry| entry.same).collect::<Vec<_>>(), [1, 1, 1, 4, 4]);
        assert_eq!((0..5).filter(|i| s.begins_others(*i)).collect::<Vec<_>>(), [3]);
        assert_eq!((s.copy_of(2), s.copy_of(3), s.copy_of(9)), (Some((3, 3)), Some((1, 2)), None));
    }

    #[test]
    fn they_are_not_looked_for_where_nothing_can_be_deleted() {
        let mut s = found();
        s.key(vk::ESCAPE, NONE);
        s.archived = true;
        assert!(!s.can(Action::Duplicates));
        s.key(vk::F, CTRL);
        assert_eq!(s.type_over("is:duplicate"), None);
        assert!(s.problem_typed().is_some_and(|words| words.starts_with("Duplicates")));
        s.archived = false;
        s.key(vk::ESCAPE, NONE);
        s.key(vk::A, Modifiers { shift: true, ..CTRL });
        assert_eq!(s.type_over("is:duplicate"), None);
        assert!(s.problem_typed().is_some_and(|words| words.contains("Ctrl+F")));
    }
}
