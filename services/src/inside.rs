//! Whether there are certain words in a file. Only text is looked through, in pieces, so that it takes little room however large
//! the file is. A file that is only online is never opened: that would download it.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use files_windows::change::exact;
use files_windows::preview::old_text;

use crate::preview;
use crate::read::ONLINE_ONLY;

/// So much is read at a time.
const PIECE: usize = 128 << 10;

/// What came of looking into a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Has,
    /// They are not in there, or it is no text.
    Not,
    /// It is only online, or Windows does not let the user read it.
    Closed,
}

/// Whether all of `words`, which are in small letters as `files_core::search::small` makes them, are in the file at `path`.
/// `Not` as well once `ended` says that nobody wants to know.
pub(crate) fn look(path: &Path, words: &[String], ended: &dyn Fn() -> bool) -> Look {
    let Some(file) = open(path) else { return Look::Closed };
    match has(file, words, ended) {
        Ok(true) => Look::Has,
        Ok(false) => Look::Not,
        Err(_) => Look::Closed,
    }
}

/// The file at `path`, to be read. None when it is only online, or Windows does not let the user read it.
pub(crate) fn open(path: &Path) -> Option<File> {
    let path = exact(path);
    let online = |about: io::Result<fs::Metadata>| about.is_ok_and(|about| about.file_attributes() & ONLINE_ONLY != 0);
    // It may have gone online since its folder was read, and opening it could be enough to bring it back.
    if online(fs::symlink_metadata(&path)) {
        return None;
    }
    File::open(&path).ok().filter(|file| !online(file.metadata()))
}

/// How the letters are written in a file.
#[derive(Clone, Copy)]
enum Letters {
    /// `true` once some were in there that only this has.
    Utf8(bool),
    Utf16(fn([u8; 2]) -> u16),
    /// As before Unicode.
    Old,
}

fn has(mut from: impl Read, words: &[String], ended: &dyn Fn() -> bool) -> io::Result<bool> {
    let mut left: Vec<&str> = words.iter().map(String::as_str).collect();
    // A word can be in two pieces: so much of the last one is looked through again.
    let again = words.iter().map(String::len).max().unwrap_or(0).saturating_sub(1);
    // These letters are the same bytes in all but UTF-16, and in no other letter, so nothing has to be made of them.
    let plain = words.iter().all(|word| word.is_ascii());
    let mut piece = Vec::with_capacity(PIECE + again);
    let mut letters = None;
    // Most files that are no text are told by their start, and nothing more is read of them.
    let mut most = preview::START;
    // What was made of the last piece, as far as a word may begin in it.
    let mut before = String::new();
    loop {
        if ended() {
            return Ok(false);
        }
        let end = from.by_ref().take(most as u64).read_to_end(&mut piece)? < most;
        most = PIECE;
        let kind = *letters.get_or_insert_with(|| match piece[..] {
            [0xFF, 0xFE, ..] => Some(Letters::Utf16(u16::from_le_bytes)),
            [0xFE, 0xFF, ..] => Some(Letters::Utf16(u16::from_be_bytes)),
            _ => preview::is_text(&piece).then_some(Letters::Utf8(false)),
        });
        let Some(mut kind) = kind else { return Ok(false) };
        if plain && !matches!(kind, Letters::Utf16(_)) {
            left.retain(|word| !is_in(&piece, word.as_bytes()));
            piece.drain(..piece.len().saturating_sub(again));
        } else {
            let (text, rest) = read(&piece, &mut kind, end);
            letters = Some(Some(kind));
            before.extend(text.chars().flat_map(char::to_lowercase));
            left.retain(|word| !before.contains(word));
            let mut keep = before.len().saturating_sub(again);
            while !before.is_char_boundary(keep) {
                keep -= 1;
            }
            before.drain(..keep);
            piece.drain(..piece.len() - rest);
        }
        if left.is_empty() || end {
            return Ok(left.is_empty());
        }
    }
}

/// `bytes` as text, and how many at their end are the beginning of a letter that is still to come.
fn read(bytes: &[u8], letters: &mut Letters, end: bool) -> (String, usize) {
    match letters {
        Letters::Utf16(unit) => {
            let (pairs, odd) = bytes.as_chunks::<2>();
            let mut units: Vec<u16> = pairs.iter().map(|pair| unit(*pair)).collect();
            // The first half of a letter that has two.
            let half = !end && units.pop_if(|last| (0xD800..0xDC00).contains(last)).is_some();
            (String::from_utf16_lossy(&units), odd.len() + if half { 2 } else { 0 })
        }
        Letters::Old => (old_text(bytes), 0),
        Letters::Utf8(sure) => match std::str::from_utf8(bytes) {
            Ok(text) => {
                *sure |= !text.is_ascii();
                (text.into(), 0)
            }
            Err(error) => {
                let good = &bytes[..error.valid_up_to()];
                *sure |= !good.is_ascii();
                match error.error_len() {
                    None if !end => (String::from_utf8_lossy(good).into(), bytes.len() - good.len()),
                    // One byte that is wrong does not make it another kind of text.
                    _ if *sure => (String::from_utf8_lossy(bytes).into(), 0),
                    _ => {
                        *letters = Letters::Old;
                        (old_text(bytes), 0)
                    }
                }
            }
        },
    }
}

/// Whether `word`, in small letters from A to Z and signs, is in `bytes` in letters of any size.
fn is_in(bytes: &[u8], word: &[u8]) -> bool {
    place(bytes, word).is_some()
}

/// The same, and where it is first.
pub(crate) fn place(bytes: &[u8], word: &[u8]) -> Option<usize> {
    let Some((&first, rest)) = word.split_first() else { return Some(0) };
    let last = bytes.len().saturating_sub(rest.len());
    let other = first.to_ascii_uppercase();
    let mut at = 0;
    while let Some(found) = bytes[at..last].iter().position(|&byte| byte == first || byte == other) {
        at += found + 1;
        if bytes[at..at + rest.len()].eq_ignore_ascii_case(rest) {
            return Some(at - 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::search::small;

    fn finds(bytes: &[u8], words: &[&str]) -> bool {
        let words: Vec<String> = words.iter().map(|word| small(word)).collect();
        has(bytes, &words, &|| false).unwrap()
    }

    fn wide(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(bytes).collect()
    }

    #[test]
    fn words_are_found_in_every_kind_of_text_in_letters_of_any_size() {
        let text = "Der Zug nach ŻÓŁW fährt\r\num 9:15.";
        let little = [vec![0xFF, 0xFE], wide(text, u16::to_le_bytes)].concat();
        let big = [vec![0xFE, 0xFF], wide(text, u16::to_be_bytes)].concat();
        let marked = [vec![0xEF, 0xBB, 0xBF], text.as_bytes().to_vec()].concat();
        for bytes in [text.as_bytes(), &little, &big, &marked] {
            for word in ["zug", "DER", "żółw", "FÄHRT", "9:15.", "zug nach"] {
                assert!(finds(bytes, &[word]), "{word}");
            }
            assert!(finds(bytes, &["żółw", "um"]) && !finds(bytes, &["um", "bus"]), "all of them");
            assert!(!finds(bytes, &["zugnach"]));
        }
        assert!(finds(b"", &[]) && !finds(b"", &["a"]) && !finds(b"a", &["ab"]) && finds(b"ab", &["ab"]));
    }

    #[test]
    fn a_word_that_lies_in_two_pieces_is_found_at_every_place() {
        for word in ["needle", "żółw 🍡"] {
            let ends = [preview::START, preview::START + PIECE];
            for at in ends.into_iter().flat_map(|end| end - 14..end + 3) {
                let text = [vec![b'x'; at], word.as_bytes().to_vec(), vec![b'y'; PIECE]].concat();
                assert!(finds(&text, &[word]), "{word} at {at}");
            }
            for at in ends.into_iter().flat_map(|end| end / 2 - 10..end / 2 + 2) {
                let text = "x".repeat(at) + word + &"y".repeat(PIECE);
                assert!(finds(&[vec![0xFF, 0xFE], wide(&text, u16::to_le_bytes)].concat(), &[word]), "{word} at {at}");
            }
        }
    }

    #[test]
    fn what_is_no_text_is_left_alone_and_a_wrong_byte_does_not_hide_the_rest() {
        assert!(!finds(b"\x7fELF\0\0\0needle", &["needle"]));
        let broken: Vec<u8> = "ą ".bytes().chain([0xFF]).chain(" żółw".bytes()).collect();
        assert!(finds(&broken, &["żółw"]));
        // Text from before Unicode, whatever letters this Windows has for it.
        assert!(finds(b"caf\xE9 needle", &["needle"]));
        let old = small(&old_text(b"caf\xE9"));
        assert!(finds(b"CAF\xE9 needle", &[&old]) || old_text(b"\xE9") == "\u{FFFD}");
    }

    #[test]
    fn nobody_waits_for_a_file_that_is_not_wanted_any_more() {
        let endless = io::repeat(b'x');
        let left = std::cell::Cell::new(3);
        let ended = || left.replace(left.get() - 1) == 0;
        assert!(!has(endless, &["y".into()], &ended).unwrap());
    }
}
