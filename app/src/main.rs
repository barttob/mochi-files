//! mochi-files.exe: reads the command line and shows the window, or draws its looks into pictures.

#![windows_subsystem = "windows"]

mod args;
mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use args::Role;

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
        Role::Window { folder, config, exit_after_ms } => {
            let folder = folder.or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
            let folder = std::path::absolute(folder.unwrap_or_else(|| r"C:\".into())).unwrap_or_default();
            let settings = config.or_else(settings);
            files_window::run(files_window::Options { folder, settings, exit_after_ms }).map_err(|e| e.to_string())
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
