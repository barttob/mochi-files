//! Putting files into the Recycle Bin. Other programs can have a say in that, so a helper does it: this program again, in a
//! role of its own, for one question over its standard input and output.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use files_windows::bin::{Bin, Fate};
use files_windows::change::exact;
use files_windows::job::Job;

use crate::pipe;

/// The first argument that makes this program the helper.
pub const ROLE: &str = "bin-helper";
/// How long the helper may take, and how much longer for each file: far more than Windows needs, unless something hangs.
const PATIENCE: Duration = Duration::from_secs(60);
const EACH: Duration = Duration::from_millis(100);
/// More files at once than anybody chooses are no question of ours.
const MOST: u32 = 10_000_000;
/// ERROR_TIMEOUT.
const TOO_LONG: i32 = 1460;

fn ask(out: &mut impl Write, paths: &[PathBuf]) -> io::Result<()> {
    let mut question = Vec::new();
    pipe::write(&mut question, paths.len() as u32)?;
    paths.iter().try_for_each(|path| pipe::write_path(&mut question, path))?;
    out.write_all(&question)?;
    out.flush()
}

fn answer(mut from: impl Read, mut out: impl Write, take: impl Fn(&[PathBuf]) -> Vec<Fate>) -> io::Result<()> {
    let count = pipe::read_upto(&mut from, MOST)?;
    let paths = (0..count).map(|_| pipe::read_path(&mut from)).collect::<io::Result<Vec<_>>>()?;
    let mut answer = Vec::new();
    for fate in take(&paths) {
        match fate {
            Fate::Binned(kept) => {
                pipe::write(&mut answer, 0)?;
                pipe::write_path(&mut answer, &kept)?;
            }
            Fate::NoBin => pipe::write(&mut answer, 1)?,
            Fate::Failed(code) => {
                pipe::write(&mut answer, 2)?;
                pipe::write(&mut answer, code as u32)?;
            }
        }
    }
    out.write_all(&answer)?;
    out.flush()
}

fn hear(from: &mut impl Read, count: usize) -> io::Result<Vec<Fate>> {
    let one = |_| match pipe::read(from)? {
        0 => pipe::read_path(from).map(Fate::Binned),
        1 => Ok(Fate::NoBin),
        2 => Ok(Fate::Failed(pipe::read(from)? as i32)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    };
    (0..count).map(one).collect()
}

/// The helper's whole life.
pub fn help() -> io::Result<()> {
    let bin = Bin::start();
    answer(io::stdin().lock(), io::stdout().lock(), |paths| bin.take(paths))
}

/// Puts the files with these paths into the Recycle Bin and says what became of each.
pub(crate) fn take(paths: &[PathBuf]) -> Vec<Fate> {
    let start = || {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg(ROLE);
        with(command, paths, PATIENCE + EACH * paths.len() as u32)
    };
    start().unwrap_or_else(|error| paths.iter().map(|path| unsaid(path, &error)).collect())
}

/// What became of `path` when the helper did not say. In the bin, but nobody knows where, when it is gone.
fn unsaid(path: &Path, error: &io::Error) -> Fate {
    match std::fs::symlink_metadata(exact(path)) {
        Err(gone) if gone.kind() == io::ErrorKind::NotFound => Fate::Binned(PathBuf::new()),
        _ => Fate::Failed(error.raw_os_error().unwrap_or(TOO_LONG)),
    }
}

fn with(mut command: Command, paths: &[PathBuf], patience: Duration) -> io::Result<Vec<Fate>> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    // Ends the helper when this process ends in a way that runs nothing more here.
    let job = Job::new().ok();
    if let Some(job) = &job {
        let _ = job.add(&child);
    }
    let (Some(mut questions), Some(mut answers)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let (tx, heard) = channel();
    let count = paths.len();
    std::thread::Builder::new().name("files-bin-hear".into()).spawn(move || tx.send(hear(&mut answers, count)))?;
    let asked = ask(&mut questions, paths);
    drop(questions);
    let fates = asked.and_then(|()| heard.recv_timeout(patience).map_err(|_| io::ErrorKind::TimedOut)?);
    if fates.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    fates
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn questions_and_answers_arrive_as_they_were_sent() {
        let half = PathBuf::from(OsString::from_wide(&[0xD83C, u16::from(b'x')]));
        let paths = vec![half.clone(), r"C:\zażółć".into(), "b".into()];
        let fates = vec![Fate::Binned(half), Fate::NoBin, Fate::Failed(-5)];
        let (mut question, mut said) = (Vec::new(), Vec::new());
        ask(&mut question, &paths).unwrap();
        answer(&question[..], &mut said, |asked| {
            assert_eq!(asked, paths);
            fates.clone()
        })
        .unwrap();
        assert_eq!(hear(&mut &said[..], 3).unwrap(), fates);
        assert!(hear(&mut &said[..said.len() - 1], 3).is_err(), "cut off");
        let never = |_: &[PathBuf]| -> Vec<Fate> { panic!("half a question must take nothing") };
        assert!(answer(&question[..question.len() - 1], Vec::new(), never).is_err());
    }

    #[test]
    fn a_helper_that_hangs_or_ends_leaves_files_as_they_are_said_to_be() {
        let there = std::env::temp_dir();
        let mut hangs = Command::new("waitfor");
        hangs.args(["/T", "30", "MochiFilesNeverBin"]);
        let start = std::time::Instant::now();
        let error = with(hangs, std::slice::from_ref(&there), Duration::from_millis(200)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(unsaid(&there, &error), Fate::Failed(TOO_LONG));
        assert_eq!(unsaid(&there.join("mochi-files never there"), &error), Fate::Binned(PathBuf::new()));
        let mut ends = Command::new("cmd");
        ends.args(["/c", "exit"]);
        assert!(with(ends, &[there], Duration::from_secs(5)).is_err());
    }
}
