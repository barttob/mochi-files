//! What is in a file, to be seen without opening it: a picture, a page or the text. A helper looks into it, since codecs are
//! other programs' code. A file that is only online is never looked into: that would download it.

use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::ops::Range;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use files_core::search::find_small;
use files_windows::bin::tidied;
use files_windows::change::exact;
use files_windows::preview::{Eyes, Image, old_text};
use mochi_core::events::Picture;

use crate::archive;
use crate::around::{self, Part};
use crate::helper::Helper;
use crate::pipe::{read, read_path, read_upto, write, write_path};
use crate::read::ONLINE_ONLY;

/// The first argument that makes this program the helper.
pub const ROLE: &str = "preview-helper";
/// How long one file may take, the start of the helper included.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the user has to have gone on before a helper is ended that still looks into the last one.
const OVERTAKEN: Duration = Duration::from_millis(250);
const LOOK: Duration = Duration::from_millis(25);
/// How long the helper stays without a question.
const IDLE: Duration = Duration::from_secs(20);
/// So much of a text is shown: bytes read, lines, and letters of each.
const TEXT: u64 = 256 << 10;
const LINES: usize = 5000;
const LETTERS: usize = 500;
/// A line whose first word that was looked for has more letters before it is shown from so many before that.
const FAR: usize = 60;
const NEAR: usize = 30;
/// More places are not marked.
const PLACES: usize = 5000;
/// So many words are looked for, no longer than so many bytes.
const WORDS: usize = 16;
const WORD: usize = 4096;
/// So much is looked at to tell whether it is text.
pub(crate) const START: usize = 8 << 10;
/// The largest file that is taken out of an archive to be looked into.
pub(crate) const ARCHIVED: u64 = 64 << 20;
/// Larger pictures are not asked for, pixels each way.
const LARGEST: u32 = 4096;

const PICTURES: [&str; 17] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "ico",
    "jxl", "dng",
];

/// What is shown of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Picture {
        /// In the middle of a square, with nothing around it: shared pictures have no other shape.
        picture: Picture,
        /// Of that, what it takes, pixels.
        size: (u32, u32),
        /// How large it is in the file, or 0 when that is not known.
        whole: (u32, u32),
        /// Of a document: which page this is, from 0, and how many there are.
        pages: Option<(u32, u32)>,
    },
    Text {
        lines: Arc<Vec<String>>,
        /// How many lines of the file are above these.
        above: usize,
        /// There is more of it below.
        cut: bool,
        /// Where the words are that were looked for: in which of these lines, and which bytes of that.
        found: Arc<Vec<(usize, Range<usize>)>>,
    },
    /// Its contents are not on this PC.
    Online,
    /// There is nothing to show of it.
    Nothing,
}

/// A file to look into, and which page if it has any, no larger than so many pixels.
#[derive(Clone, Debug)]
pub(crate) struct Wanted {
    pub path: PathBuf,
    pub modified: i64,
    pub page: u32,
    pub most: (u32, u32),
    /// Words that were looked for, in small letters: of a text, the part with them is shown.
    pub words: Vec<String>,
}

/// What the helper says of a file.
#[derive(Debug, PartialEq)]
enum Told {
    Nothing,
    Online,
    /// How many lines are above it, and whether there is more.
    Text(String, u32, bool),
    Image(Image, Option<(u32, u32)>),
}

fn look(eyes: &Eyes, path: &Path, page: u32, most: (u32, u32), words: &[String]) -> io::Result<Told> {
    let there = exact(path);
    // Of the link and not of what it leads to, which costs nothing online.
    let about = fs::symlink_metadata(&there)?;
    if about.file_attributes() & ONLINE_ONLY != 0 {
        return Ok(Told::Online);
    }
    if about.is_dir() {
        return Ok(Told::Nothing);
    }
    let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
    if PICTURES.contains(&kind.as_str())
        && let Ok(image) = eyes.picture(path, most)
    {
        return Ok(Told::Image(image, None));
    }
    // Windows takes such a path for that of another file here.
    if kind == "pdf"
        && !tidied(path)
        && let Ok((image, pages)) = eyes.pdf(path, page, most)
    {
        return Ok(Told::Image(image, Some(pages)));
    }
    let mut file = File::open(&there)?;
    if !words.is_empty() {
        if let Some(Part { text, above }) = around::part(&file, words, TEXT, LINES)? {
            return Ok(Told::Text(text, above, true));
        }
        file.rewind()?;
    }
    let mut bytes = Vec::new();
    file.take(TEXT).read_to_end(&mut bytes)?;
    let cut = about.len() > bytes.len() as u64;
    if let Some(text) = text(&bytes) {
        return Ok(Told::Text(text, 0, cut));
    }
    let side = most.0.max(most.1);
    Ok(eyes.thumbnail(path, side).map_or(Told::Nothing, |image| Told::Image(image, None)))
}

/// A small picture of what is in the file at `path`, as `side` rows of `side` pixels.
pub(crate) fn small(eyes: &Eyes, path: &Path, side: u32) -> Option<Vec<u8>> {
    // It may have gone online since the folder was read.
    let about = fs::symlink_metadata(exact(path)).ok()?;
    if about.is_dir() || about.file_attributes() & ONLINE_ONLY != 0 {
        return None;
    }
    let most = (side, side);
    // Windows keeps those it has made once.
    let image = eyes.small(path, side).or_else(|| eyes.picture(path, most).ok()).or_else(|| {
        let pdf = path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("pdf")) && !tidied(path);
        pdf.then(|| eyes.pdf(path, 0, most).ok()).flatten().map(|(image, _)| image)
    })?;
    (image.width > 0 && image.height > 0 && image.width.max(image.height) <= side)
        .then(|| squared(image.pixels, image.width, image.height, side))
}

/// `bytes`, perhaps cut off, as text; None when they are something else.
pub(crate) fn text(bytes: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|pair| unit(*pair)).collect();
        Some(String::from_utf16_lossy(&units))
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if !is_text(bytes) {
        return None;
    }
    Some(match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        // The last letter was cut in two.
        Err(error) if error.error_len().is_none() => String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into(),
        Err(_) => old_text(bytes),
    })
}

/// Whether a file that begins with `bytes` is text, unless it says that it is UTF-16.
pub(crate) fn is_text(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(START)];
    let odd = |byte: &&u8| matches!(byte, 0..=8 | 14..=26 | 28..=31);
    // Text has no zeros, and hardly any other signs that write nothing.
    !start.contains(&0) && start.iter().filter(odd).count() * 50 <= start.len()
}

/// A line as it is shown, from a little before the first of `words` when that is far to the right.
fn shown(line: &str, words: &[String]) -> String {
    let first = words.iter().filter_map(|word| find_small(line, word, 0)).map(|at| at.start).min();
    let before = first.map_or(0, |at| line[..at].chars().count());
    let skip = if before > FAR { before - NEAR } else { 0 };
    let mut out = String::from(if skip > 0 { "… " } else { "" });
    for letter in line.chars().skip(skip).take(LETTERS) {
        match letter {
            '\t' => out.push_str("    "),
            letter if letter.is_control() => out.push(' '),
            letter => out.push(letter),
        }
    }
    out
}

/// `text` in lines as they are shown. Whether something was left out.
fn lines(text: &str, words: &[String]) -> (Vec<String>, bool) {
    let mut all = text.lines();
    let lines = all.by_ref().take(LINES).map(|line| shown(line, words)).collect();
    (lines, all.next().is_some())
}

/// Where `words` are in `lines`, in order and with nothing twice.
fn places(lines: &[String], words: &[String]) -> Vec<(usize, Range<usize>)> {
    let mut out: Vec<(usize, Range<usize>)> = Vec::new();
    for (i, line) in lines.iter().enumerate().take_while(|(i, _)| *i < LINES) {
        let begins = out.len();
        for word in words {
            let mut from = 0;
            while let Some(at) = find_small(line, word, from) {
                from = at.end;
                out.push((i, at));
            }
        }
        out[begins..].sort_unstable_by_key(|(_, at)| at.start);
        // Of two that lie in one another there is one.
        let mut end = 0;
        let mut last = begins;
        for one in begins..out.len() {
            if out[one].1.start < end {
                end = end.max(out[one].1.end);
                out[last - 1].1.end = end;
            } else {
                end = out[one].1.end;
                out.swap(last, one);
                last += 1;
            }
        }
        out.truncate(last);
        if out.len() >= PLACES {
            break;
        }
    }
    out
}

fn say(out: &mut impl Write, told: &Told) -> io::Result<()> {
    match told {
        Told::Nothing => write(out, 0)?,
        Told::Online => write(out, 1)?,
        Told::Text(text, above, cut) => {
            write(out, 2)?;
            write(out, *above)?;
            write(out, u32::from(*cut))?;
            write(out, text.len() as u32)?;
            out.write_all(text.as_bytes())?;
        }
        Told::Image(image, pages) => {
            let (page, pages) = pages.unwrap_or((0, 0));
            let numbers = [3, image.width, image.height, image.whole.0, image.whole.1, page, pages];
            numbers.into_iter().try_for_each(|number| write(out, number))?;
            out.write_all(&image.pixels)?;
        }
    }
    out.flush()
}

fn hear(from: &mut impl Read) -> io::Result<Told> {
    let bytes = |from: &mut dyn Read, count: usize| {
        let mut bytes = vec![0; count];
        from.read_exact(&mut bytes).map(|()| bytes)
    };
    Ok(match read_upto(from, 3)? {
        0 => Told::Nothing,
        1 => Told::Online,
        2 => {
            let (above, cut) = (read(from)?, read(from)? != 0);
            // One byte of old text may be three here.
            let count = read_upto(from, 3 * TEXT as u32)?;
            let text = String::from_utf8(bytes(from, count as usize)?);
            Told::Text(text.map_err(|_| io::ErrorKind::InvalidData)?, above, cut)
        }
        _ => {
            let (width, height) = (read_upto(from, LARGEST)?, read_upto(from, LARGEST)?);
            let (whole, page, pages) = ((read(from)?, read(from)?), read(from)?, read(from)?);
            let pixels = bytes(from, width as usize * height as usize * 4)?;
            Told::Image(Image { width, height, pixels, whole }, (pages > 0).then_some((page, pages)))
        }
    })
}

/// The helper's whole life.
pub fn help() -> io::Result<()> {
    let (mut from, mut out) = (io::stdin().lock(), io::BufWriter::new(io::stdout().lock()));
    let eyes = Eyes::start().map_err(io::Error::other)?;
    loop {
        let width = match read_upto(&mut from, LARGEST) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            width => width?,
        };
        let most = (width, read_upto(&mut from, LARGEST)?);
        let page = read(&mut from)?;
        let mut words = Vec::new();
        for _ in 0..read_upto(&mut from, WORDS as u32)? {
            let mut word = vec![0; read_upto(&mut from, WORD as u32)? as usize];
            from.read_exact(&mut word)?;
            words.push(String::from_utf8(word).map_err(|_| io::ErrorKind::InvalidData)?);
        }
        let path = read_path(&mut from)?;
        say(&mut out, &look(&eyes, &path, page, most, &words).unwrap_or(Told::Nothing))?;
    }
}

/// What the window shows of what the helper has told.
fn seen(told: Told, words: &[String]) -> Seen {
    match told {
        Told::Nothing => Seen::Nothing,
        Told::Online => Seen::Online,
        Told::Text(text, above, cut) => {
            let (lines, more) = lines(&text, words);
            let found = Arc::new(places(&lines, words));
            Seen::Text { lines: Arc::new(lines), above: above as usize, cut: cut || more, found }
        }
        Told::Image(image, _) if image.width == 0 || image.height == 0 => Seen::Nothing,
        Told::Image(Image { width, height, pixels, whole }, pages) => {
            let side = width.max(height);
            let picture = Picture::new(side, squared(pixels, width, height, side), None);
            Seen::Picture { picture, size: (width, height), whole, pages }
        }
    }
}

/// A picture in the middle of a square `side` wide with nothing around it.
pub(crate) fn squared(pixels: Vec<u8>, width: u32, height: u32, side: u32) -> Vec<u8> {
    if (width, height) == (side, side) {
        return pixels;
    }
    let (row, side) = (width as usize * 4, side as usize);
    let (left, top) = ((side - width as usize) / 2, (side - height as usize) / 2);
    let mut out = vec![0; side * side * 4];
    for (y, from) in pixels.chunks_exact(row).enumerate() {
        let at = ((top + y) * side + left) * 4;
        out[at..at + row].copy_from_slice(from);
    }
    out
}

/// Looks into what is wanted until the window is gone. Only the last one counts: whoever goes through a folder with the arrow
/// held down does not wait for what was passed.
pub(crate) fn run(orders: &Receiver<Wanted>, tell: &dyn Fn(Wanted, Seen)) {
    let mut helper: Option<Helper<Told>> = None;
    let mut next: Option<Wanted> = None;
    loop {
        let order = match next.take() {
            Some(order) => Ok(order),
            None if helper.is_some() => orders.recv_timeout(IDLE),
            None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let order = match order {
            Ok(order) => orders.try_iter().last().unwrap_or(order),
            Err(RecvTimeoutError::Timeout) => {
                helper = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut question = Vec::new();
        let most = (order.most.0.clamp(1, LARGEST), order.most.1.clamp(1, LARGEST));
        let _ = write(&mut question, most.0).and_then(|()| write(&mut question, most.1));
        let _ = write(&mut question, order.page);
        let words: Vec<&String> = order.words.iter().filter(|word| word.len() <= WORD).take(WORDS).collect();
        let _ = write(&mut question, words.len() as u32);
        for word in words {
            let _ = write(&mut question, word.len() as u32);
            question.extend(word.as_bytes());
        }
        let file = match archive::has(&order.path) {
            true => archive::take_out(&order.path, ARCHIVED).ok(),
            false => Some(order.path.clone()),
        };
        let Some(file) = file else {
            tell(order, Seen::Nothing);
            continue;
        };
        let _ = write_path(&mut question, &file);
        if helper.is_none() {
            helper = Helper::of_role(ROLE, hear).ok();
        }
        let Some(asked) = &mut helper else {
            tell(order, Seen::Nothing);
            continue;
        };
        let start = Instant::now();
        let mut told = asked.ask(&question).map(|()| None);
        while matches!(told, Ok(None)) && start.elapsed() < PATIENCE {
            next = orders.try_iter().last().or(next);
            if next.is_some() && start.elapsed() > OVERTAKEN {
                break;
            }
            told = asked.wait(LOOK);
        }
        match told {
            Ok(Some(told)) if next.is_none() => {
                let seen = seen(told, &order.words);
                tell(order, seen);
            }
            Ok(Some(_)) => {}
            // Whatever it does, nobody waits for it any more.
            _ => {
                helper = None;
                if next.is_none() {
                    tell(order, Seen::Nothing);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_everything_else_and_read_in_any_letters() {
        assert_eq!(text("zażółć 🍡\n".as_bytes()).as_deref(), Some("zażółć 🍡\n"));
        assert_eq!(text(b"\xEF\xBB\xBFa").as_deref(), Some("a"));
        assert_eq!(text(b"\xFF\xFEa\0|\x01").as_deref(), Some("aż"));
        assert_eq!(text(b"\xFE\xFF\0a").as_deref(), Some("a"));
        assert_eq!(text("ż".as_bytes().split_last().unwrap().1).as_deref(), Some(""), "cut in the middle of a letter");
        assert_eq!(text(b"caf\xE9 x").unwrap().chars().count(), 6, "from before Unicode");
        assert_eq!(text(b"").as_deref(), Some(""));
        assert!(text(b"MZ\x90\0\x03\0").is_none());
        assert!(text(&[7; 100]).is_none());
        assert!(text(b"\x1B[31mred\x1B[0m").is_some(), "colours for a terminal");
    }

    #[test]
    fn long_texts_are_cut_and_say_so() {
        let (all, cut) = lines("a\tb\r\n\r\nc\x07", &[]);
        assert_eq!((all, cut), (vec!["a    b".to_string(), String::new(), "c ".into()], false));
        let (all, cut) = lines(&"x\n".repeat(LINES + 1), &[]);
        assert_eq!((all.len(), cut), (LINES, true));
        assert_eq!(lines(&"ż".repeat(9000), &[]).0[0].chars().count(), LETTERS);
    }

    #[test]
    fn words_that_were_looked_for_are_marked_and_in_sight() {
        let words = ["żółw", "ab", "b c"].map(String::from);
        let far = format!("{}ŻÓŁW", "x".repeat(400));
        let (all, _) = lines(&format!("nothing\nAB Ab c\tżółw\n{far}"), &words);
        let marked: Vec<(usize, &str)> = places(&all, &words).into_iter().map(|(i, at)| (i, &all[i][at])).collect();
        // What lies in one another is one.
        assert_eq!(marked, [(1, "AB"), (1, "Ab c"), (1, "żółw"), (2, "ŻÓŁW")]);
        assert_eq!(all[2], format!("… {}ŻÓŁW", "x".repeat(NEAR)));
        assert!(places(&all, &[]).is_empty());
    }

    #[test]
    fn a_picture_lies_in_the_middle_of_a_square() {
        let row = |values: &[u8]| values.iter().flat_map(|v| [*v; 4]).collect::<Vec<u8>>();
        assert_eq!(squared(row(&[1, 2, 3]), 3, 1, 3), row(&[0, 0, 0, 1, 2, 3, 0, 0, 0]));
        assert_eq!(squared(row(&[1, 2, 3]), 1, 3, 3), row(&[0, 1, 0, 0, 2, 0, 0, 3, 0]));
    }

    #[test]
    fn answers_arrive_as_they_were_given() {
        let image = Image { width: 2, height: 1, pixels: vec![5; 8], whole: (20, 10) };
        for told in [
            Told::Nothing,
            Told::Online,
            Told::Text("zażółć\n".into(), 700, true),
            Told::Image(image.clone(), Some((3, 12))),
            Told::Image(image, None),
        ] {
            let mut bytes = Vec::new();
            say(&mut bytes, &told).unwrap();
            assert_eq!(hear(&mut &bytes[..]).unwrap(), told);
            assert!(hear(&mut &bytes[..bytes.len() - 1]).is_err());
        }
        assert!(hear(&mut &b"what is this?"[..]).is_err());
    }
}
