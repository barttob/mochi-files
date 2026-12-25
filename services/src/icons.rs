//! Icons of programs, shortcuts and folders with their own. Other programs' code draws some of them, so a helper asks
//! for them: this program again, in a role of its own, one question at a time over its standard input and output. When
//! it does not answer it is ended, and when nobody has asked for a while too.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use files_windows::icon;
use files_windows::job::Job;
use mochi_core::events::Picture;

/// The first argument that makes this program the helper.
pub const ROLE: &str = "icons-helper";
/// How long one icon may take, the start of the helper included.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long the helper stays without a question.
const IDLE: Duration = Duration::from_secs(10);
/// Helpers that may fail one after the other before there are no more.
const STRIKES: usize = 3;
/// Bytes of icons kept, for going back to a folder: a thousand small ones or some hundred large ones.
const KEPT: usize = 4 << 20;
/// The largest icon, pixels each way, and the longest path, UTF-16 units: more is not a question of ours.
const LARGEST: u32 = 256;
const LONGEST: u32 = 32_768;

/// Icons to find in a folder, those in sight first.
pub(crate) struct Wanted {
    /// Which of two folders side by side.
    pub pane: usize,
    pub folder: PathBuf,
    /// Names, and when each was changed last.
    pub names: VecDeque<(OsString, i64)>,
    /// Pixels each way.
    pub side: u32,
}

fn write(out: &mut impl Write, number: u32) -> io::Result<()> {
    out.write_all(&number.to_le_bytes())
}

fn read(from: &mut impl Read) -> io::Result<u32> {
    let mut number = [0; 4];
    from.read_exact(&mut number)?;
    Ok(u32::from_le_bytes(number))
}

fn read_upto(from: &mut impl Read, most: u32) -> io::Result<u32> {
    let number = read(from)?;
    if number > most { Err(io::ErrorKind::InvalidData.into()) } else { Ok(number) }
}

fn ask(out: &mut impl Write, path: &Path, side: u32) -> io::Result<()> {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    let mut question = Vec::with_capacity(8 + units.len() * 2);
    write(&mut question, side)?;
    write(&mut question, units.len() as u32)?;
    question.extend(units.into_iter().flat_map(u16::to_le_bytes));
    out.write_all(&question)?;
    out.flush()
}

fn hear(from: &mut impl Read) -> io::Result<Option<Picture>> {
    let side = read_upto(from, LARGEST)?;
    if side == 0 {
        return Ok(None);
    }
    let mut pixels = vec![0; (side * side * 4) as usize];
    from.read_exact(&mut pixels)?;
    Ok(Some(Picture::new(side, pixels, None)))
}

/// Answers questions until there are no more: what the helper does.
fn answer(mut from: impl Read, mut out: impl Write, icon: impl Fn(&Path, u32) -> Option<Vec<u8>>) -> io::Result<()> {
    loop {
        let side = match read_upto(&mut from, LARGEST) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            side => side?,
        };
        let mut name = vec![0; read_upto(&mut from, LONGEST)? as usize * 2];
        from.read_exact(&mut name)?;
        let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        match icon(Path::new(&OsString::from_wide(&units)), side) {
            Some(pixels) => {
                write(&mut out, side)?;
                out.write_all(&pixels)?;
            }
            None => write(&mut out, 0)?,
        }
        out.flush()?;
    }
}

/// The helper's whole life.
pub fn help() -> io::Result<()> {
    let icons = icon::Icons::start();
    answer(io::stdin().lock(), io::stdout().lock(), |path, side| icons.of(path, side))
}

/// The helper as seen from here. Dropping it ends it.
pub struct Helper {
    child: Child,
    questions: ChildStdin,
    answers: Receiver<io::Result<Option<Picture>>>,
    /// Ends the helper when this process ends in a way that runs no `drop`.
    _job: Option<Job>,
}

impl Helper {
    pub fn start(mut command: Command) -> io::Result<Self> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let job = Job::new().ok();
        if let Some(job) = &job {
            let _ = job.add(&child);
        }
        let (Some(questions), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let (tx, answers) = channel();
        let hear = move || {
            loop {
                let answer = hear(&mut from);
                let ended = answer.is_err();
                if tx.send(answer).is_err() || ended {
                    return;
                }
            }
        };
        let helper = Self { child, questions, answers, _job: job };
        std::thread::Builder::new().name("files-icons-hear".into()).spawn(hear)?;
        Ok(helper)
    }

    /// The icon of `path`, or None when it has none of its own. After an error the helper is of no more use.
    pub fn icon(&mut self, path: &Path, side: u32, patience: Duration) -> io::Result<Option<Picture>> {
        ask(&mut self.questions, path, side)?;
        self.answers.recv_timeout(patience).map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Finds what is wanted until the window is gone. The folder asked for last comes first, and those shown before in the
/// same pane are given up: nobody sees them any more.
pub(crate) fn run(orders: &Receiver<Wanted>, tell: &dyn Fn(PathBuf, OsString, i64, Option<Picture>)) {
    let mut helper: Option<Helper> = None;
    let mut strikes = 0;
    let mut known: HashMap<(PathBuf, i64, u32), Option<Picture>> = HashMap::new();
    let mut kept = 0;
    let mut waiting: Vec<Wanted> = Vec::new();
    loop {
        if waiting.is_empty() {
            let order = if helper.is_some() {
                orders.recv_timeout(IDLE)
            } else {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match order {
                Ok(order) => waiting.push(order),
                Err(RecvTimeoutError::Timeout) => {
                    helper = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        waiting.extend(orders.try_iter());
        give_up(&mut waiting);
        let Some(order) = waiting.last_mut() else { continue };
        let last = order.folder.clone();
        let Some((name, modified)) = order.names.pop_front() else {
            waiting.pop();
            continue;
        };
        let key = (order.folder.join(&name), modified, order.side);
        if let Some(picture) = known.get(&key) {
            tell(last, name, modified, picture.clone());
            continue;
        }
        if helper.is_none() && strikes < STRIKES {
            helper = start().ok();
            strikes += usize::from(helper.is_none());
        }
        let found = helper.as_mut().map(|helper| helper.icon(&key.0, key.2, PATIENCE));
        let picture = match found {
            Some(Ok(picture)) => {
                strikes = 0;
                picture
            }
            Some(Err(_)) => {
                helper = None;
                strikes += 1;
                None
            }
            None => None,
        };
        // One without a picture takes some room too.
        kept += picture.as_ref().map_or(0, |picture| picture.pixels().len()) + 256;
        if kept > KEPT {
            known.clear();
            kept = 0;
        }
        known.insert(key, picture.clone());
        tell(last, name, modified, picture);
    }
}

/// Leaves only what is wanted for the folder each pane shows now.
fn give_up(waiting: &mut Vec<Wanted>) {
    let shown = |pane| waiting.iter().rfind(|order| order.pane == pane).map(|order| order.folder.clone());
    let shown = [shown(0), shown(1)];
    waiting.retain(|order| shown[order.pane].as_ref() == Some(&order.folder));
}

fn start() -> io::Result<Helper> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(ROLE);
    Helper::start(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_folder_left_is_given_up_and_the_one_beside_it_is_not() {
        let wanted = |pane, folder: &str| Wanted { pane, folder: folder.into(), names: VecDeque::new(), side: 18 };
        let mut waiting = vec![wanted(0, "a"), wanted(1, "b"), wanted(0, "a"), wanted(1, "c"), wanted(1, "c")];
        give_up(&mut waiting);
        let left: Vec<_> = waiting.iter().map(|order| order.folder.to_str().unwrap()).collect();
        assert_eq!(left, ["a", "a", "c", "c"]);
    }

    #[test]
    fn questions_and_answers_arrive_as_they_were_sent() {
        let half = PathBuf::from(OsString::from_wide(&[0xD83C, u16::from(b'x')]));
        let mut questions = Vec::new();
        ask(&mut questions, &half, 2).unwrap();
        ask(&mut questions, Path::new("zażółć"), 1).unwrap();
        let mut answers = Vec::new();
        let icon = |path: &Path, side: u32| (path == half).then(|| vec![7; (side * side * 4) as usize]);
        answer(&questions[..], &mut answers, icon).unwrap();
        let mut answers = &answers[..];
        assert_eq!(hear(&mut answers).unwrap().unwrap().pixels(), [7; 16]);
        assert_eq!(hear(&mut answers).unwrap(), None);
        assert!(hear(&mut answers).is_err(), "no more");
        assert!(answer(&questions[..9], Vec::new(), icon).is_err(), "cut off");
        assert!(hear(&mut &b"what is this?"[..]).is_err(), "not an answer of ours");
    }

    #[test]
    fn a_helper_that_hangs_or_ends_is_given_up() {
        let mut command = Command::new("waitfor");
        command.args(["/T", "30", "MochiFilesNever"]);
        let mut helper = Helper::start(command).unwrap();
        let start = Instant::now();
        let asked = helper.icon(Path::new(r"C:\"), 16, Duration::from_millis(200));
        assert_eq!(asked.unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(helper);
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());

        let mut command = Command::new("cmd");
        command.args(["/c", "exit"]);
        let mut helper = Helper::start(command).unwrap();
        assert!(helper.icon(Path::new(r"C:\"), 16, Duration::from_secs(5)).is_err());
    }
}
