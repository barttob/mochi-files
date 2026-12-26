//! mochi-files.exe: reads the command line and shows the window, or draws its looks into pictures.

#![windows_subsystem = "windows"]

mod args;
mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use args::Role;
use files_services::hand::{self, Start};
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
        Role::Window { folder, config, exit_after_ms, new_window, alone } => {
            let folder = folder.map(|folder| std::path::absolute(&folder).unwrap_or(folder));
            let beside = new_window || alone;
            let post = if beside {
                None
            } else {
                match hand::begin(&hand::name(config.as_deref()), folder.as_deref()) {
                    Start::Handed => return ExitCode::SUCCESS,
                    Start::First(post) => Some(post),
                    Start::Beside => None,
                }
            };
            // Only the first window keeps its tabs: two would write over each other's.
            let file = |name: &str| match &config {
                Some(config) => Some(config.with_extension(name)),
                None => kept(name),
            };
            let tabs = file("tabs.txt").filter(|_| post.is_some());
            let views_file = file("views.txt").filter(|_| !alone);
            // The user's own, so every window may change them.
            let favourites_file = file("favourites.txt").filter(|_| !alone);
            let stands_file = file("window.txt").filter(|_| !alone);
            let jobs_file = file("jobs.txt").filter(|_| !alone);
            let mut again = vec!["--new-window".into()];
            if let Some(config) = &config {
                again.extend(["--config".into(), config.into()]);
            }
            let settings = config.or_else(settings);
            let mut session = tabs.as_ref().map(|tabs| keep::load(tabs, settings.as_deref())).unwrap_or_default();
            if folder.is_some() || session.tabs.is_empty() {
                let folder = folder.or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
                session.show(folder.unwrap_or_else(|| r"C:\".into()));
            }
            let views = views_file.as_ref().map(|views| keep::load_views(views, settings.as_deref()));
            let (views, views_file) = (views.unwrap_or_default(), views_file.filter(|_| post.is_some()));
            let favourites = favourites_file.as_deref().map(keep::load_favourites).unwrap_or_default();
            let stands = stands_file.as_deref().map(keep::load_stands).unwrap_or_default();
            let options = files_window::Options {
                session,
                tabs,
                views,
                views_file,
                favourites,
                favourites_file,
                stands,
                stands_file: stands_file.filter(|_| post.is_some()),
                jobs_file,
                post,
                new_window,
                again,
                settings,
                exit_after_ms,
            };
            files_window::run(options).map_err(|e| e.to_string())
        }
        Role::Render(options) => render::run(&options),
        Role::Icons => files_services::icons::help().map_err(|error| error.to_string()),
        Role::Bin => files_services::bin::help().map_err(|error| error.to_string()),
        Role::Shell => files_services::shell::help().map_err(|error| error.to_string()),
        Role::Admin(name) => files_services::help_admin(&name).map_err(|error| error.to_string()),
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

/// Where the tabs, views, favourites and the window's place are kept.
fn kept(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("MochiFiles").join(name))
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
