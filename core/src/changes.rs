//! Changing a list in place: what is new, gone or renamed goes where it belongs, and everything else stays as it was.

use std::collections::HashMap;
use std::ffi::OsString;

use crate::entry::{Entry, Order};

/// What happened to a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is new, or different now.
    Is(Entry),
    Gone(OsString),
    Renamed {
        from: OsString,
        to: Entry,
    },
}

/// So many new entries go into a list as it is. For more, a new list is quicker.
const FEW: usize = 128;
/// Up to so many are quicker to move all at once.
const ROTATED: usize = 8;

/// A place in a list, kept right while the list changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// May be the list's length when what was marked is gone and nothing came after it.
    pub index: usize,
    /// Whether it goes where its entry goes. Otherwise it stays among the entries around it.
    follows: bool,
}

impl Mark {
    pub fn on_entry(index: usize) -> Self {
        Self { index, follows: true }
    }

    pub fn at_place(index: usize) -> Self {
        Self { index, follows: false }
    }
}

/// What `changes` come to for each name, so that the list is gone through once however many there are.
#[derive(Default)]
struct Fates {
    /// For each name the list may have: which of `new` it became, or None when it is gone.
    old: HashMap<OsString, Option<usize>>,
    /// The entries to put in; None for those that did not last.
    new: Vec<Option<Entry>>,
    /// Where in `new` each name is now.
    now: HashMap<OsString, usize>,
}

impl Fates {
    fn of(changes: Vec<Change>) -> Self {
        let mut fates = Self::default();
        for change in changes {
            match change {
                Change::Is(entry) => fates.is(entry),
                Change::Gone(name) => fates.gone(name),
                Change::Renamed { from, to } => fates.renamed(from, to),
            }
        }
        // Many programs save by deleting or moving a file away and giving another its name: still the same to the
        // user.
        for (name, fate) in &mut fates.old {
            if fate.is_none_or(|i| fates.new[i].is_none()) {
                *fate = fates.now.get(name).copied();
            }
        }
        fates
    }

    fn put(&mut self, entry: Entry) -> usize {
        self.now.insert(entry.file_name().to_os_string(), self.new.len());
        self.new.push(Some(entry));
        self.new.len() - 1
    }

    fn is(&mut self, entry: Entry) {
        if let Some(&i) = self.now.get(entry.file_name()) {
            self.new[i] = Some(entry);
            return;
        }
        let name = entry.file_name().to_os_string();
        let i = self.put(entry);
        self.old.entry(name).or_insert(Some(i));
    }

    fn gone(&mut self, name: OsString) {
        match self.now.remove(&name) {
            Some(i) => self.new[i] = None,
            None => _ = self.old.entry(name).or_insert(None),
        }
    }

    fn renamed(&mut self, from: OsString, to: Entry) {
        if from != to.file_name() {
            // Whatever had the name before was replaced.
            self.gone(to.file_name().to_os_string());
        }
        if let Some(i) = self.now.remove(&from) {
            self.now.insert(to.file_name().to_os_string(), i);
            self.new[i] = Some(to);
        } else {
            let i = self.put(to);
            self.old.entry(from).or_insert(Some(i));
        }
    }
}

/// Puts `new` among `entries`, both in `order`, and keeps `marks` right. Of one that is in both, the new one stays. For many this
/// takes a fraction of what `apply` does.
pub fn merge(entries: &mut Vec<Entry>, new: Vec<Entry>, order: Order, marks: &mut [Mark]) {
    let old = std::mem::replace(entries, Vec::with_capacity(entries.len() + new.len()));
    let count = old.len();
    let mut new = new.into_iter().peekable();
    // In their order in the list, so that all of them are moved in one go.
    let mut at: Vec<usize> = (0..marks.len()).collect();
    at.sort_unstable_by_key(|&mark| marks[mark].index);
    let mut at = at.into_iter().peekable();
    for (i, entry) in old.into_iter().enumerate() {
        while let Some(before) = new.next_if(|new| order.compare(new, &entry).is_lt()) {
            entries.push(before);
        }
        while let Some(mark) = at.next_if(|&mark| marks[mark].index == i) {
            marks[mark].index = entries.len();
        }
        match new.next_if(|new| order.compare(new, &entry).is_eq()) {
            Some(mut new) => {
                (new.chosen, new.kept) = (entry.chosen, entry.kept);
                entries.push(new);
            }
            None => entries.push(entry),
        }
    }
    entries.extend(new);
    for mark in at {
        marks[mark].index += entries.len() - count;
    }
}

/// Makes `entries`, which are in `order`, what they are after `changes`, and keeps `marks` right. What was chosen
/// stays chosen, under a new name too.
pub fn apply(entries: &mut Vec<Entry>, changes: Vec<Change>, order: Order, marks: &mut [Mark]) {
    let mut fates = Fates::of(changes);
    // Most names differ from all changed ones in their length already, and need no hash.
    let mut lengths = vec![false; fates.old.keys().map(|name| name.len() + 1).max().unwrap_or(0)];
    fates.old.keys().for_each(|name| lengths[name.len()] = true);
    let mut out = Vec::new();
    // Which of the marks follow which of the new entries.
    let mut following: Vec<Option<usize>> = vec![None; marks.len()];
    for (i, entry) in entries.iter().enumerate() {
        let name = entry.file_name();
        if !lengths.get(name.len()).is_some_and(|&known| known) {
            continue;
        }
        let Some(&fate) = fates.old.get(name) else { continue };
        out.push(i);
        let Some(new) = fate else { continue };
        if let Some(entry_now) = &mut fates.new[new] {
            entry_now.chosen |= entry.chosen;
            entry_now.kept |= entry.kept;
            // Written to since, it may be the same as nothing any more.
            if entry_now.same == 0 && (entry_now.size, entry_now.modified) == (entry.size, entry.modified) {
                entry_now.same = entry.same;
            }
            for (mark, follows) in marks.iter().zip(&mut following) {
                if mark.index == i {
                    *follows = Some(new);
                }
            }
        }
    }
    for mark in marks.iter_mut() {
        mark.index -= out.partition_point(|&i| i < mark.index);
    }
    if !out.is_empty() {
        let (mut i, mut leaving) = (0, out.into_iter().peekable());
        entries.retain(|_| {
            i += 1;
            leaving.next_if_eq(&(i - 1)).is_none()
        });
    }

    let mut new: Vec<(usize, Entry)> =
        fates.new.into_iter().enumerate().filter_map(|(i, entry)| Some((i, entry?))).collect();
    if new.is_empty() {
        return;
    }
    new.sort_unstable_by(|(_, a), (_, b)| order.compare(a, b));
    // Before which of the entries that stay each new one goes.
    let places: Vec<usize> =
        new.iter().map(|(_, new)| entries.partition_point(|entry| order.compare(entry, new).is_lt())).collect();
    for (mark, follows) in marks.iter_mut().zip(following) {
        let followed = follows.and_then(|follows| new.iter().position(|(i, _)| *i == follows));
        mark.index = match followed {
            // An entry that only has a new date or size goes back between the same two, and so does its place.
            Some(at) if mark.follows || places[at] == mark.index => places[at] + at,
            _ => mark.index + places.partition_point(|&place| place <= mark.index),
        };
    }
    if new.len() <= FEW {
        // In the list itself, from its end: what comes after each new one moves up by as many as are still to come.
        if entries.capacity() - entries.len() < new.len() {
            entries.reserve_exact(new.len() + entries.len() / 32);
        }
        let mut end = entries.len();
        entries.extend(new.into_iter().map(|(_, entry)| entry));
        for (before, place) in places.into_iter().enumerate().rev() {
            let up = before + 1;
            if up <= ROTATED {
                entries[place..end + up].rotate_right(up);
            } else {
                // The new ones go down past those that move up, in turn, and the last of them has to end here.
                (place..end).rev().for_each(|i| entries.swap(i, i + up));
                let moved = (end - place) % up;
                entries[place..place + up].rotate_left(moved);
            }
            end = place;
        }
        return;
    }
    let mut merged = Vec::with_capacity(entries.len() + new.len());
    let mut taken = 0;
    let mut rest = std::mem::take(entries).into_iter();
    for ((_, entry), place) in new.into_iter().zip(places) {
        merged.extend(rest.by_ref().take(place - taken));
        merged.push(entry);
        taken = place;
    }
    merged.extend(rest);
    *entries = merged;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{Column, sort};

    fn file(name: &str) -> Entry {
        Entry::new(name.into(), false, 0, 0, false)
    }

    fn renamed(from: &str, to: &str) -> Change {
        Change::Renamed { from: from.into(), to: file(to) }
    }

    fn gone(name: &str) -> Change {
        Change::Gone(name.into())
    }

    /// The names after `changes` to a, b, c, d and e, and what a mark on c follows.
    fn after(changes: Vec<Change>) -> (String, usize) {
        let mut entries: Vec<Entry> = ["a", "b", "c", "d", "e"].map(file).into();
        entries[2].chosen = true;
        let mut marks = [Mark::on_entry(2)];
        apply(&mut entries, changes, Order::default(), &mut marks);
        let chosen = entries.iter().position(|entry| entry.chosen);
        assert!(chosen.is_none_or(|i| i == marks[0].index), "what is chosen and the mark go together");
        (entries.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>().join(" "), marks[0].index)
    }

    #[test]
    fn a_mark_goes_with_its_entry_or_to_what_took_its_place() {
        assert_eq!(after(vec![Change::Is(file("aa")), gone("e")]), ("a aa b c d".into(), 3));
        assert_eq!(after(vec![renamed("c", "x"), renamed("x", "f")]), ("a b d e f".into(), 4));
        assert_eq!(after(vec![gone("c"), gone("a")]), ("b d e".into(), 1));
        assert_eq!(after(vec![gone("c"), gone("d"), gone("e")]), ("a b".into(), 2), "past the end");
        assert_eq!(after(vec![]), ("a b c d e".into(), 2));
    }

    #[test]
    fn a_duplicate_stays_one_under_another_name_but_not_with_other_contents() {
        let mut entries: Vec<Entry> = ["a", "b"].map(file).into();
        entries.iter_mut().for_each(|entry| entry.same = 1);
        let written = Entry::new("b".into(), false, 7, 0, false);
        apply(&mut entries, vec![renamed("a", "c"), Change::Is(written)], Order::default(), &mut []);
        let same: Vec<_> = entries.iter().map(|entry| (entry.name.as_str(), entry.same)).collect();
        assert_eq!(same, [("c", 1), ("b", 0)]);
    }

    #[test]
    fn a_file_saved_by_replacing_it_is_still_the_same() {
        let new = || Change::Is(file("c.tmp"));
        let expected = ("a b c d e".to_string(), 2);
        assert_eq!(after(vec![new(), gone("c"), renamed("c.tmp", "c")]), expected);
        assert_eq!(after(vec![new(), renamed("c", "c~"), renamed("c.tmp", "c"), gone("c~")]), expected);
        assert_eq!(after(vec![new(), renamed("c.tmp", "c")]), expected, "without a word of the old one");
        assert_eq!(after(vec![gone("c"), Change::Is(file("c"))]), expected);
    }

    #[test]
    fn names_may_swap_and_things_may_come_and_go() {
        assert_eq!(after(vec![renamed("c", "t"), renamed("d", "c"), renamed("t", "d")]), ("a b c d e".into(), 3));
        assert_eq!(after(vec![Change::Is(file("x")), gone("x"), gone("never there")]).0, "a b c d e");
        assert_eq!(after(vec![renamed("elsewhere", "bb")]), ("a b bb c d e".into(), 3));
        assert_eq!(after(vec![renamed("c", "C")]), ("a b C d e".into(), 2));
    }

    #[test]
    fn a_place_stays_when_its_entry_moves_away() {
        let sized = |name: &str, size| Entry::new(name.into(), false, size, 0, false);
        let mut entries = vec![sized("a", 1), sized("b", 2), sized("c", 3), sized("d", 4)];
        let order = Order { column: Column::Size, descending: false };
        let mut marks = [Mark::at_place(1), Mark::on_entry(1)];
        apply(&mut entries, vec![Change::Is(sized("b", 9))], order, &mut marks);
        assert_eq!(marks.map(|mark| mark.index), [1, 3]);
        assert_eq!(entries[1].name, "c");
        // Written to again and again, as a log is: nothing may move.
        apply(&mut entries, vec![Change::Is(sized("c", 3)), Change::Is(sized("aa", 1))], order, &mut marks);
        assert_eq!(marks.map(|mark| mark.index), [2, 4]);
        assert_eq!(entries[2].name, "c");
    }

    #[test]
    fn many_changes_leave_the_list_as_sorting_it_anew_would() {
        let mut entries: Vec<Entry> = (0..500).map(|i| file(&format!("{i}"))).collect();
        let changes = (0..500).step_by(3).flat_map(|i| {
            let from = i.to_string();
            [renamed(&from, &format!("{}x", 499 - i)), gone(&format!("{}", i + 1)), Change::Is(file(&format!("n{i}")))]
        });
        apply(&mut entries, changes.collect(), Order::default(), &mut []);
        let mut sorted = entries.clone();
        sort(&mut sorted, Order::default());
        assert_eq!(entries, sorted);
        assert_eq!(entries.len(), 500, "as many new ones as are gone");
    }

    #[test]
    fn however_many_new_ones_come_each_goes_where_it_belongs() {
        let mut state = 3u32;
        let mut next = |below: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) % below
        };
        for old in [0, 1, 5, 300] {
            for count in [1, ROTATED, ROTATED + 1, 60, FEW, FEW + 1] {
                let mut entries: Vec<Entry> = (0..old).map(|i| file(&format!("{} old {i}", next(500)))).collect();
                sort(&mut entries, Order::default());
                let under = entries.get(old / 2).cloned();
                let new: Vec<Entry> = (0..count).map(|i| file(&format!("{} new {i}", next(500)))).collect();
                let mut expected = [entries.clone(), new.clone()].concat();
                sort(&mut expected, Order::default());
                let mut marks = [Mark::on_entry(old / 2)];
                apply(&mut entries, new.into_iter().map(Change::Is).collect(), Order::default(), &mut marks);
                assert_eq!(entries, expected, "{count} into {old}");
                assert!(under.is_none_or(|under| entries[marks[0].index] == under));
            }
        }
    }

    /// Run with `--release --ignored --nocapture`; the budget for the interface thread is 8 ms.
    #[test]
    #[ignore = "measures"]
    fn measure_a_busy_moment_in_a_large_folder() {
        let mut entries: Vec<Entry> = (0..100_000).map(|i| file(&format!("some file {i}.txt"))).collect();
        sort(&mut entries, Order::default());
        for round in 0..5 {
            let name = |round: i32, i: i32| match round {
                0 => format!("some file {i}.txt"),
                round => format!("some file {i} {round}.txt"),
            };
            let changes = (0..500).map(|i| renamed(&name(round, i * 199), &name(round + 1, i * 199))).collect();
            let start = std::time::Instant::now();
            apply(&mut entries, changes, Order::default(), &mut [Mark::on_entry(5000)]);
            println!("{:?}", start.elapsed());
        }
    }

    #[test]
    fn many_new_ones_go_where_they_belong_and_marks_with_their_entries() {
        let entry = |name: &str| Entry::new(name.into(), !name.contains('.'), 0, 0, false);
        let list = |names: &str| {
            let mut out: Vec<Entry> = names.split_whitespace().map(entry).collect();
            crate::entry::sort(&mut out, Order::default());
            out
        };
        let mut entries = list("b d.txt f.txt");
        entries[1].chosen = true;
        let mut marks = [2, 0, 1, 3].map(Mark::on_entry);
        merge(&mut entries, list("a c d.txt e.txt g.txt"), Order::default(), &mut marks);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d.txt", "e.txt", "f.txt", "g.txt"]);
        assert!(entries[3].chosen);
        assert_eq!(marks.map(|mark| mark.index), [5, 1, 3, 7]);
        merge(&mut entries, Vec::new(), Order::default(), &mut marks);
        assert_eq!((entries.len(), marks[0].index), (7, 5));
        let mut none = Vec::new();
        merge(&mut none, list("x y"), Order::default(), &mut []);
        assert_eq!(none.len(), 2);
    }

    #[test]
    #[ignore = "measures"]
    fn measure_a_busy_moment_after_another() {
        let mut entries: Vec<Entry> = (0..100_000).map(|i| file(&format!("some file {i}.txt"))).collect();
        sort(&mut entries, Order::default());
        for count in [1, 100, 500] {
            let mut times: Vec<_> = (0..60)
                .map(|round| {
                    let changes = (0..count).map(|n| Change::Is(file(&format!("new {round} {n}.txt")))).collect();
                    let start = std::time::Instant::now();
                    apply(&mut entries, changes, Order::default(), &mut [Mark::on_entry(5)]);
                    start.elapsed()
                })
                .collect();
            times.sort();
            println!("{count} new: middle {:?}, 95 of 100 {:?}", times[30], times[56]);
        }
    }
}
