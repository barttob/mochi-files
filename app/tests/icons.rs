//! The helper that finds icons, as the window starts it.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use files_services::icons::{Helper, ROLE};

#[test]
fn the_helper_gives_icons_of_programs_that_have_one() {
    let at = std::env::temp_dir().join(format!("mochi-files-icons-{}", std::process::id()));
    std::fs::create_dir_all(at.join("folder")).unwrap();
    let plain = at.join("plain.exe");
    std::fs::write(&plain, "not a program").unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_mochi-files"));
    command.arg(ROLE);
    let mut helper = Helper::start(command).unwrap();
    let mut icon = |path: &Path| helper.icon(path, 20, Duration::from_secs(30)).unwrap();
    let windows = std::env::var("SystemRoot").unwrap();
    let explorer = icon(&Path::new(&windows).join("explorer.exe")).unwrap();
    assert_eq!(explorer.side(), 20);
    let alphas = || explorer.pixels().iter().skip(3).step_by(4);
    assert!(alphas().any(|&alpha| alpha == 255) && alphas().any(|&alpha| alpha == 0), "a shape on nothing");
    assert_eq!(icon(&plain), None);
    assert_eq!(icon(&at.join("folder")), None);
    assert_eq!(icon(&at.join("gone.exe")), None);
    std::fs::remove_dir_all(&at).unwrap();
}
