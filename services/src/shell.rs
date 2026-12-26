//! Windows' own menu, the programs for a file, and properties, by a helper: this program again, in a role of its own, since they
//! run the code of other programs. The helper does not end with the window: a program or a sheet of properties opened
//! from it is the user's. It ends itself when nothing comes, and when nothing it showed is open any more.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use files_windows::menu::{self, Shell};
use files_windows::{Error, open};

use crate::pipe;

/// The first argument that makes this program the helper.
pub const ROLE: &str = "shell-helper";
/// How long something may take to show.
const PATIENCE: Duration = Duration::from_secs(15);
/// More files at once than anybody chooses are no question of ours, and more programs no answer.
const MOST: u32 = 10_000_000;
const MOST_PROGRAMS: u32 = 1000;
/// ERROR_CANCELLED as an HRESULT: the user has thought better of it.
const CANCELLED: u32 = 0x8007_04C7;
/// Windows would take one of the files for another.
const OTHER_FILE: u32 = 1;

/// Lines of Windows' menu that the window does itself, or what they do could not be undone there: by their names for programs.
/// "open" only of a folder, which Windows would show in Explorer.
const OURS: [&str; 8] = ["cut", "copy", "paste", "delete", "rename", "copyaspath", "undo", "redo"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Windows' own menu.
    Menu,
    Properties,
    /// Which programs there are for a file. Nothing shows.
    Programs,
    /// Open a file with `Question::program`, or have Windows ask with which.
    OpenWith,
}

const WISHES: [Wish; 4] = [Wish::Menu, Wish::Properties, Wish::Programs, Wish::OpenWith];

/// A program to open files with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    /// What Windows knows it by: its path, or a name that is none.
    pub id: PathBuf,
}

/// What came of a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// All is done.
    Done,
    /// A line of Windows' menu that the window is left to do, by its name for programs.
    Line(String),
    Programs(Vec<Program>),
}

/// What to show, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub wish: Wish,
    pub folder: PathBuf,
    /// In that folder; none for the menu of the folder itself.
    pub paths: Vec<PathBuf>,
    /// On the screen, pixels.
    pub at: (i32, i32),
    /// With the lines that Windows only has when Shift is held.
    pub more: bool,
    /// The window that asks.
    pub window: isize,
    /// Of a `Program`, or empty.
    pub program: PathBuf,
}

fn ask(out: &mut impl Write, question: &Question, patience: Duration) -> io::Result<()> {
    let mut all = Vec::new();
    let wish = WISHES.iter().position(|wish| *wish == question.wish).unwrap_or(0) as u32;
    // Windows' numbers for windows have 32 bits in every process.
    let numbers = [wish, question.at.0 as u32, question.at.1 as u32, u32::from(question.more), question.window as u32];
    numbers.into_iter().chain([patience.as_millis() as u32]).try_for_each(|n| pipe::write(&mut all, n))?;
    pipe::write_path(&mut all, &question.folder)?;
    pipe::write_path(&mut all, &question.program)?;
    pipe::write(&mut all, question.paths.len() as u32)?;
    question.paths.iter().try_for_each(|path| pipe::write_path(&mut all, path))?;
    out.write_all(&all)?;
    out.flush()
}

fn asked(from: &mut impl Read) -> io::Result<(Question, Duration)> {
    let wish = WISHES[pipe::read_upto(from, WISHES.len() as u32 - 1)? as usize];
    let at = (pipe::read(from)? as i32, pipe::read(from)? as i32);
    let more = pipe::read(from)? != 0;
    let window = pipe::read(from)? as i32 as isize;
    let patience = Duration::from_millis(pipe::read(from)?.into());
    let folder = pipe::read_path(from)?;
    let program = pipe::read_path(from)?;
    let count = pipe::read_upto(from, MOST)?;
    let paths = (0..count).map(|_| pipe::read_path(from)).collect::<io::Result<_>>()?;
    Ok((Question { wish, folder, paths, at, more, window, program }, patience))
}

/// Something has come of it: it does not hang.
static CAME: AtomicBool = AtomicBool::new(false);

/// Tells the window: 0 when something shows, and then what is left for it to do, which may be nothing. Or the code of what
/// went wrong, which is never 0. The window may be gone by then.
fn say(number: u32) {
    let mut out = io::stdout().lock();
    let _ = pipe::write(&mut out, number).and_then(|()| out.flush());
}

fn hand_back(verb: &str) {
    let mut out = io::stdout().lock();
    let _ = pipe::write_path(&mut out, Path::new(verb)).and_then(|()| out.flush());
}

/// Something shows, and nothing is left for the window to do. Told once.
fn shows() {
    if !CAME.swap(true, Ordering::Relaxed) {
        say(0);
        hand_back("");
    }
}

fn tell_programs(path: &Path) -> io::Result<()> {
    let found = menu::programs(path);
    CAME.store(true, Ordering::Relaxed);
    let mut answer = Vec::new();
    pipe::write(&mut answer, 0)?;
    pipe::write(&mut answer, found.len() as u32)?;
    for (name, id) in &found {
        pipe::write_path(&mut answer, Path::new(name))?;
        pipe::write_path(&mut answer, id)?;
    }
    let mut out = io::stdout().lock();
    out.write_all(&answer)?;
    out.flush()
}

fn hear_programs(from: &mut impl Read) -> io::Result<Vec<Program>> {
    let count = pipe::read_upto(from, MOST_PROGRAMS)?;
    let one = |_| {
        let name = pipe::read_path(from)?.to_string_lossy().into_owned();
        Ok(Program { name, id: pipe::read_path(from)? })
    };
    (0..count).map(one).collect()
}

/// The helper's whole life.
pub fn help() -> io::Result<()> {
    let (question, patience) = asked(&mut io::stdin().lock())?;
    menu::end_unless(&CAME, patience);
    let Question { wish, folder, paths, at, more, window, program } = question;
    let first = paths.first().map_or(Path::new(""), PathBuf::as_path);
    if wish == Wish::Programs {
        // Before there is a window here, which would take the keyboard.
        return tell_programs(first);
    }
    let shell = match Shell::start(window, at) {
        Ok(shell) => shell,
        Err(error) => {
            say(code(&error));
            return Ok(());
        }
    };
    let done = match wish {
        Wish::Programs => Ok(()),
        Wish::OpenWith if program.as_os_str().is_empty() => shell.choose_program(first, shows),
        Wish::OpenWith => shell.open_with(first, &program),
        Wish::Properties => shell.properties(&folder, &paths),
        Wish::Menu => {
            let one_folder = matches!(&paths[..], [path] if path.is_dir());
            let ours = |verb: &str| OURS.contains(&verb) || (one_folder && verb == "open");
            let shown = || {
                CAME.store(true, Ordering::Relaxed);
                say(0);
            };
            shell.menu(&folder, &paths, more, ours, shown, |verb| hand_back(verb.unwrap_or_default()))
        }
    };
    match done {
        Err(error) if !CAME.swap(true, Ordering::Relaxed) => {
            say(code(&error));
            return Ok(());
        }
        // What went wrong after that, Windows has said itself.
        _ => shows(),
    }
    shell.stay();
    Ok(())
}

fn code(error: &Error) -> u32 {
    if menu::is_other_file(error) { OTHER_FILE } else { error.code().0 as u32 }
}

/// Shows it, and gives what came of it. Waits as long as the menu is open.
pub(crate) fn run(question: &Question) -> Result<Answer, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.arg(ROLE);
    open::let_front();
    show(command, question, PATIENCE)
}

/// The same with the helper that `command` starts.
pub fn show(mut command: Command, question: &Question, patience: Duration) -> Result<Answer, String> {
    let chooses = question.wish == Wish::OpenWith && question.program.as_os_str().is_empty();
    let what = match question.wish {
        Wish::Menu => "show Windows' own menu",
        Wish::Properties => "show the properties",
        Wish::Programs => "find the programs for this file",
        Wish::OpenWith if chooses => "have Windows ask for a program",
        Wish::OpenWith => "open this file with that program",
    };
    let failed = |error: io::Error| format!("Cannot {what}: {error}");
    let started = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = started.map_err(failed)?;
    let (Some(mut questions), Some(mut answers)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(failed(io::ErrorKind::BrokenPipe.into()));
    };
    // When the helper has ended already, there is no answer either.
    let _ = ask(&mut questions, question, patience);
    drop(questions);
    match pipe::read(&mut answers) {
        Ok(0) => {}
        Ok(CANCELLED) => return Ok(Answer::Done),
        Ok(OTHER_FILE) => return Err(format!("Cannot {what}: Windows would take another file for this one")),
        Ok(code) => return Err(failed(io::Error::from_raw_os_error(win32(code)))),
        // It ended itself, or was ended by something in it.
        Err(_) if chooses => return Err("Windows was asked for its choice of programs, but does not show it".into()),
        Err(_) => return Err(format!("Cannot {what}. A program that adds to it may hang")),
    }
    if question.wish == Wish::Programs {
        return hear_programs(&mut answers).map(Answer::Programs).map_err(failed);
    }
    let verb = pipe::read_path(&mut answers).map_err(|_| "A program in Windows' menu has ended it".to_string())?;
    let verb = verb.to_string_lossy().into_owned();
    Ok(if verb.is_empty() { Answer::Done } else { Answer::Line(verb) })
}

/// The error of Windows' that an HRESULT is made of, if it is of one.
fn win32(code: u32) -> i32 {
    if code >> 16 == 0x8007 { (code & 0xFFFF) as i32 } else { code as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn questions_arrive_as_they_were_sent() {
        let half = PathBuf::from(OsString::from_wide(&[0xD83C, u16::from(b'x')]));
        let question = Question {
            wish: Wish::Properties,
            folder: r"C:\zażółć".into(),
            paths: vec![half, "b".into()],
            at: (-1920, 40),
            more: true,
            window: 0x1234_5678,
            program: "Microsoft.Photos!App".into(),
        };
        let mut sent = Vec::new();
        ask(&mut sent, &question, PATIENCE).unwrap();
        assert_eq!(asked(&mut &sent[..]).unwrap(), (question, PATIENCE));
        assert!(asked(&mut &sent[..sent.len() - 1]).is_err(), "cut off");
    }

    #[test]
    fn a_helper_that_ends_without_a_word_is_told_of() {
        let mut ends = Command::new("cmd");
        ends.args(["/c", "exit"]);
        let (folder, program) = ("x".into(), PathBuf::new());
        let question =
            Question { wish: Wish::Menu, folder, paths: vec![], at: (0, 0), more: false, window: 0, program };
        assert!(show(ends, &question, PATIENCE).unwrap_err().contains("may hang"));
    }
}
