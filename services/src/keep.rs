//! The files that bring the tabs back and each folder's view. Written on a thread, a moment after the last change and
//! whole or not at all.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use files_core::config::Config;
use files_core::session::Session;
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

/// Keeps a file as the window has its tabs or views. Dropping it writes what is still to be written.
pub struct Keep<T> {
    tell: Option<Sender<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    write: fn(&T) -> String,
    last: Option<Option<T>>,
}

impl<T: Clone + PartialEq> Keep<T> {
    pub fn start(file: PathBuf, write: fn(&T) -> String) -> Self {
        let (tell, sessions) = channel();
        let work = move || run(&file, &sessions);
        let thread = std::thread::Builder::new().name("files-keep".into()).spawn(work).ok();
        Self { tell: Some(tell), thread, write, last: None }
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

fn run(file: &Path, sessions: &Receiver<Option<String>>) {
    while let Ok(mut session) = sessions.recv() {
        while let Ok(newer) = sessions.recv_timeout(SETTLE) {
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
fn write(file: &Path, bytes: &[u8]) -> io::Result<()> {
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

        fs::write(&file, "something else").unwrap();
        assert_eq!(load(&file, None), Session::default());
        assert_eq!(fs::read_to_string(file.with_extension("unreadable")).unwrap(), "something else");
        fs::remove_dir_all(&at).unwrap();
    }
}
