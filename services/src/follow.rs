//! Reading a folder and then following its changes, on one thread for as long as the folder is shown.

use std::path::PathBuf;

use files_core::changes::Change;
use files_core::entry::{Entry, Order, sort};
use files_windows::watch::{self, Event, Stop, Watch};

use crate::read;

pub(crate) struct Follow {
    pub folder: PathBuf,
    pub hidden: bool,
    pub order: Order,
    /// Ends the following; without one the folder is read once.
    pub stop: Option<Stop>,
}

/// What there is to tell of the folder.
#[derive(Debug)]
pub(crate) enum Told {
    /// Everything in it, in order.
    All(Result<Vec<Entry>, String>),
    Changes(Vec<Change>),
}

impl Follow {
    pub(crate) fn run(&self, overtaken: &dyn Fn() -> bool, tell: &dyn Fn(Told)) {
        // Before reading, so that nothing between the two is missed. A change that was read already does no harm.
        let watch = self.stop.as_ref().and_then(|stop| Watch::start(&self.folder, stop).ok());
        if !self.read(overtaken, tell) {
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
                    if !self.read(overtaken, tell) {
                        return;
                    }
                }
                Event::Ended => {
                    // Says that the folder is gone, if it is.
                    self.read(overtaken, tell);
                    return;
                }
                Event::Stopped => return,
            }
        }
    }

    /// Tells what the folder holds; false when that is no use to anybody any more.
    fn read(&self, overtaken: &dyn Fn() -> bool, tell: &dyn Fn(Told)) -> bool {
        let read = read::folder(&self.folder, self.hidden, overtaken);
        if overtaken() {
            return false;
        }
        let entries = read.map(|mut entries| {
            sort(&mut entries, self.order);
            entries
        });
        let readable = entries.is_ok();
        tell(Told::All(entries.map_err(|error| read::words(&error))));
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

    #[test]
    fn the_list_ends_as_the_folder_does() {
        let at = std::env::temp_dir().join(format!("mochi-files-follow-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        for i in 0..50 {
            std::fs::write(at.join(format!("{i}.txt")), "").unwrap();
        }
        let stop = Stop::new().unwrap();
        let order = Order::default();
        let follow = Follow { folder: at.clone(), hidden: false, order, stop: Some(stop.clone()) };
        let (tx, told) = channel();
        let thread = std::thread::spawn(move || follow.run(&|| false, &|news| tx.send(news).unwrap()));
        let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();
        let Told::All(Ok(mut entries)) = next() else { panic!() };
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
                Told::All(all) => entries = all.unwrap(),
                Told::Changes(changes) => apply(&mut entries, changes, order, &mut []),
            }
        }
        let mut expected = read::folder(&at, false, &|| false).unwrap();
        sort(&mut expected, order);
        assert_eq!((entries.len(), &entries), (49, &expected));

        std::fs::remove_dir_all(&at).unwrap();
        let gone = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(5)).ok()).last();
        assert!(matches!(gone, Some(Told::All(Err(words))) if words == "This folder is gone"));
        stop.set();
        thread.join().unwrap();
    }
}
