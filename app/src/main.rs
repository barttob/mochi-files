//! mochi-files.exe: reads the command line and shows the window, or draws its looks into pictures.

#![windows_subsystem = "windows"]

mod args;
mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use args::Role;
use files_services::keep;

fn main() -> ExitCode {
    mochi_windows::system::attach_parent_console();
    let role = match args::parse(std::env::args_os().skip(1)) {
        Ok(role) => role,
        Err(error) => {
            eprintln!("mochi-files: {error}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    let done = match role {
        Role::Window { folder, config, exit_after_ms, alone } => {
            let tabs = config.as_ref().map(|config| config.with_extension("tabs.txt")).or_else(tabs).filter(|_| !alone);
            let settings = config.or_else(settings);
            let mut session = tabs.as_ref().map(|tabs| keep::load(tabs, settings.as_deref())).unwrap_or_default();
            if folder.is_some() || session.tabs.is_empty() {
                let folder = folder.or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
                session.show(std::path::absolute(folder.unwrap_or_else(|| r"C:\".into())).unwrap_or_default());
            }
            let options = files_window::Options { session, tabs, settings, exit_after_ms };
            files_window::run(options).map_err(|e| e.to_string())
        }
        Role::Render(options) => render::run(&options),
        Role::Icons => files_services::icons::help().map_err(|error| error.to_string()),
        Role::Help => {
            println!("{}", args::USAGE);
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mochi-files: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Where the tabs are kept.
fn tabs() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"MochiFiles\tabs.txt"))
}

/// files.toml in %APPDATA%\MochiFiles, written with every option switched off when there is none.
fn settings() -> Option<PathBuf> {
    use std::io::Write;
    let folder = PathBuf::from(std::env::var_os("APPDATA")?).join("MochiFiles");
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join("files.toml");
    // Never over one that is there.
    if let Ok(mut file) = std::fs::File::create_new(&path) {
        let _ = file.write_all(files_core::config::TEMPLATE.as_bytes());
    }
    Some(path)
}
