//! The command line.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_window::setup::Kind;

pub const USAGE: &str = "\
Usage:
  mochi-files [folder]                     open a folder in the window that is open, or beside the tabs of last time
      --new-window                         in a window of its own, whose tabs are not kept
      --config <file>                      settings other than %APPDATA%\\MochiFiles\\files.toml, with tabs of their own
      --alone                              without the tabs of last time, and without keeping these
      --exit-after-ms <n>                  close again, for measuring
  mochi-files render                       draw the window's looks as PNG files, with sample data
      --light  --scale <percent>  --out <folder>
  mochi-files benchmark                    measure its speed and memory, in a folder of its own
      --files <n>                          with so many files instead of 100000
      --no-windows                         without opening windows, for start and memory
  mochi-files settings                     change the settings in a window; --config <file> for others
  mochi-files sizes <folder>               show what takes room in a folder; --config <file> as above
  mochi-files instead-of-explorer on|off   open folders with the installed Mochi Files, or as before
  mochi-files install                      install it for you, or this version in place of another
  mochi-files uninstall                    remove it
  mochi-files help";

#[derive(Debug, PartialEq)]
pub enum Role {
    Window {
        folder: Option<PathBuf>,
        config: Option<PathBuf>,
        exit_after_ms: Option<u32>,
        new_window: bool,
        alone: bool,
        /// Windows has started it for a folder in place of Explorer, and may still say which file in it is meant.
        instead: bool,
    },
    Render(Render),
    Benchmark(Benchmark),
    /// The window for this file with settings, or for the usual one.
    Settings(Option<PathBuf>),
    /// The window that shows how much room everything in this folder takes, and the settings of the one with folders.
    Sizes(PathBuf, Option<PathBuf>),
    /// The window that installs or removes this program.
    Setup(Kind),
    /// Whether folders are to be opened with this program.
    Instead(bool),
    /// For whoever makes releases: make the key, copy it for GitHub, and sign this file. Not in `USAGE`.
    Keygen,
    CopyKey,
    Sign(PathBuf),
    /// Started by the window for itself (`files_services::icons`); not in `USAGE`.
    Icons,
    /// The same (`files_services::bin`).
    Bin,
    /// The same (`files_services::shell`).
    Shell,
    /// The same for pictures of what is in files.
    Thumbs,
    /// The same (`files_services::preview`).
    Preview,
    /// The same (`files_services::play`).
    Play,
    /// The same (`files_services::index`), with the folder for its files.
    Index(Option<PathBuf>),
    /// The same with an administrator's rights (`files_services::help_admin`), and the name of its pipes.
    Admin(String),
    Help,
}

#[derive(Debug, PartialEq)]
pub struct Benchmark {
    pub files: usize,
    /// Open windows too, for the start and memory.
    pub windows: bool,
}

#[derive(Debug, PartialEq)]
pub struct Render {
    pub light: bool,
    pub scale: f32,
    pub out: PathBuf,
}

/// Whether the program is called like the one to download, also after a browser has put a number behind it.
pub fn is_setup(exe: &Path) -> bool {
    exe.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("mochifilessetup"))
}

/// Folders may have names that are not valid Unicode; options never do. The setup program installs when it is told nothing.
pub fn parse(arguments: impl IntoIterator<Item = OsString>, is_setup: bool) -> Result<Role, String> {
    let mut arguments = arguments.into_iter().peekable();
    let is_empty = arguments.peek().is_none();
    let first = arguments.peek().and_then(|first| first.to_str()).map(str::to_string);
    match first.as_deref() {
        None if is_setup && is_empty => return Ok(Role::Setup(Kind::Install)),
        Some(word @ ("settings" | "sizes" | "install" | "uninstall" | "release" | "instead-of-explorer")) => {
            let words: Vec<OsString> = arguments.by_ref().skip(1).collect();
            let known = match (word, words.iter().map(|word| word.to_str()).collect::<Vec<_>>().as_slice()) {
                ("settings", []) => Role::Settings(None),
                ("settings", [Some("--config"), _]) => Role::Settings(Some((&words[1]).into())),
                ("sizes", [_]) => Role::Sizes(whole(words[0].clone()), None),
                ("sizes", [_, Some("--config"), _]) => Role::Sizes(whole(words[0].clone()), Some((&words[2]).into())),
                ("install", []) => Role::Setup(Kind::Install),
                ("install", [Some("--update")]) => Role::Setup(Kind::Update),
                ("uninstall", []) => Role::Setup(Kind::Uninstall),
                ("instead-of-explorer", [Some("on")]) => Role::Instead(true),
                ("instead-of-explorer", [Some("off")]) => Role::Instead(false),
                ("release", [Some("keygen")]) => Role::Keygen,
                ("release", [Some("copy-key")]) => Role::CopyKey,
                ("release", [Some("sign"), _]) => Role::Sign((&words[1]).into()),
                _ => return Err(format!("{word} does not know that")),
            };
            return Ok(known);
        }
        Some("help" | "--help" | "-h") => return Ok(Role::Help),
        Some(files_services::icons::ROLE) => return Ok(Role::Icons),
        Some(files_services::bin::ROLE) => return Ok(Role::Bin),
        Some(files_services::shell::ROLE) => return Ok(Role::Shell),
        Some(files_services::icons::PICTURES) => return Ok(Role::Thumbs),
        Some(files_services::preview::ROLE) => return Ok(Role::Preview),
        Some(files_services::play::ROLE) => return Ok(Role::Play),
        Some(files_services::index::ROLE) => return Ok(Role::Index(arguments.nth(1).map(PathBuf::from))),
        Some(files_services::ADMIN) => {
            let name = arguments.nth(1).and_then(|name| name.into_string().ok());
            return name.map(Role::Admin).ok_or("it is started by the window alone".into());
        }
        Some("benchmark") => {
            arguments.next();
            let mut benchmark = Benchmark { files: 100_000, windows: true };
            while let Some(argument) = arguments.next() {
                match argument.to_str() {
                    Some("--no-windows") => benchmark.windows = false,
                    Some("--files") => {
                        let count = arguments.next().and_then(|count| count.to_str()?.parse().ok());
                        let count = count.filter(|count| (1000..=1_000_000).contains(count));
                        benchmark.files = count.ok_or("--files must be from 1000 to 1000000")?;
                    }
                    _ => return Err(format!("benchmark does not know {}", argument.to_string_lossy())),
                }
            }
            return Ok(Role::Benchmark(benchmark));
        }
        Some("render") => {
            arguments.next();
            let mut render = Render { light: false, scale: 1.0, out: r"target\render".into() };
            while let Some(argument) = arguments.next() {
                let argument = argument.to_string_lossy();
                let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
                match &*argument {
                    "--light" => render.light = true,
                    "--scale" => {
                        let percent = value()?.to_string_lossy().parse::<u16>().ok();
                        let percent = percent.filter(|p| (50..=400).contains(p));
                        render.scale = f32::from(percent.ok_or("--scale must be from 50 to 400")?) / 100.0;
                    }
                    "--out" => render.out = value()?.into(),
                    other => return Err(format!("render does not know {other}")),
                }
            }
            return Ok(Role::Render(render));
        }
        _ => {}
    }
    let (mut folder, mut config, mut exit_after_ms) = (None, None, None);
    let (mut new_window, mut alone, mut instead) = (false, false, false);
    while let Some(argument) = arguments.next() {
        let shown = argument.to_string_lossy().into_owned();
        let mut value = || arguments.next().ok_or(format!("{shown} needs a value"));
        match shown.as_str() {
            "--config" => config = Some(value()?.into()),
            "--new-window" => new_window = true,
            "--alone" => alone = true,
            files_fresh::instead::ARGUMENT => instead = true,
            "--exit-after-ms" => {
                let ms = value()?.to_string_lossy().parse();
                exit_after_ms = Some(ms.map_err(|_| "--exit-after-ms needs a number")?);
            }
            option if option.starts_with("--") => return Err(format!("there is no option {option}")),
            _ if folder.is_some() => return Err("one folder at a time".into()),
            _ => folder = Some(whole(argument)),
        }
    }
    Ok(Role::Window { folder, config, exit_after_ms, new_window, alone, instead })
}

/// A drive in quotes, `"D:\\"`, comes as `D:"`: a backslash before a quote makes that a part of the name, where it cannot be.
fn whole(folder: OsString) -> PathBuf {
    match folder.to_str().and_then(|folder| folder.strip_suffix('"')) {
        Some(folder) => format!(r"{folder}\").into(),
        None => folder.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Role, String> {
        parse(line.split_whitespace().map(OsString::from), false)
    }

    #[test]
    fn the_setup_program_is_known_by_its_name() {
        for name in ["MochiFilesSetup.exe", "MochiFilesSetup (1).exe", "mochifilessetup-0.2.0.exe"] {
            assert!(is_setup(&Path::new(r"C:\Downloads").join(name)), "{name}");
        }
        assert!(!is_setup(Path::new(r"C:\MochiFilesSetup\mochi-files.exe")));
        assert_eq!(parse([], true), Ok(Role::Setup(Kind::Install)));
        assert!(matches!(parse([], false), Ok(Role::Window { .. })));
        assert_eq!(parse(["install".into(), "--update".into()], true), Ok(Role::Setup(Kind::Update)));
        assert_eq!(read("uninstall"), Ok(Role::Setup(Kind::Uninstall)));
        assert!(read("uninstall now").is_err() && read("release").is_err());
        // A folder that is called so is still a folder, by its path.
        assert!(matches!(read(r".\install"), Ok(Role::Window { folder: Some(_), .. })));
    }

    #[test]
    fn reads_folders_and_options() {
        let window = |folder: &str, ms: Option<u32>| {
            let folder = Some(folder.into());
            let (new_window, alone) = (ms.is_none(), ms.is_some());
            Role::Window { folder, config: None, exit_after_ms: ms, new_window, alone, instead: false }
        };
        assert_eq!(read(r"D:\x --exit-after-ms 5 --alone"), Ok(window(r"D:\x", Some(5))));
        assert_eq!(read(r"--new-window D:\x"), Ok(window(r"D:\x", None)));
        let started = |folder: &str| parse(["--instead-of-explorer".into(), folder.into()], false);
        for (given, meant) in [("D:\"", r"D:\"), (r"D:\a b", r"D:\a b"), ("\\\\server\\share\"", r"\\server\share\")] {
            let Ok(Role::Window { folder, instead: true, .. }) = started(given) else { panic!("{given}") };
            assert_eq!(folder, Some(meant.into()));
        }
        assert_eq!(read("instead-of-explorer off"), Ok(Role::Instead(false)));
        assert!(read("instead-of-explorer").is_err());
        assert_eq!(read("settings"), Ok(Role::Settings(None)));
        let benchmark = Benchmark { files: 5000, windows: false };
        assert_eq!(read("benchmark --files 5000 --no-windows"), Ok(Role::Benchmark(benchmark)));
        assert_eq!(read("settings --config x.toml"), Ok(Role::Settings(Some("x.toml".into()))));
        assert_eq!(read(r"sizes D:\x"), Ok(Role::Sizes(r"D:\x".into(), None)));
        assert_eq!(read(r"sizes D:\x --config y"), Ok(Role::Sizes(r"D:\x".into(), Some("y".into()))));
        assert!(read("sizes").is_err());
        assert!(matches!(read(""), Ok(Role::Window { folder: None, .. })));
        assert!(matches!(read("render --scale 150 --light"), Ok(Role::Render(Render { light: true, scale: 1.5, .. }))));
        for wrong in [
            "a b",
            "--nope",
            "--config",
            "render --scale 5",
            "render x",
            "benchmark x",
            "benchmark --files 5",
            "--exit-after-ms x",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
