//! Opening folders with this program instead of Explorer: what is changed in the user's registry for it, and how that is
//! taken back. Windows' own entries are the whole PC's, are not touched, and count again once these are gone.

use std::path::Path;

use files_windows::Error;
use files_windows::registry::{self, Value};

use crate::install;

/// The argument that goes before a folder in Windows' registry, so that this program knows from where it was started.
pub const ARGUMENT: &str = "--instead-of-explorer";

const EXPLORER: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

/// Whether folders are opened with this program. None when it is not the installed one: any other copy could be gone tomorrow, and
/// folders would not open at all.
pub fn here() -> Option<bool> {
    install::is_installed_copy().then(|| install::exe().is_ok_and(|exe| is_on(&Keys::real(), &exe)))
}

/// Has the installed program open folders, or what opened them before.
pub fn turn(on: bool) -> Result<(), String> {
    let exe = install::exe()?;
    if on {
        if !install::is_installed_copy() {
            return Err("Only the installed Mochi Files can open folders in place of Explorer".into());
        }
        turn_on(&Keys::real(), &exe)?;
    } else {
        turn_off(&Keys::real(), &exe)?;
    }
    registry::openers_changed();
    Ok(())
}

/// Where the registry is changed; tests have keys of their own.
pub(crate) struct Keys {
    /// What opens what.
    pub classes: String,
    /// What was there before.
    pub kept: String,
}

impl Keys {
    pub fn real() -> Self {
        Self { classes: r"Software\Classes".into(), kept: r"Software\MochiFiles\Before".into() }
    }
}

/// One value: its key below the classes, its name and what it is to be.
type Entry = (String, &'static str, Value);

/// All that is changed. Each is a single value, since other programs have entries in the same keys.
fn entries(exe: &Path) -> Result<Vec<Entry>, String> {
    let exe = exe.to_str().filter(|exe| !exe.contains(['%', '"']));
    let exe = exe.ok_or("Windows cannot start a program from a folder with such a name")?;
    let mut all: Vec<Entry> = Vec::new();
    for class in ["Directory", "Drive"] {
        // "Open" is what a double click and other programs ask for, "explore" what some of these say instead.
        for verb in ["open", "explore"] {
            let command = format!(r"{class}\shell\{verb}\command");
            all.push((command.clone(), "", Value::text(&format!("\"{exe}\" {ARGUMENT} \"%1\""))));
            // Empty: not the part of Explorer that Windows' own entry for all kinds of folders names.
            all.push((command, "DelegateExecute", Value::text("")));
        }
        // As Windows has it: not in menus, where it would be a second "Open".
        all.push((format!(r"{class}\shell\explore"), "ProgrammaticAccessOnly", Value::text("")));
        // Last, since it is what makes the others count.
        all.push((format!(r"{class}\shell"), "", Value::text("open")));
    }
    // Explorer without a folder, and Win+E where Windows still asks.
    let command = format!(r"{EXPLORER}\shell\opennewwindow\command");
    all.push((command.clone(), "DelegateExecute", Value::text("")));
    all.push((command, "", Value::text(&format!("\"{exe}\""))));
    Ok(all)
}

/// Whether folders are opened by the program at `exe`.
pub(crate) fn is_on(keys: &Keys, exe: &Path) -> bool {
    let Ok(all) = entries(exe) else { return false };
    let folders = all.iter().filter(|(key, name, _)| key.starts_with(r"Directory\shell\open") && name.is_empty());
    let is = |(key, name, value): &Entry| {
        registry::read(&format!(r"{}\{key}", keys.classes), name).is_ok_and(|now| now.as_ref() == Some(value))
    };
    folders.chain(all.iter().filter(|(key, ..)| key == r"Directory\shell")).all(is)
}

/// Has the program at `exe` open folders. What was there before is kept first; if anything fails, all is as it was.
pub(crate) fn turn_on(keys: &Keys, exe: &Path) -> Result<(), String> {
    let all = entries(exe)?;
    let write = || -> Result<(), Error> {
        for (key, name, value) in &all {
            let (key, kept) = (format!(r"{}\{key}", keys.classes), format!("{key}|{name}"));
            match registry::read(&key, name)? {
                Some(now) if now == *value => continue,
                Some(before) => registry::write(&keys.kept, &kept, &before)?,
                // One from an earlier time says nothing about now.
                None => registry::remove(&keys.kept, &kept)?,
            }
            registry::write(&key, name, value)?;
        }
        Ok(())
    };
    write().map_err(|error| {
        let problem = format!("Windows does not let its settings for folders be changed: {error}");
        match turn_off(keys, exe) {
            Ok(()) => problem,
            Err(left) => format!("{problem}. {left}"),
        }
    })
}

/// Takes all of it back. What another program has changed since stays.
pub(crate) fn turn_off(keys: &Keys, exe: &Path) -> Result<(), String> {
    let all = entries(exe)?;
    let take_back = || -> Result<(), Error> {
        // The other way round: what makes the others count goes first.
        for (key, name, value) in all.iter().rev() {
            let (whole, kept) = (format!(r"{}\{key}", keys.classes), format!("{key}|{name}"));
            if registry::read(&whole, name)?.as_ref() == Some(value) {
                match registry::read(&keys.kept, &kept)? {
                    Some(before) => registry::write(&whole, name, &before)?,
                    None => registry::remove(&whole, name)?,
                }
            }
            registry::remove(&keys.kept, &kept)?;
            // The keys that were made for it.
            let mut key = key.as_str();
            while registry::remove_empty(&format!(r"{}\{key}", keys.classes))? {
                let Some((above, _)) = key.rsplit_once('\\') else { break };
                key = above;
            }
        }
        registry::remove_empty(&keys.kept)?;
        // `Software\MochiFiles`, which holds nothing else.
        if let Some((above, _)) = keys.kept.rsplit_once('\\') {
            registry::remove_empty(above)?;
        }
        Ok(())
    };
    take_back().map_err(|error| format!("Folders cannot be given back to Explorer: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Trial(Keys, String);

    impl Trial {
        fn new(name: &str) -> Self {
            let root = format!(r"Software\MochiFilesTest-instead-{name}-{}", std::process::id());
            Self(Keys { classes: format!(r"{root}\Classes"), kept: format!(r"{root}\MochiFiles\Before") }, root)
        }

        fn get(&self, key: &str, name: &str) -> Option<Value> {
            registry::read(&format!(r"{}\{key}", self.0.classes), name).unwrap()
        }

        fn set(&self, key: &str, name: &str, text: &str) {
            registry::write(&format!(r"{}\{key}", self.0.classes), name, &Value::text(text)).unwrap();
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = mochi_windows::registry::delete_tree(&self.1);
        }
    }

    const EXE: &str = r"C:\Users\a b\AppData\Local\Programs\MochiFiles\mochi-files.exe";
    const OPEN: &str = r"Directory\shell\open\command";

    #[test]
    fn where_nothing_was_nothing_is_left() {
        let (trial, exe) = (Trial::new("empty"), Path::new(EXE));
        assert!(!is_on(&trial.0, exe));
        turn_off(&trial.0, exe).unwrap();
        turn_on(&trial.0, exe).unwrap();
        assert!(is_on(&trial.0, exe) && !is_on(&trial.0, Path::new(r"D:\other\mochi-files.exe")));
        let command = format!("\"{EXE}\" --instead-of-explorer \"%1\"");
        assert_eq!(trial.get(OPEN, ""), Some(Value::text(&command)));
        turn_off(&trial.0, exe).unwrap();
        assert!(!is_on(&trial.0, exe));
        // All that was made is gone, but for the key that Windows has anyway.
        assert!(registry::remove_empty(&trial.0.classes).unwrap() && registry::remove_empty(&trial.1).unwrap());
    }

    #[test]
    fn what_was_there_before_comes_back_also_after_switching_on_twice() {
        let (trial, exe) = (Trial::new("before"), Path::new(EXE));
        trial.set(r"Directory\shell", "", "openinother");
        trial.set(r"Directory\shell\openinother\command", "", "other.exe");
        trial.set(r"Drive\shell\open\command", "", "another.exe");
        turn_on(&trial.0, exe).unwrap();
        turn_on(&trial.0, exe).unwrap();
        assert_eq!(trial.get(r"Directory\shell", ""), Some(Value::text("open")));
        turn_off(&trial.0, exe).unwrap();
        for (key, text) in [
            (r"Directory\shell", "openinother"),
            (r"Directory\shell\openinother\command", "other.exe"),
            (r"Drive\shell\open\command", "another.exe"),
        ] {
            assert_eq!(trial.get(key, ""), Some(Value::text(text)), "{key}");
        }
        assert_eq!((trial.get(OPEN, ""), trial.get(r"Drive\shell", "")), (None, None));
        assert!(registry::remove_empty(&trial.0.kept).unwrap());
    }

    #[test]
    fn what_another_program_took_since_stays_its_own() {
        let (trial, exe) = (Trial::new("since"), Path::new(EXE));
        trial.set(r"Directory\shell", "", "openinother");
        turn_on(&trial.0, exe).unwrap();
        trial.set(r"Directory\shell", "", "openinthird");
        assert!(!is_on(&trial.0, exe));
        turn_off(&trial.0, exe).unwrap();
        assert_eq!(trial.get(r"Directory\shell", ""), Some(Value::text("openinthird")));
        // And what was kept then is not taken for what is there now.
        turn_on(&trial.0, exe).unwrap();
        turn_off(&trial.0, exe).unwrap();
        assert_eq!(trial.get(r"Directory\shell", ""), Some(Value::text("openinthird")));
        assert!(turn_on(&trial.0, Path::new(r"C:\100%\mochi-files.exe")).is_err());
    }
}
