//! The helper that finds icons, as the window starts it.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use files_services::icons::{Helper, PICTURES, ROLE};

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

/// A picture, one colour all over: 24 bits, the lowest row first.
fn bmp(width: u32, height: u32) -> Vec<u8> {
    let row = (width * 3).next_multiple_of(4);
    let mut out = b"BM".to_vec();
    for number in [54 + row * height, 0, 54, 40, width, height, 0x0018_0001, 0, row * height, 0, 0, 0, 0] {
        out.extend(number.to_le_bytes());
    }
    out.resize((54 + row * height) as usize, 90);
    out
}

#[test]
fn the_helper_for_pictures_shows_what_is_in_files_and_leaves_alone_what_is_only_online() {
    let at = std::env::temp_dir().join(format!("mochi-files-thumbs-{}", std::process::id()));
    std::fs::create_dir_all(&at).unwrap();
    let file = |name: &str, bytes: &[u8]| {
        std::fs::write(at.join(name), bytes).unwrap();
        at.join(name)
    };
    let (wide, small) = (file("wide.bmp", &bmp(400, 100)), file("small.bmp", &bmp(8, 8)));
    let (broken, online) = (file("broken.jpg", b"no picture"), file("online.bmp", &bmp(400, 100)));
    // A name that Windows would tidy into another.
    let dot = std::path::PathBuf::from(format!(r"\\?\{}\dot.bmp.", at.display()));
    std::fs::write(&dot, bmp(40, 100)).unwrap();
    assert!(Command::new("attrib").arg("+O").arg(&online).status().unwrap().success());

    let mut command = Command::new(env!("CARGO_BIN_EXE_mochi-files"));
    command.arg(PICTURES);
    let mut helper = Helper::start(command).unwrap();
    // How many pixels of 40 × 40 it takes.
    let mut taken = |path: &Path| {
        let picture = helper.icon(path, 40, Duration::from_secs(30)).unwrap()?;
        assert_eq!(picture.side(), 40);
        Some(picture.pixels().iter().skip(3).step_by(4).filter(|&&alpha| alpha > 0).count())
    };
    assert_eq!(taken(&wide), Some(400));
    assert_eq!(taken(&small), Some(64), "not made larger");
    assert_eq!(taken(&at.join("dot.bmp.")), Some(640));
    assert_eq!((taken(&broken), taken(&online), taken(&at)), (None, None, None));
    std::fs::remove_file(&dot).unwrap();
    std::fs::remove_dir_all(&at).unwrap();
}
