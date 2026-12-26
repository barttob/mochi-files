//! files.toml for the settings window: read now and whenever it changes, and changed one option at a time, on a thread.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};

use files_core::settings::Change;
use files_fresh::instead;
use files_windows::open;
use mochi_windows::filewatch::FileWatch;

use crate::keep;

/// What the window hears.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// This is in the file, or why it cannot be read.
    Text(Result<String, String>),
    /// Something the user wanted did not go.
    Failed(String),
    /// Whether folders are opened with this program; None when this copy cannot do that.
    Instead(Option<bool>),
}

enum Order {
    Read,
    Change(Change),
    Open,
    LookWhetherInstead,
    Instead(bool),
}

/// Dropping it ends the thread once it has done what was asked for.
pub struct Store {
    orders: Sender<Order>,
    _watch: Option<FileWatch>,
}

impl Store {
    /// `tell` is called on the thread, first with what is in the file at `path`.
    pub fn start(path: PathBuf, tell: impl Fn(Heard) + Send + 'static) -> io::Result<Self> {
        let (orders, asked) = channel();
        let _ = orders.send(Order::Read);
        let _ = orders.send(Order::LookWhetherInstead);
        let changed = orders.clone();
        let watch = FileWatch::start(&path, move || drop(changed.send(Order::Read))).ok();
        std::thread::Builder::new().name("files-settings".into()).spawn(move || run(&path, &asked, &tell))?;
        Ok(Self { orders, _watch: watch })
    }

    pub fn change(&self, change: Change) {
        let _ = self.orders.send(Order::Change(change));
    }

    /// Opens the file in the program for it, or in Notepad.
    pub fn open(&self) {
        let _ = self.orders.send(Order::Open);
    }

    /// Has folders opened with this program instead of Explorer, or as before.
    pub fn instead(&self, on: bool) {
        let _ = self.orders.send(Order::Instead(on));
    }
}

fn run(path: &Path, orders: &Receiver<Order>, tell: &dyn Fn(Heard)) {
    while let Ok(order) = orders.recv() {
        match order {
            Order::Read => tell(Heard::Text(read(path))),
            Order::Change(change) => match make(path, &change) {
                Ok(text) => tell(Heard::Text(Ok(text))),
                Err(problem) => {
                    tell(Heard::Failed(problem));
                    // The window has shown it as done.
                    tell(Heard::Text(read(path)));
                }
            },
            Order::Open => {
                let notepad = || Command::new("notepad.exe").arg(path).spawn();
                if open::file(path).is_err()
                    && let Err(error) = notepad()
                {
                    tell(Heard::Failed(format!("Cannot open files.toml: {error}")));
                }
            }
            Order::LookWhetherInstead => tell(Heard::Instead(instead::here())),
            Order::Instead(on) => {
                if let Err(problem) = instead::turn(on) {
                    tell(Heard::Failed(problem));
                }
                tell(Heard::Instead(instead::here()));
            }
        }
    }
}

fn read(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text.trim_start_matches('\u{feff}').into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("files.toml cannot be read: {error}")),
    }
}

/// Makes the change in what the file holds now, whoever wrote that.
fn make(path: &Path, change: &Change) -> Result<String, String> {
    let text = change.make(&read(path)?)?;
    // Some keep their settings elsewhere, with a link to them here, which must not be replaced.
    let file = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    keep::write(&file, text.as_bytes()).map_err(|error| format!("files.toml cannot be written: {error}"))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn changes_go_into_the_file_beside_what_others_write() {
        let folder = std::env::temp_dir().join(format!("mochi-files-settings-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("files.toml");
        let (tx, heard) = channel();
        let store = Store::start(path.clone(), move |told| drop(tx.send(told))).unwrap();
        let next = || heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), Heard::Text(Ok(String::new())), "there is none yet");
        assert_eq!(next(), Heard::Instead(None), "a test is not installed");
        let hidden = |value: &str| Change { table: "view", key: "hidden", value: Some(value.into()) };
        store.change(hidden("true"));
        let Heard::Text(Ok(text)) = next() else { panic!() };
        assert!(text.contains("\nhidden = true\n") && text.starts_with("# files.toml"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(&path, "\u{feff}[tabs]\nrestore = false # by hand\n").unwrap();
        let by_hand = "[tabs]\nrestore = false # by hand\n";
        let told = std::iter::repeat_with(next).find(|told| *told == Heard::Text(Ok(by_hand.into())));
        assert!(told.is_some());
        store.change(hidden("true"));
        assert_eq!(next(), Heard::Text(Ok(format!("{by_hand}\n[view]\nhidden = true\n"))));
        fs::write(&path, "[view\n").unwrap();
        store.change(hidden("false"));
        let failed = std::iter::repeat_with(next).find(|told| matches!(told, Heard::Failed(_)));
        assert!(matches!(failed, Some(Heard::Failed(words)) if words.contains("line 1")));
        assert_eq!(fs::read_to_string(&path).unwrap(), "[view\n", "what is not understood is not touched");
        drop(store);
        fs::remove_dir_all(folder).unwrap();
    }
}
