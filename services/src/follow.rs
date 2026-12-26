//! Reading a folder and then following its changes, on one thread for as long as the folder is shown.

use std::cell::OnceCell;
use std::path::PathBuf;

use files_core::changes::Change;
use files_core::entry::{Entry, Order, sort};
use files_core::rules::{Rule, Rules};
use files_windows::watch::{self, Event, Stop, Watch};

use crate::read;

pub(crate) struct Follow {
    pub folder: PathBuf,
    pub hidden: bool,
    pub order: Order,
    /// Tell a folder that takes long in parts, because nothing of it is shown yet.
    pub parts: bool,
    /// Ends the following; without one the folder is read once.
    pub stop: Option<Stop>,
    /// What is in the folder says how it is shown, if anything does.
    pub rules: Option<Rules>,
    /// The order is the user's own for this folder, whatever a rule says.
    pub ordered: bool,
    /// The rule for what is in it, once some of it is known. It stays the same from then on.
    pub rule: OnceCell<Option<Rule>>,
}

/// What there is to tell of the folder.
#[derive(Debug)]
pub(crate) enum Told {
    /// Some of what is in it, in order; the rest is still being read.
    Part(Vec<Entry>, Option<Rule>),
    /// Everything in it, in order.
    All(Result<Vec<Entry>, String>, Option<Rule>),
    Changes(Vec<Change>),
}

impl Follow {
    pub(crate) fn run(&self, overtaken: &dyn Fn() -> bool, tell: &dyn Fn(Told)) {
        // Before reading, so that nothing between the two is missed. A change that was read already does no harm.
        let watch = self.stop.as_ref().and_then(|stop| Watch::start(&self.folder, stop).ok());
        if !self.read(self.parts, overtaken, tell) {
            return;
        }
        let Some(mut watch) = watch else { return };
        watch.follow_ejecting();
        loop {
            match watch.wait() {
                Event::Changes(changes) => {
                    let changes: Vec<Change> = changes.into_iter().flat_map(|change| self.known(change)).collect();
                    if !changes.is_empty() {
                        tell(Told::Changes(changes));
                    }
                }
                Event::Unknown => {
                    if !self.read(false, overtaken, tell) {
                        return;
                    }
                }
                Event::Ended => {
                    // Says that the folder is gone, if it is.
                    self.read(false, overtaken, tell);
                    return;
                }
                Event::Stopped => return,
            }
        }
    }

    /// Puts them in order, by the rule for them if there is one, which this gives.
    fn sort(&self, entries: &mut [Entry]) -> Option<Rule> {
        let rule = self.rule.get_or_init(|| self.rules.as_ref()?.of_entries(entries)).clone();
        let order = rule.as_ref().filter(|_| !self.ordered).map_or(self.order, |rule| rule.view().order);
        sort(entries, order);
        rule
    }

    /// Tells what the folder holds; false when that is no use to anybody any more.
    fn read(&self, parts: bool, overtaken: &dyn Fn() -> bool, tell: &dyn Fn(Told)) -> bool {
        let mut part = |entries: &[Entry]| {
            if parts {
                let mut entries = entries.to_vec();
                let rule = self.sort(&mut entries);
                tell(Told::Part(entries, rule));
            }
        };
        let read = read::folder(&self.folder, self.hidden, overtaken, &mut part);
        if overtaken() {
            return false;
        }
        let (entries, rule) = match read {
            Ok(mut entries) => {
                let rule = self.sort(&mut entries);
                (Ok(entries), rule)
            }
            Err(error) => (Err(read::words(&error)), None),
        };
        let readable = entries.is_ok();
        tell(Told::All(entries, rule));
        readable
    }

    /// `change` for the list, where an entry that must not show is as good as gone.
    fn known(&self, change: watch::Change) -> Vec<Change> {
        let entry = |found: watch::Found| {
            let name = found.name.clone();
            read::entry(found.name, found.attributes, found.size, found.written, self.hidden).ok_or(name)
        };
        match change {
            watch::Change::Is(found) => vec![entry(found).map_or_else(Change::Gone, Change::Is)],
            watch::Change::Gone(name) => vec![Change::Gone(name)],
            watch::Change::Renamed { from, to } => match entry(to) {
                Ok(to) => vec![Change::Renamed { from, to }],
                Err(name) => vec![Change::Gone(from), Change::Gone(name)],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::changes::apply;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn plain(folder: PathBuf) -> Follow {
        let (order, rule) = (Order::default(), OnceCell::new());
        Follow { folder, hidden: true, order, parts: false, stop: None, rules: None, ordered: false, rule }
    }

    #[test]
    fn a_folder_comes_in_the_order_of_the_rule_for_it() {
        let at = std::env::temp_dir().join(format!("mochi-files-ruled-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        for (name, size) in [("a.jpg", 1), ("b.jpg", 3), ("c.jpg", 2)] {
            std::fs::write(at.join(name), vec![0; size]).unwrap();
        }
        let config = files_core::config::Config::parse("[rules]\npictures = 'grid by size down'").unwrap();
        for (ordered, expected) in [(false, "b.jpg c.jpg a.jpg"), (true, "a.jpg b.jpg c.jpg")] {
            let follow = Follow { rules: Some(config.rules.clone()), ordered, ..plain(at.clone()) };
            follow.run(&|| false, &|told| {
                let Told::All(Ok(entries), Some(_)) = told else { panic!("{told:?}") };
                let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
                assert_eq!(names.join(" "), expected);
            });
        }
        std::fs::remove_dir_all(&at).unwrap();
    }

    /// Run with `--release --ignored --nocapture` and a large folder in `MOCHI_MEASURE`; the budget for 100,000 files
    /// is 250 ms.
    #[test]
    #[ignore = "measures"]
    fn measure_a_large_folder() {
        let folder = std::path::PathBuf::from(std::env::var_os("MOCHI_MEASURE").expect("a folder to read"));
        for parts in [true, false, true] {
            let follow = Follow { parts, ..plain(folder.clone()) };
            let start = std::time::Instant::now();
            follow.run(&|| false, &|told| match told {
                Told::Part(entries, _) => println!("{:?}: {} so far", start.elapsed(), entries.len()),
                Told::All(entries, _) => println!("{:?}: all {}", start.elapsed(), entries.unwrap().len()),
                Told::Changes(_) => unreachable!("nothing is followed"),
            });
        }
    }

    #[test]
    fn the_list_ends_as_the_folder_does() {
        let at = std::env::temp_dir().join(format!("mochi-files-follow-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        for i in 0..50 {
            std::fs::write(at.join(format!("{i}.txt")), "").unwrap();
        }
        let stop = Stop::new().unwrap();
        let order = Order::default();
        let follow = Follow { hidden: false, stop: Some(stop.clone()), ..plain(at.clone()) };
        let (tx, told) = channel();
        let thread = std::thread::spawn(move || follow.run(&|| false, &|news| tx.send(news).unwrap()));
        let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();
        let Told::All(Ok(mut entries), None) = next() else { panic!() };
        // Renamed in circles while it is followed, some deleted, some new, one hidden.
        for round in 0..20 {
            for i in 0..50 {
                let name = |round: i32| if round == 0 { format!("{i}.txt") } else { format!("{i} r{round}.txt") };
                std::fs::rename(at.join(name(round)), at.join(name(round + 1))).unwrap();
            }
        }
        std::fs::remove_file(at.join("7 r20.txt")).unwrap();
        std::fs::write(at.join("new"), "123").unwrap();
        let hide = std::process::Command::new("attrib").arg("+h").arg(at.join("8 r20.txt")).status().unwrap();
        assert!(hide.success());
        while let Ok(news) = told.recv_timeout(Duration::from_millis(700)) {
            match news {
                Told::Part(..) => unreachable!("not asked for"),
                Told::All(all, _) => entries = all.unwrap(),
                Told::Changes(changes) => apply(&mut entries, changes, order, &mut []),
            }
        }
        let mut expected = read::folder(&at, false, &|| false, &mut |_| {}).unwrap();
        sort(&mut expected, order);
        assert_eq!((entries.len(), &entries), (49, &expected));

        std::fs::remove_dir_all(&at).unwrap();
        let gone = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(5)).ok()).last();
        assert!(matches!(gone, Some(Told::All(Err(words), _)) if words == "This folder is gone"));
        stop.set();
        thread.join().unwrap();
    }
}
