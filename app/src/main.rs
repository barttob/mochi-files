//! mochi-files.exe: reads the command line and shows the window, or draws its looks into pictures.

#![windows_subsystem = "windows"]

mod args;
mod benchmark;
mod render;

use std::path::PathBuf;
use std::process::ExitCode;

use args::Role;
use files_core::config::Config;
use files_fresh::{crash, install, instead, release};
use files_services::hand::{self, Start};
use files_services::keep;
use files_window::setup;

fn main() -> ExitCode {
    mochi_windows::system::attach_parent_console();
    let is_setup = std::env::current_exe().is_ok_and(|exe| args::is_setup(&exe));
    let role = match args::parse(std::env::args_os().skip(1), is_setup) {
        Ok(role) => role,
        Err(error) => {
            eprintln!("mochi-files: {error}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    // Not for what is run by hand, which says itself what went wrong.
    let reports = match &role {
        Role::Window { .. } => Some(crash::WINDOW),
        Role::Settings(_) => Some("settings"),
        Role::Sizes(..) => Some("sizes"),
        Role::Icons => Some(files_services::icons::ROLE),
        Role::Bin => Some(files_services::bin::ROLE),
        Role::Thumbs => Some(files_services::icons::PICTURES),
        Role::Preview => Some(files_services::preview::ROLE),
        Role::Play => Some(files_services::play::ROLE),
        Role::Shell => Some(files_services::shell::ROLE),
        Role::Index(_) => Some(files_services::index::ROLE),
        Role::Admin(_) => Some(files_services::ADMIN),
        _ => None,
    };
    if let Some(name) = reports {
        crash::install(name);
    }
    let done = match role {
        Role::Window { folder, config, exit_after_ms, new_window, alone, instead } => {
            let folder = folder.map(|folder| match std::path::absolute(&folder) {
                Ok(whole) if !files_core::bin::is(&folder) => whole,
                _ => folder,
            });
            let beside = new_window || alone;
            let name = hand::name(config.as_deref());
            // Before the folder is handed over: whoever wants a file shown looks for the window at once.
            let meant = folder.clone().filter(|_| instead).map(|folder| hand::listen(name.clone(), folder));
            let post = if beside {
                None
            } else {
                match hand::begin(&name, folder.as_deref()) {
                    Start::Handed => {
                        meant.into_iter().for_each(|meant| drop(meant.join()));
                        return ExitCode::SUCCESS;
                    }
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
            let arranged_file = file("favourites.txt").filter(|_| !alone);
            let stands_file = file("window.txt").filter(|_| !alone);
            let jobs_file = file("jobs.txt").filter(|_| !alone);
            let names = file("names").filter(|_| !alone);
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
            let arranged = arranged_file.as_deref().map(keep::load_arranged).unwrap_or_default();
            // A mistake in it is said by the window.
            let written = settings.as_ref().and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
            let config = Config::parse(&written).unwrap_or_default();
            let stands = stands_file.as_deref().map(keep::load_stands).unwrap_or_default();
            let options = files_window::Options {
                session,
                tabs,
                views,
                views_file,
                arranged,
                arranged_file,
                config,
                stands,
                stands_file: stands_file.filter(|_| post.is_some()),
                jobs_file,
                names,
                post,
                new_window,
                again,
                settings,
                exit_after_ms,
            };
            files_window::run(options).map_err(|e| e.to_string())
        }
        Role::Render(options) => render::run(&options),
        Role::Benchmark(options) => benchmark::run(&options),
        Role::Icons => files_services::icons::help().map_err(|error| error.to_string()),
        Role::Bin => files_services::bin::help().map_err(|error| error.to_string()),
        Role::Thumbs => files_services::icons::help_pictures().map_err(|error| error.to_string()),
        Role::Preview => files_services::preview::help().map_err(|error| error.to_string()),
        Role::Play => files_services::play::help().map_err(|error| error.to_string()),
        Role::Shell => files_services::shell::help().map_err(|error| error.to_string()),
        Role::Index(folder) => files_services::index::help(folder).map_err(|error| error.to_string()),
        Role::Admin(name) => files_services::help_admin(&name).map_err(|error| error.to_string()),
        Role::Setup(kind) => setup::run(kind).map_err(|error| error.to_string()).and_then(|removed| {
            // The last thing done: it goes once this process has ended.
            if removed { install::remove_program() } else { Ok(()) }
        }),
        Role::Settings(file) => match file.or_else(settings) {
            Some(file) => files_window::settings::run(std::path::absolute(&file).unwrap_or(file)),
            None => Err("APPDATA is not set".into()),
        },
        Role::Sizes(folder, config) => files_window::sizes::run(std::path::absolute(&folder).unwrap_or(folder), config),
        Role::Instead(on) => instead::turn(on),
        Role::Keygen => release::keygen().map(|key| println!("{key}")),
        Role::CopyKey => release::copy_key().map(|()| {
            println!("The private key is on the clipboard. Paste it into the secret, then copy something else.");
        }),
        Role::Sign(manifest) => release::sign(&manifest).map(|signature| println!("{}", signature.display())),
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
    let path = PathBuf::from(std::env::var_os("APPDATA")?).join("MochiFiles").join("files.toml");
    let _ = install::create_settings(&path);
    Some(path)
}
