//! The command line.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage:
  mochi-files [folder]                     open a folder in the window that is open, or beside the tabs of last time
      --new-window                         in a window of its own, whose tabs are not kept
      --config <file>                      settings other than %APPDATA%\\MochiFiles\\files.toml, with tabs of their own
      --alone                              without the tabs of last time, and without keeping these
      --exit-after-ms <n>                  close again, for measuring
  mochi-files render                       draw the window's looks as PNG files, with sample data
      --light  --scale <percent>  --out <folder>
  mochi-files help";

#[derive(Debug, PartialEq)]
pub enum Role {
    Window {
        folder: Option<PathBuf>,
        config: Option<PathBuf>,
        exit_after_ms: Option<u32>,
        new_window: bool,
        alone: bool,
    },
    Render(Render),
    /// Started by the window for itself (`files_services::icons`); not in `USAGE`.
    Icons,
    /// The same (`files_services::bin`).
    Bin,
    /// The same (`files_services::shell`).
    Shell,
    /// The same with an administrator's rights (`files_services::help_admin`), and the name of its pipes.
    Admin(String),
    Help,
}

#[derive(Debug, PartialEq)]
pub struct Render {
    pub light: bool,
    pub scale: f32,
    pub out: PathBuf,
}

/// Folders may have names that are not valid Unicode; options never do.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Role, String> {
    let mut arguments = arguments.into_iter().peekable();
    match arguments.peek().and_then(|first| first.to_str()) {
        Some("help" | "--help" | "-h") => return Ok(Role::Help),
        Some(files_services::icons::ROLE) => return Ok(Role::Icons),
        Some(files_services::bin::ROLE) => return Ok(Role::Bin),
        Some(files_services::shell::ROLE) => return Ok(Role::Shell),
        Some(files_services::ADMIN) => {
            let name = arguments.nth(1).and_then(|name| name.into_string().ok());
            return name.map(Role::Admin).ok_or("it is started by the window alone".into());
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
    let (mut new_window, mut alone) = (false, false);
    while let Some(argument) = arguments.next() {
        let shown = argument.to_string_lossy().into_owned();
        let mut value = || arguments.next().ok_or(format!("{shown} needs a value"));
        match shown.as_str() {
            "--config" => config = Some(value()?.into()),
            "--new-window" => new_window = true,
            "--alone" => alone = true,
            "--exit-after-ms" => {
                let ms = value()?.to_string_lossy().parse();
                exit_after_ms = Some(ms.map_err(|_| "--exit-after-ms needs a number")?);
            }
            option if option.starts_with("--") => return Err(format!("there is no option {option}")),
            _ if folder.is_some() => return Err("one folder at a time".into()),
            _ => folder = Some(argument.into()),
        }
    }
    Ok(Role::Window { folder, config, exit_after_ms, new_window, alone })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Role, String> {
        parse(line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn reads_folders_and_options() {
        let window = |folder: &str, ms| {
            let folder = Some(folder.into());
            Role::Window { folder, config: None, exit_after_ms: ms, new_window: ms.is_none(), alone: ms.is_some() }
        };
        assert_eq!(read(r"D:\x --exit-after-ms 5 --alone"), Ok(window(r"D:\x", Some(5))));
        assert_eq!(read(r"--new-window D:\x"), Ok(window(r"D:\x", None)));
        assert!(matches!(read(""), Ok(Role::Window { folder: None, .. })));
        assert!(matches!(read("render --scale 150 --light"), Ok(Role::Render(Render { light: true, scale: 1.5, .. }))));
        for wrong in ["a b", "--nope", "--config", "render --scale 5", "render x", "--exit-after-ms x"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
