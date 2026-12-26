//! The installer and uninstaller for one user: no administrator's rights, everything in the user's own folders and
//! HKEY_CURRENT_USER.
//!
//! Unlike Mochi Shell's it never closes a window or replaces a program that runs: files may be being copied, and a window
//! of the old version would start helpers of the new one, which it could not talk to.

use std::fs;
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use files_core::config::TEMPLATE;
use mochi_windows::{process, registry, shortcut};

use crate::instead::{self, Keys};
use crate::{REPO, VERSION, write_whole};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MochiFiles";
const EXE: &str = "mochi-files.exe";
const LINK: &str = "Mochi Files.lnk";
/// The only folder that is removed as a whole ends like this.
const DIR_ENDING: &str = r"\Programs\MochiFiles";
/// How long windows and helpers may take to end once they were closed.
const PATIENCE: Duration = Duration::from_secs(10);
/// Windows' flags for a new process: without a console, and without a window for one.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where things go; tests have a folder and a key of their own.
struct Places {
    /// The program's folder.
    dir: PathBuf,
    /// The Start menu's folder for programs.
    programs: PathBuf,
    uninstall_key: String,
    /// What opens folders.
    openers: Keys,
    /// Settings, and what else is kept.
    data: [PathBuf; 2],
}

impl Places {
    fn real() -> Result<Self, String> {
        let programs = shortcut::programs_folder().map_err(|e| format!("The Start menu cannot be found: {e}"))?;
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from).ok_or(format!("{name} is not set"));
        let data = [folder("APPDATA")?.join("MochiFiles"), folder("LOCALAPPDATA")?.join("MochiFiles")];
        Ok(Self { dir: install_dir()?, programs, uninstall_key: UNINSTALL_KEY.into(), openers: Keys::real(), data })
    }

    fn exe(&self) -> PathBuf {
        self.dir.join(EXE)
    }

    fn link(&self) -> PathBuf {
        self.programs.join(LINK)
    }
}

/// `%LOCALAPPDATA%\Programs\MochiFiles`.
pub fn install_dir() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("Programs").join("MochiFiles"))
}

/// The installed program.
pub(crate) fn exe() -> Result<PathBuf, String> {
    Ok(install_dir()?.join(EXE))
}

/// Whether this process runs from the installed copy.
pub fn is_installed_copy() -> bool {
    let here = std::env::current_exe();
    here.is_ok_and(|here| exe().is_ok_and(|exe| same_file(&here, &exe)))
}

/// Installs this program, or puts it in the place of an older one, once nobody runs that.
pub fn install() -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| format!("This program cannot be found: {e}"))?;
    install_to(&Places::real()?, &current, PATIENCE)
}

fn install_to(places: &Places, from: &Path, patience: Duration) -> Result<(), String> {
    let exe = places.exe();
    if !same_file(from, &exe) {
        wait_until_closed(&exe, patience)?;
        // Its bytes and not the file: a copy would keep Windows' note that it was downloaded, and ask at every start.
        let program = fs::read(from).map_err(|e| format!("This program cannot be read: {e}"))?;
        write_whole(&exe, &program).map_err(|e| format!("{} cannot be written: {e}", exe.display()))?;
    }
    register(places)?;
    create_settings(&places.data[0].join("files.toml")).map_err(|e| format!("files.toml cannot be made: {e}"))
}

/// files.toml with every option switched off, never over one that is there.
pub fn create_settings(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    match fs::File::create_new(path) {
        Ok(mut file) => file.write_all(TEMPLATE.as_bytes()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// Removes what `install` added, and unless `keep` the settings and what else this program has stored. Its folder is left
/// for `remove_program`, since this may be the program in it.
pub fn uninstall(keep: bool) -> Result<(), String> {
    uninstall_from(&Places::real()?, keep, PATIENCE)?;
    files_windows::registry::openers_changed();
    Ok(())
}

fn uninstall_from(places: &Places, keep: bool, patience: Duration) -> Result<(), String> {
    wait_until_closed(&places.exe(), patience)?;
    // First: folders must never be left to a program that is gone.
    instead::turn_off(&places.openers, &places.exe())?;
    if !keep {
        for folder in &places.data {
            remove(fs::remove_dir_all(folder)).map_err(|e| format!("{} cannot be removed: {e}", folder.display()))?;
        }
    }
    // After what can fail because a file is in use, so that it can be tried again from Windows' list of apps.
    let link = places.link();
    remove(fs::remove_file(&link)).map_err(|e| format!("{} cannot be removed: {e}", link.display()))?;
    registry::delete_tree(&places.uninstall_key).map_err(|e| format!("Windows' list of apps cannot be changed: {e}"))
}

/// Removes the program's folder a moment after this process has ended. Call it last.
pub fn remove_program() -> Result<(), String> {
    let dir = install_dir()?;
    if dir.exists() { remove_later(&dir).map(drop) } else { Ok(()) }
}

fn remove(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

/// Starts the installed program.
pub fn launch() -> Result<(), String> {
    let exe = exe()?;
    let started = Command::new(&exe).creation_flags(DETACHED_PROCESS).spawn();
    started.map(drop).map_err(|e| format!("{} cannot be started: {e}", exe.display()))
}

/// Waits until no other process runs `exe`. Only the user closes windows.
fn wait_until_closed(exe: &Path, patience: Duration) -> Result<(), String> {
    if process::wait_for_exit_of(exe, patience) {
        return Ok(());
    }
    Err("Mochi Files is open. Close all its windows, and Windows' properties opened from it, then try again".into())
}

/// The entry in Windows' list of apps and the shortcut in the Start menu.
fn register(places: &Places) -> Result<(), String> {
    let exe = places.exe();
    let size = fs::metadata(&exe).map_or(0, |about| about.len().div_ceil(1024));
    let strings = [
        ("DisplayName", "Mochi Files".to_string()),
        ("DisplayVersion", VERSION.to_string()),
        ("Publisher", "Mochi".to_string()),
        ("InstallLocation", places.dir.display().to_string()),
        ("DisplayIcon", exe.display().to_string()),
        ("UninstallString", format!("\"{}\" uninstall", exe.display())),
        ("URLInfoAbout", format!("https://github.com/{REPO}")),
    ];
    let numbers = [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", u32::try_from(size).unwrap_or(u32::MAX))];
    let failed = |e: mochi_windows::Error| format!("Windows' list of apps cannot be changed: {e}");
    for (name, value) in &strings {
        registry::set_string(&places.uninstall_key, name, value).map_err(failed)?;
    }
    for (name, value) in numbers {
        registry::set_dword(&places.uninstall_key, name, value).map_err(failed)?;
    }
    let link = places.link();
    fs::create_dir_all(&places.programs).map_err(|e| format!("The Start menu cannot be changed: {e}"))?;
    shortcut::create(&link, &exe, "", "Files and folders")
        .map_err(|e| format!("{} cannot be made: {e}", link.display()))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let full = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into()).as_os_str().to_ascii_lowercase();
    full(a) == full(b)
}

/// The line for `cmd` that removes the program's folder after about 2 seconds, and tries once more a little later. Only for
/// a folder that ends in `\Programs\MochiFiles`.
fn removal_line(dir: &Path) -> Result<String, String> {
    let text = dir.to_str().ok_or("The program's folder has a name that is no text")?;
    let start = text.len().checked_sub(DIR_ENDING.len()).filter(|start| *start > 0 && text.is_char_boundary(*start));
    let ends_right = start.is_some_and(|start| text[start..].eq_ignore_ascii_case(DIR_ENDING));
    if !dir.is_absolute() || !ends_right || text.contains(['"', '%', '\r', '\n']) {
        return Err(format!("{text} is not removed: it is not Mochi Files' folder"));
    }
    let wait = |n| format!("ping -n {n} 127.0.0.1 >nul");
    Ok(format!("{} & rd /s /q \"{text}\" & if exist \"{text}\" ({} & rd /s /q \"{text}\")", wait(3), wait(6)))
}

fn remove_later(dir: &Path) -> Result<Child, String> {
    let line = removal_line(dir)?;
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot is not set")?;
    Command::new(Path::new(&system).join("System32").join("cmd.exe"))
        .args(["/d", "/s", "/c"])
        .raw_arg(format!("\"{line}\""))
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("{} cannot be removed: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_folder;

    fn places(root: &Path, test: &str) -> Places {
        Places {
            dir: root.join("Programs").join("MochiFiles"),
            programs: root.join("Start"),
            uninstall_key: format!(r"Software\MochiFilesTest-{test}-{}", std::process::id()),
            openers: Keys {
                classes: format!(r"Software\MochiFilesTest-{test}-{}\Classes", std::process::id()),
                kept: format!(r"Software\MochiFilesTest-{test}-{}\Before", std::process::id()),
            },
            data: [root.join("Roaming"), root.join("Local")],
        }
    }

    #[test]
    fn installs_updates_and_leaves_nothing_behind() {
        let root = temp_folder("install");
        let places = places(&root, "install");
        let setup = root.join("Setup.exe");
        fs::write(&setup, "old").unwrap();
        // As a browser marks what it has downloaded.
        fs::write(root.join("Setup.exe:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3").unwrap();
        install_to(&places, &setup, Duration::ZERO).unwrap();
        let value = |name| registry::get_string(&places.uninstall_key, name);
        assert_eq!(value("DisplayVersion").as_deref(), Some(VERSION));
        assert_eq!(value("UninstallString"), Some(format!("\"{}\" uninstall", places.exe().display())));
        assert!(places.link().exists());
        assert!(!fs::exists(places.dir.join("mochi-files.exe:Zone.Identifier")).unwrap_or(false));
        let settings = places.data[0].join("files.toml");
        fs::write(&settings, "[view]\nhidden = true").unwrap();
        fs::create_dir_all(&places.data[1]).unwrap();
        fs::write(places.data[1].join("favourites.txt"), "mine").unwrap();

        fs::write(&setup, "new").unwrap();
        install_to(&places, &setup, Duration::ZERO).unwrap();
        assert_eq!(fs::read(places.exe()).unwrap(), b"new");
        assert_eq!(fs::read_dir(&places.dir).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(&settings).unwrap(), "[view]\nhidden = true", "the user's own stay");

        instead::turn_on(&places.openers, &places.exe()).unwrap();
        uninstall_from(&places, true, Duration::ZERO).unwrap();
        assert!(!instead::is_on(&places.openers, &places.exe()), "folders open in Explorer again");
        assert!(value("DisplayName").is_none() && !places.link().exists() && settings.exists());
        uninstall_from(&places, false, Duration::ZERO).unwrap();
        assert!(places.data.iter().all(|folder| !folder.exists()), "and a second time is no mistake");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_program_that_runs_is_neither_replaced_nor_removed() {
        let root = temp_folder("running");
        let places = places(&root, "running");
        fs::create_dir_all(&places.dir).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        fs::copy(Path::new(&system).join(r"System32\PING.EXE"), places.exe()).unwrap();
        let before = fs::read(places.exe()).unwrap();
        let mut running = Command::new(places.exe())
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let setup = root.join("Setup.exe");
        fs::write(&setup, "new").unwrap();
        fs::create_dir_all(&places.data[1]).unwrap();
        let short = Duration::from_millis(50);
        assert!(install_to(&places, &setup, short).unwrap_err().contains("Close all its windows"));
        assert!(uninstall_from(&places, false, short).is_err());
        assert!(fs::read(places.exe()).unwrap() == before && places.data[1].exists());
        assert!(registry::get_string(&places.uninstall_key, "DisplayName").is_none(), "nothing half done");
        running.kill().unwrap();
        running.wait().unwrap();
        install_to(&places, &setup, Duration::from_secs(5)).unwrap();
        assert_eq!(fs::read(places.exe()).unwrap(), b"new");
        uninstall_from(&places, false, Duration::ZERO).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_the_programs_own_folder_is_removed() {
        for wrong in [
            r"C:\Users\a\AppData\Local\MochiFiles",
            r"C:\Users\a\AppData\Local\Programs",
            r"C:\Users\a\AppData\Local\Programs\MochiShell",
            r"Programs\MochiFiles",
            r"\Programs\MochiFiles",
            r"C:\",
            r"C:\a%PATH%\Programs\MochiFiles",
        ] {
            assert!(removal_line(Path::new(wrong)).is_err(), "{wrong}");
        }
        let root = temp_folder("removal");
        let dir = root.join("Programs").join("MochiFiles");
        fs::create_dir_all(dir.join("in")).unwrap();
        fs::write(dir.join("in").join("file"), "x").unwrap();
        fs::write(root.join("Programs").join("keep"), "x").unwrap();
        assert!(remove_later(&dir).unwrap().wait().unwrap().success());
        assert!(!dir.exists() && root.join("Programs").join("keep").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
