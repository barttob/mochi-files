//! Crash reports: written to `%LOCALAPPDATA%\MochiFiles\crashes` when Mochi Files panics or
//! crashes. They stay on this PC: nothing here sends them.

use std::backtrace::Backtrace;
use std::fs;
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use mochi_windows::crash::NativeCrash;

use crate::{REPO, VERSION};

/// The role given to `install`, for native crash reports (their handler is a plain `fn`).
static ROLE: OnceLock<&'static str> = OnceLock::new();

/// A backtrace longer than this is cut.
const MAX_BACKTRACE: usize = 8 * 1024;

/// Older ones than so many go.
const KEPT: usize = 20;

/// The role of the process with the window. Only then has the user seen something end.
pub const WINDOW: &str = "window";

fn last_line() -> String {
    format!(
        "This report stays on this PC. To send it, paste it at https://github.com/{REPO}/issues/new; it may name files."
    )
}

/// One saved report.
#[derive(Debug)]
struct Report {
    path: PathBuf,
    text: String,
}

impl Report {
    fn role(&self) -> Option<&str> {
        self.text.lines().next()?.rsplit_once('(')?.1.strip_suffix(')')
    }
}

/// Writes a report on a panic or a native crash of this process; `role` goes into the report.
pub fn install(role: &'static str) {
    let _ = ROLE.set(role);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let (file, line) = info.location().map_or(("unknown", 0), |l| (l.file(), l.line()));
        let backtrace = Backtrace::force_capture().to_string();
        let text = panic_report(role, &now_text(), &panic_message(info), file, line, &backtrace);
        // Release builds abort right after the hooks, so the report is written before going on.
        if let Ok(folder) = folder() {
            let _ = save_in(&folder, unix_now(), &text);
        }
        previous(info);
    }));
    mochi_windows::crash::on_native_crash(native_crash);
}

/// The newest report of a window that ended since the last time, which counts as told of from now on.
pub fn news() -> Option<PathBuf> {
    // Looking makes no folder: most never have one.
    news_in(&crate::state_dir().ok()?.join("crashes"))
}

fn news_in(folder: &Path) -> Option<PathBuf> {
    let all = listed(folder);
    let seen = seen_secs(folder);
    let new = all.iter().find(|(secs, report)| *secs > seen && report.role() == Some(WINDOW));
    let new = new.map(|(_, report)| report.path.clone());
    if let Some((newest, _)) = all.first().filter(|(newest, _)| *newest > seen) {
        let _ = crate::write_whole(&folder.join("seen"), newest.to_string().as_bytes());
    }
    for (_, old) in all.iter().skip(KEPT) {
        let _ = fs::remove_file(&old.path);
    }
    new
}

/// The reports folder, created if missing.
fn folder() -> io::Result<PathBuf> {
    let folder = crate::state_dir()?.join("crashes");
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Writes a report on an unhandled exception; runs on the dying thread, so it does as little as it can.
fn native_crash(crash: &NativeCrash) {
    let role = ROLE.get().copied().unwrap_or("unknown");
    let text = native_report(role, &now_text(), crash);
    if let Ok(folder) = folder() {
        let _ = save_in(&folder, unix_now(), &text);
    }
}

fn panic_message(info: &PanicHookInfo) -> String {
    let payload = info.payload();
    match (payload.downcast_ref::<&str>(), payload.downcast_ref::<String>()) {
        (Some(text), _) => (*text).to_string(),
        (_, Some(text)) => text.clone(),
        _ => "(no message)".into(),
    }
}

fn panic_report(role: &str, when: &str, message: &str, file: &str, line: u32, backtrace: &str) -> String {
    let mut backtrace = backtrace.trim_end();
    let mut cut = "";
    if backtrace.len() > MAX_BACKTRACE {
        backtrace = &backtrace[..floor_char_boundary(backtrace, MAX_BACKTRACE)];
        backtrace = backtrace.rfind('\n').map_or(backtrace, |newline| &backtrace[..newline]);
        cut = "\n(backtrace cut)";
    }
    format!(
        "Mochi Files {VERSION} ({role})\n{when}\npanic: {message} at {file}:{line}\n\nbacktrace:\n{backtrace}{cut}\n\n{}\n",
        last_line()
    )
}

fn native_report(role: &str, when: &str, crash: &NativeCrash) -> String {
    format!(
        "Mochi Files {VERSION} ({role})\n{when}\ncrash: 0x{:08X} in {}+0x{:X}\n\n{}\n",
        crash.code,
        crash.module,
        crash.offset,
        last_line()
    )
}

/// The local time as `2026-12-17 00:41`.
fn now_text() -> String {
    let t = mochi_windows::locale::now();
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute)
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Writes `crash-<secs>.txt` (or `crash-<secs>-<n>.txt` when that exists) without replacing any file.
fn save_in(folder: &Path, secs: u64, text: &str) -> io::Result<PathBuf> {
    for n in 0..100 {
        let name = if n == 0 { format!("crash-{secs}.txt") } else { format!("crash-{secs}-{n}.txt") };
        let path = folder.join(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "too many reports in one second"))
}

/// The seconds and same-second number in a report's file name, or None for any other file.
fn report_key(name: &str) -> Option<(u64, u32)> {
    let stem = name.strip_prefix("crash-")?.strip_suffix(".txt")?;
    let (secs, n) = stem.split_once('-').unwrap_or((stem, "0"));
    Some((secs.parse().ok()?, n.parse().ok()?))
}

/// Reports with their seconds, newest first.
fn listed(folder: &Path) -> Vec<(u64, Report)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut reports: Vec<((u64, u32), Report)> = entries
        .flatten()
        .filter_map(|entry| {
            let key = report_key(entry.file_name().to_str()?)?;
            let text = fs::read_to_string(entry.path()).ok()?;
            Some((key, Report { path: entry.path(), text }))
        })
        .collect();
    reports.sort_by_key(|(key, _)| std::cmp::Reverse(*key));
    reports.into_iter().map(|((secs, _), report)| (secs, report)).collect()
}

fn seen_secs(folder: &Path) -> u64 {
    fs::read_to_string(folder.join("seen")).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    (0..=index.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_folder;

    #[test]
    fn a_report_says_what_and_where_and_is_not_endless() {
        let text = panic_report("window", "2026-12-17 00:41", "index out of bounds", "view.rs", 42, "0: main");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("Mochi Files {VERSION} (window)"));
        assert_eq!(lines[2], "panic: index out of bounds at view.rs:42");
        assert!(text.contains("0: main") && lines.last().unwrap().contains("stays on this PC"));
        let cut = panic_report("window", "now", "boom", "a.rs", 1, &"żółć\n".repeat(4000));
        assert!(cut.len() < MAX_BACKTRACE + 400 && cut.contains("(backtrace cut)"));
        let crash = NativeCrash { code: 0xC000_0005, module: "mochi-files.exe".into(), offset: 0x1a2b };
        let native = native_report("window", "2026-12-17 00:41", &crash);
        assert_eq!(native.lines().nth(2), Some("crash: 0xC0000005 in mochi-files.exe+0x1A2B"));
    }

    #[test]
    fn the_newest_crash_of_a_window_is_told_once_and_old_reports_go() {
        let folder = temp_folder("crashes");
        let save = |secs, role| save_in(&folder, secs, &panic_report(role, "now", "boom", "a.rs", 3, "")).unwrap();
        assert_eq!(news_in(&folder), None);
        save(100, "window");
        let newer = save(200, "window");
        let same_second = save(200, "shell-helper");
        assert_ne!(newer, same_second);
        assert_eq!(news_in(&folder), Some(newer), "a helper ends without the user seeing it");
        assert_eq!(news_in(&folder), None);
        save(300, "shell-helper");
        assert_eq!(news_in(&folder), None);
        fs::write(folder.join("notes.txt"), "not a report").unwrap();
        (400..430).for_each(|secs| _ = save(secs, "window"));
        assert!(news_in(&folder).is_some());
        assert_eq!(listed(&folder).len(), KEPT);
        assert!(folder.join("notes.txt").exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
