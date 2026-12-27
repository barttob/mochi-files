//! The helper that plays films and songs, as the window starts it. The song is silence.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use files_services::play::ROLE;

/// The first thing that the helper says of the file at `path`, and the number after that when it is ready: how long it is. Then
/// what it writes for whoever starts it by hand.
fn first(path: &Path) -> ((u32, Option<u32>), String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mochi-files"));
    command.arg(ROLE).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let units: Vec<u16> = path.to_str().unwrap().encode_utf16().collect();
    let mut order: Vec<u8> = [0, units.len() as u32].into_iter().flat_map(u32::to_le_bytes).collect();
    order.extend(units.into_iter().flat_map(u16::to_le_bytes));
    let mut orders = child.stdin.take().unwrap();
    orders.write_all(&order).unwrap();
    orders.flush().unwrap();
    let mut from = child.stdout.take().unwrap();
    let mut number = || {
        let mut bytes = [0; 4];
        from.read_exact(&mut bytes).unwrap();
        u32::from_le_bytes(bytes)
    };
    let said = loop {
        match number() {
            // Where it is, which is said all the time.
            3 => _ = number(),
            0 => break (0, Some(number())),
            other => break (other, None),
        }
    };
    // It ends with the window.
    drop(orders);
    drop(from);
    let why = String::from_utf8_lossy(&child.wait_with_output().unwrap().stderr).into_owned();
    (said, why)
}

#[test]
fn it_says_how_long_a_song_is_and_what_it_cannot_play() {
    let folder = std::env::temp_dir().join(format!("mochi-files-play-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // Two seconds of silence, under a name that would be another one in a link.
    let mut song = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    let bytes = 2 * 2 * 8000u32;
    song[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
    for number in [16, 1 | 1 << 16, 8000, 16000, 2 | 16 << 16] {
        song.extend(u32::to_le_bytes(number));
    }
    song.extend(b"data");
    song.extend(bytes.to_le_bytes());
    song.resize(song.len() + bytes as usize, 0);
    let good = folder.join("zażółć 🍡 #1 50%20.wav");
    std::fs::write(&good, &song).unwrap();
    std::fs::write(folder.join("no.mp4"), [7; 5000]).unwrap();
    let (said, why) = first(&good);
    // A film plays without anything that makes a sound; a song has nothing else.
    let deaf = why.contains("0xC00D36FA") && said == (2, None);
    assert!(deaf || said == (0, Some(2000)), "{said:?}: {why}");
    for name in ["no.mp4", "gone.mp3"] {
        let (said, why) = first(&folder.join(name));
        assert_eq!(said, (2, None), "{name}: {why}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
