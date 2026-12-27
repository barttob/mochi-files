//! The part of a text around the first place with certain words, which may be far down in a large file.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::time::{Duration, Instant};

use files_core::search::find_small;

use crate::{inside, preview};

/// Lines that are shown before it, to scroll up to.
const BEFORE: usize = 200;
/// A line longer than this is looked through in parts, and shown from a little before the place.
const LONG: u64 = 64 << 10;
const A_LITTLE: usize = 200;
/// Text in UTF-16 is rare, and looked through only so far.
const WIDE: u64 = 32 << 20;
/// Nobody waits longer. Then the beginning is shown.
const PATIENCE: Duration = Duration::from_secs(3);

/// A part of a text, and how many lines are above it.
#[derive(Debug, PartialEq)]
pub(crate) struct Part {
    pub text: String,
    pub above: u32,
}

/// What of `file` is around the first of `words`, which are in small letters, no longer than `most` bytes. None when that is in
/// its first `most` bytes and `lines` lines, or not found, or it is no text: then its beginning does.
pub(crate) fn part(file: &File, words: &[String], most: u64, lines: usize) -> io::Result<Option<Part>> {
    let mut from = BufReader::with_capacity(256 << 10, file);
    let start = from.fill_buf()?;
    match start {
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] => {
            let mut bytes = Vec::new();
            from.take(WIDE).read_to_end(&mut bytes)?;
            return Ok(preview::text(&bytes).and_then(|text| wide(&text, words, most, lines)));
        }
        start if !preview::is_text(start) => return Ok(None),
        _ => {}
    }
    let began = Instant::now();
    // Where the last lines begin, and the number of each.
    let mut before: VecDeque<(u64, u32)> = VecDeque::with_capacity(BEFORE + 1);
    let (mut at, mut number, mut whole) = (0, 0, true);
    let mut line = Vec::new();
    loop {
        line.clear();
        if from.by_ref().take(LONG).read_until(b'\n', &mut line)? == 0 || began.elapsed() > PATIENCE {
            return Ok(None);
        }
        if whole {
            before.push_back((at, number));
            if before.len() > BEFORE + 1 {
                before.pop_front();
            }
        }
        if let Some(place) = words.iter().filter_map(|word| first(&line, word)).min() {
            let end = at + line.len() as u64;
            if end <= most && (number as usize) < lines {
                return Ok(None);
            }
            let (mut start, above) = *before.front().unwrap_or(&(0, 0));
            let (mut start_line, long) = (above, !whole || line.len() as u64 == LONG || end - start > most / 2);
            if long {
                (start, start_line) = (at + place.saturating_sub(A_LITTLE) as u64, number);
            }
            let mut file = file;
            file.seek(SeekFrom::Start(start))?;
            let mut bytes = Vec::new();
            file.take(most).read_to_end(&mut bytes)?;
            // Not in the middle of a letter.
            let cut = if long { bytes.iter().take(3).take_while(|byte| **byte & 0xC0 == 0x80).count() } else { 0 };
            return Ok(preview::text(&bytes[cut..]).map(|text| Part { text, above: start_line }));
        }
        at += line.len() as u64;
        whole = line.last() == Some(&b'\n');
        number += u32::from(whole);
    }
}

/// Where `word` is first in a line.
fn first(line: &[u8], word: &str) -> Option<usize> {
    if word.is_ascii() {
        return inside::place(line, word.as_bytes());
    }
    find_small(&preview::text(line)?, word, 0).map(|at| at.start)
}

fn wide(text: &str, words: &[String], most: u64, lines: usize) -> Option<Part> {
    let mut at = 0;
    let starts: Vec<usize> = text.split_inclusive('\n').map(|line| (at, at += line.len()).0).collect();
    let found = words.iter().filter_map(|word| find_small(text, word, 0)).map(|at| at.start).min()?;
    let line = starts.partition_point(|start| *start <= found) - 1;
    if found as u64 <= most && line < lines {
        return None;
    }
    let mut above = line.saturating_sub(BEFORE);
    let mut start = starts[above];
    if (found - start) as u64 > most / 2 {
        (above, start) = (line, whole_letters(text, found.saturating_sub(A_LITTLE)));
    }
    let end = whole_letters(text, start + most as usize);
    Some(Part { text: text[start..end].into(), above: above as u32 })
}

/// `at`, or the last place before it that is not in the middle of a letter.
fn whole_letters(text: &str, at: usize) -> usize {
    (0..=at.min(text.len())).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: u64 = 4000;
    const LINES: usize = 100;

    fn around(bytes: &[u8], words: &[&str]) -> Option<Part> {
        let at = std::env::temp_dir().join(format!("mochi-files-around-{:?}", std::thread::current().id()));
        std::fs::write(&at, bytes).unwrap();
        let words: Vec<String> = words.iter().map(|word| files_core::search::small(word)).collect();
        let part = part(&File::open(&at).unwrap(), &words, MOST, LINES).unwrap();
        std::fs::remove_file(&at).unwrap();
        part
    }

    #[test]
    fn a_place_far_down_comes_with_the_lines_before_it() {
        let mut lines: Vec<String> = (1..=90_000).map(|i| format!("{i}")).collect();
        lines[70_000] = "the ŻÓŁW and a Needle".into();
        let text = lines.join("\n");
        let wide = |bytes: fn(u16) -> [u8; 2], mark: [u8; 2]| {
            [mark.to_vec(), text.encode_utf16().flat_map(bytes).collect()].concat()
        };
        for bytes in
            [text.clone().into_bytes(), wide(u16::to_le_bytes, [0xFF, 0xFE]), wide(u16::to_be_bytes, [0xFE, 0xFF])]
        {
            for word in ["needle", "żółw"] {
                let Part { text, above } = around(&bytes, &["nowhere", word]).unwrap();
                let shown: Vec<&str> = text.lines().collect();
                assert_eq!((above, shown[0], shown[BEFORE]), (69_800, "69801", "the ŻÓŁW and a Needle"), "{word}");
                assert!(text.len() as u64 <= MOST);
            }
            assert_eq!(around(&bytes, &["nowhere"]), None);
            assert_eq!(around(&bytes, &["12"]), None, "at its beginning");
        }
    }

    #[test]
    fn a_place_deep_in_one_long_line_is_shown_from_a_little_before_it() {
        for letter in ["x", "ż"] {
            // Also where one part of the line ends and the next begins.
            for before in [200_000, LONG as usize / letter.len() + 40] {
                let text = format!("one\n{}needle{}", letter.repeat(before), "y".repeat(9000));
                let Part { text, above } = around(text.as_bytes(), &["needle"]).unwrap();
                let at = text.find("needle").unwrap();
                assert!(above == 1 && at <= A_LITTLE && text.starts_with(letter), "{letter} {before} {at}");
            }
        }
    }

    #[test]
    fn what_is_no_text_has_no_such_place() {
        let bytes = [vec![0; 9000], b"needle".to_vec()].concat();
        assert_eq!(around(&bytes, &["needle"]), None);
        assert_eq!(around(b"", &["needle"]), None);
    }
}
