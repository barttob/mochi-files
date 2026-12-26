//! Asking the running Mochi Shell for something, on its own pipe. From threads that may wait only. Without the shell there
//! is nothing to ask for, and nothing is missed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use files_windows::bin::tidied;
use mochi_core::command::Invocation;
use mochi_core::poke::{self, Request};
use mochi_windows::pipe;

/// It answers in a few milliseconds, but may be busy with starting.
const PATIENCE: Duration = Duration::from_secs(3);
/// Longer texts do not fit into the Blob.
const PEEK: usize = 120;

fn run(name: &str, command: &str, about: &str) -> Result<(), String> {
    let request = Request::Run(Invocation::with_arg(command, about));
    poke::read_reply(&pipe::send_to(name, &request.to_string(), PATIENCE)?).map(drop)
}

/// The path as it can be said on the pipe: as text, of which the shell takes spaces off the end.
fn said(path: &Path) -> Result<&str, String> {
    let text = path.to_str().filter(|text| !tidied(path) && !text.contains(char::is_control));
    text.ok_or_else(|| {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        format!("{name} has a name that other programs cannot find it by")
    })
}

fn items(count: usize) -> String {
    if count == 1 { "1 item is".into() } else { format!("{count} items are") }
}

/// Puts these into the pocket shown, in the shell that answers at `name`. Gives what to say of it.
pub(crate) fn pocket(name: &str, paths: &[PathBuf]) -> Result<String, String> {
    // The last one lies on top there.
    for (done, path) in paths.iter().rev().enumerate() {
        if let Err(problem) = said(path).and_then(|path| run(name, "pocket.add", path)) {
            let so_far = if done == 0 { String::new() } else { format!("{} in Pocket. ", items(done)) };
            return Err(format!("{so_far}{problem}"));
        }
    }
    Ok(format!("{} in Pocket", items(paths.len())))
}

pub(crate) fn pin(name: &str, path: &Path) -> Result<String, String> {
    run(name, "box.pin", said(path)?)?;
    let what = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    Ok(format!("{what} is pinned to Box"))
}

/// Shows `text` in the Blob for a moment.
pub(crate) fn peek(name: &str, text: &str) {
    let mut short: String = text.chars().take(PEEK).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    // Without the shell, or without a Blob, the window itself says it.
    let _ = run(name, "blob.peek", &short);
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_windows::open;
    use mochi_windows::pipe::PipeServer;
    use std::ffi::OsString;
    use std::sync::{Arc, Mutex};

    /// A shell of the test's own that refuses what has "no" in it.
    fn shell(test: &str) -> (String, PipeServer, Arc<Mutex<Vec<String>>>) {
        let name = format!(r"\\.\pipe\MochiFiles-test-{test}-{}", std::process::id());
        let heard = Arc::<Mutex<Vec<String>>>::default();
        let hears = heard.clone();
        let server = PipeServer::start_at(&name, move |line| {
            let refuses = line.contains("no");
            hears.lock().unwrap().push(line);
            if refuses { "error: Pocket is off".into() } else { "ok".into() }
        });
        (name, server.unwrap(), heard)
    }

    #[test]
    fn files_go_into_pocket_with_the_first_on_top() {
        let (name, _server, heard) = shell("pocket");
        let paths = |names: &[&str]| names.iter().map(|name| Path::new(r"C:\a b").join(name)).collect::<Vec<_>>();
        assert_eq!(pocket(&name, &paths(&["ż 1.txt", "2"])).unwrap(), "2 items are in Pocket");
        assert_eq!(*heard.lock().unwrap(), [r"run pocket.add C:\a b\2", r"run pocket.add C:\a b\ż 1.txt"]);
        assert_eq!(pocket(&name, &paths(&["x", "no", "y"])).unwrap_err(), "1 item is in Pocket. Pocket is off");
        let before = heard.lock().unwrap().len();
        // The shell would hear the name of another file.
        assert!(pocket(&name, &paths(&["dot."])).unwrap_err().contains("dot."));
        use std::os::windows::ffi::OsStringExt;
        assert!(pin(&name, Path::new(&OsString::from_wide(&[67, 58, 92, 0xD83C]))).is_err());
        assert_eq!(heard.lock().unwrap().len(), before);
    }

    #[test]
    fn pins_and_peeks_are_one_line_each() {
        let (name, _server, heard) = shell("peek");
        assert_eq!(pin(&name, Path::new(r"C:\Tools\a.exe")).unwrap(), "a.exe is pinned to Box");
        peek(&name, &"ż".repeat(200));
        let heard = heard.lock().unwrap();
        assert_eq!(heard[0], r"run box.pin C:\Tools\a.exe");
        assert_eq!(heard[1], format!("run blob.peek {}…", "ż".repeat(PEEK)));
    }

    #[test]
    fn without_a_shell_it_is_said_at_once() {
        let name = r"\\.\pipe\MochiFiles-test-nobody";
        assert!(!open::answers(name));
        assert_eq!(pin(name, Path::new(r"C:\")).unwrap_err(), "Mochi is not running");
        let (name, _server, heard) = shell("there");
        assert!(open::answers(&name) && open::answers(&name));
        assert!(heard.lock().unwrap().is_empty());
    }
}
