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
    let (mut i, mut leaving) = (0, out.into_iter().peekable());
    entries.retain(|_| {
        i += 1;
        leaving.next_if_eq(&(i - 1)).is_none()
    });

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
}
