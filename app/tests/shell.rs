//! The helper that shows Windows' own menu, as the window starts it. Nothing is seen here: it is asked for what cannot be.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use files_services::shell::{Answer, Question, ROLE, Wish, show};

fn asked(wish: Wish, name: &str, patience: Duration) -> Result<Answer, String> {
    let folder = std::env::temp_dir();
    let paths: Vec<PathBuf> = vec![folder.join(name)];
    let mut command = Command::new(env!("CARGO_BIN_EXE_mochi-files"));
    command.arg(ROLE);
    let program = "mochi-files never there.exe".into();
    show(command, &Question { wish, folder, paths, at: (0, 0), more: false, window: 0, program }, patience)
}

#[test]
fn it_knows_the_programs_for_a_file_and_says_when_one_is_gone() {
    let long = Duration::from_secs(60);
    let Ok(Answer::Programs(all)) = asked(Wish::Programs, "x.txt", long) else { panic!() };
    assert!(!all.is_empty() && all.iter().all(|program| !program.name.is_empty()));
    let name = format!("mochi-files-open-{}.txt", std::process::id());
    let file = std::env::temp_dir().join(&name);
    std::fs::write(&file, "x").unwrap();
    let gone = asked(Wish::OpenWith, &name, long);
    std::fs::remove_file(file).unwrap();
    assert!(gone.unwrap_err().starts_with("Cannot open this file with that program"));
}

#[test]
fn what_cannot_be_shown_is_told_and_what_hangs_is_ended() {
    let long = Duration::from_secs(60);
    let gone = asked(Wish::Menu, "mochi-files never there.txt", long).unwrap_err();
    assert!(gone.starts_with("Cannot show Windows' own menu: "), "{gone}");
    let other = asked(Wish::Properties, "mochi-files never there.", long).unwrap_err();
    assert!(other.contains("another file"), "{other}");
    let start = Instant::now();
    let hangs = asked(Wish::Menu, "mochi-files never there.txt", Duration::ZERO);
    assert!(hangs.is_err() && start.elapsed() < Duration::from_secs(20), "{hangs:?}");
}
