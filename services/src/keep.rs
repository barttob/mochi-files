//! The files that bring the tabs, each folder's view and the favourites back. Written on a thread, a moment after the
//! last change and whole or not at all.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use files_core::arranged::Arranged;
use files_core::config::Config;
use files_core::session::Session;
use files_core::stands::Stands;
use files_core::views::Views;

/// Changes closer together than this are written once.
const SETTLE: Duration = Duration::from_secs(1);

/// The tabs in `file`, unless `settings` say that they do not come back. For before there is a window: it reads both.
///
/// A file that holds something else is put aside, so that nothing of the user's is written over.
pub fn load(file: &Path, settings: Option<&Path>) -> Session {
    load_if(file, settings, |config| config.tabs.restore, Session::read)
}

/// The same for how folders are shown.
pub fn load_views(file: &Path, settings: Option<&Path>) -> Views {
    load_if(file, settings, |config| config.view.remember, Views::read)
}

/// Where the window stood on each set of screens.
pub fn load_stands(file: &Path) -> Stands {
    load_if(file, None, |_| true, Stands::read)
}

/// The favourites in `file` with the order of the sidebar and the bar, for before there is a window. They are the user's own,
/// so no setting forgets them.
pub fn load_arranged(file: &Path) -> Arranged {
    load_if(file, None, |_| true, Arranged::read)
}

/// The same later on; None when the file cannot be read or understood, which changes nothing about it.
pub(crate) fn arranged(file: &Path) -> Option<Arranged> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(Arranged::default()),
        text => Arranged::read(&text.ok()?),
    }
}

fn load_if<T: Default>(
    file: &Path,
    settings: Option<&Path>,
    wanted: fn(&Config) -> bool,
    read: fn(&str) -> Option<T>,
) -> T {
    let text = settings.and_then(|settings| fs::read_to_string(settings).ok()).unwrap_or_default();
    // A mistake in the settings is shown by the window; until then the defaults apply.
    if Config::parse(&text).is_ok_and(|config| !wanted(&config)) {
        return T::default();
    }
    let kept = match fs::read(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return T::default(),
        bytes => bytes.ok().and_then(|bytes| read(&String::from_utf8(bytes).ok()?)),
    };
    kept.unwrap_or_else(|| {
        let _ = fs::rename(file, file.with_extension("unreadable"));
        T::default()
    })
}

/// Keeps a file as the window has its tabs, views or favourites. Dropping it writes what is still to be written.
pub struct Keep<T> {
    tell: Option<Sender<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    write: fn(&T) -> String,
    last: Option<Option<T>>,
}

impl<T: Clone + PartialEq> Keep<T> {
    pub fn start(file: PathBuf, write: fn(&T) -> String) -> Self {
        Self::after(SETTLE, file, write)
    }

    /// For a file that more than one window keeps, and that holds `known` already: each change is written at once.
    pub fn shared(file: PathBuf, write: fn(&T) -> String, known: Option<T>) -> Self {
        let mut keep = Self::after(Duration::ZERO, file, write);
        keep.knows(known);
        keep
    }

    fn after(settle: Duration, file: PathBuf, write: fn(&T) -> String) -> Self {
        let (tell, sessions) = channel();
        let work = move || run(&file, &sessions, settle);
        let thread = std::thread::Builder::new().name("files-keep".into()).spawn(work).ok();
        Self { tell: Some(tell), thread, write, last: None }
    }

    /// Another window has written `known`.
    pub fn knows(&mut self, known: Option<T>) {
        self.last = Some(known);
    }

    /// They are these now; None when they are not to be kept.
    pub fn set(&mut self, now: Option<&T>) {
        if self.last.as_ref().is_some_and(|last| last.as_ref() == now) {
            return;
        }
        if let Some(tell) = &self.tell {
            let _ = tell.send(now.map(self.write));
        }
        self.last = Some(now.cloned());
    }
}

impl<T> Drop for Keep<T> {
    fn drop(&mut self) {
        self.tell = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(file: &Path, sessions: &Receiver<Option<String>>, settle: Duration) {
    while let Ok(mut session) = sessions.recv() {
        while let Ok(newer) = sessions.recv_timeout(settle) {
            session = newer;
        }
        // Not kept for want of room or rights: the window works all the same.
        let _ = match session {
            Some(text) => write(file, text.as_bytes()),
            None => fs::remove_file(file),
        };
    }
}

/// Writes a new file beside `file` and then gives it the name, so that a crash never leaves half of one.
pub(crate) fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Another window may be writing too.
    let new = file.with_extension(format!("new-{}", std::process::id()));
    let written = fs::File::create(&new).and_then(|mut out| out.write_all(bytes)).and_then(|()| fs::rename(&new, file));
    written.inspect_err(|_| drop(fs::remove_file(&new)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_are_kept_until_they_are_not_wanted() {
        let at = std::env::temp_dir().join(format!("mochi-files-keep-{}", std::process::id()));
        let (file, settings) = (at.join(r"state\tabs.txt"), at.join("files.toml"));
        let mut session = Session::default();
        assert_eq!(load(&file, None), session);
        let mut keep = Keep::start(file.clone(), Session::write);
        for folder in [r"C:\", r"D:\"] {
            session.show(folder.into());
            keep.set(Some(&session));
        }
        drop(keep);
        assert_eq!(load(&file, Some(&settings)), session, "the last ones, written before it ended");
        assert_eq!(fs::read_dir(at.join("state")).unwrap().count(), 1);

        fs::write(&settings, "[tabs]\nrestore = false").unwrap();
        assert_eq!(load(&file, Some(&settings)), Session::default());
        let mut keep = Keep::start(file.clone(), Session::write);
        keep.set(None);
        drop(keep);
        assert!(!file.exists());

        let shared = at.join("favourites.txt");
        let some = |path: &str| Arranged { places: vec![(path.into(), true)], ..Arranged::default() };
        let mut keep = Keep::shared(shared.clone(), Arranged::write, None);
        keep.set(None);
        keep.set(Some(&some(r"C:\")));
        let (start, long) = (std::time::Instant::now(), Duration::from_secs(5));
        while !shared.exists() && start.elapsed() < long {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(start.elapsed() < SETTLE, "for the other windows at once");
        // One of them writes something else, which this window then has too and does not write over.
        fs::write(&shared, some(r"D:\").write()).unwrap();
        let now = arranged(&shared).unwrap();
        keep.knows(Some(now.clone()));
        keep.set(Some(&now));
        drop(keep);
        assert_eq!(load_arranged(&shared), some(r"D:\"));
        fs::write(&shared, "half").unwrap();
        assert!(arranged(&shared).is_none() && shared.exists());

        fs::write(&file, "something else").unwrap();
        assert_eq!(load(&file, None), Session::default());
        assert_eq!(fs::read_to_string(file.with_extension("unreadable")).unwrap(), "something else");
        fs::remove_dir_all(&at).unwrap();
    }
}
