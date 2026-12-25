//! The file that brings the tabs back. Written on a thread, a moment after the last change and whole or not at all.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use files_core::config::Config;
use files_core::session::Session;

/// Changes closer together than this are written once.
const SETTLE: Duration = Duration::from_secs(1);

/// The tabs in `file`, unless `settings` say that they do not come back. For before there is a window: it reads both.
///
/// A file that holds something else is put aside, so that nothing of the user's is written over.
pub fn load(file: &Path, settings: Option<&Path>) -> Session {
    let text = settings.and_then(|settings| fs::read_to_string(settings).ok()).unwrap_or_default();
    // A mistake in the settings is shown by the window; until then the defaults apply.
    if Config::parse(&text).is_ok_and(|config| !config.tabs.restore) {
        return Session::default();
    }
    let session = match fs::read(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Session::default(),
        read => read.ok().and_then(|bytes| Session::read(&String::from_utf8(bytes).ok()?)),
    };
    session.unwrap_or_else(|| {
        let _ = fs::rename(file, file.with_extension("unreadable"));
        Session::default()
    })
}

/// Keeps the file as the window has its tabs. Dropping it writes what is still to be written.
pub struct Keep {
    tell: Option<Sender<Option<String>>>,
    thread: Option<JoinHandle<()>>,
    last: Option<Option<Session>>,
}

impl Keep {
    pub fn start(file: PathBuf) -> Self {
        let (tell, sessions) = channel();
        let work = move || run(&file, &sessions);
        let thread = std::thread::Builder::new().name("files-keep".into()).spawn(work).ok();
        Self { tell: Some(tell), thread, last: None }
    }

    /// The tabs are these now; None when they are not to be kept.
    pub fn set(&mut self, session: Option<Session>) {
        if self.last.as_ref() == Some(&session) {
            return;
        }
        if let Some(tell) = &self.tell {
            let _ = tell.send(session.as_ref().map(Session::write));
        }
        self.last = Some(session);
    }
}

impl Drop for Keep {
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
        let mut keep = Keep::start(file.clone());
        for folder in [r"C:\", r"D:\"] {
            session.show(folder.into());
            keep.set(Some(session.clone()));
        }
        drop(keep);
        assert_eq!(load(&file, Some(&settings)), session, "the last ones, written before it ended");
        assert_eq!(fs::read_dir(at.join("state")).unwrap().count(), 1);

        fs::write(&settings, "[tabs]\nrestore = false").unwrap();
        assert_eq!(load(&file, Some(&settings)), Session::default());
        let mut keep = Keep::start(file.clone());
        keep.set(None);
        drop(keep);
        assert!(!file.exists());

        fs::write(&file, "something else").unwrap();
        assert_eq!(load(&file, None), Session::default());
        assert_eq!(fs::read_to_string(file.with_extension("unreadable")).unwrap(), "something else");
        fs::remove_dir_all(&at).unwrap();
    }
}
