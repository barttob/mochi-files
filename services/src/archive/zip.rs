//! What a ZIP file says it holds, and one file out of it. The list at its end counts, as for every other program: what stands
//! before each file is only looked at for its length. Nothing in it is trusted: every number is checked against the file.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::fs::FileExt;

use super::inflate::{broken, inflate};

/// The marks before the end, the list's entries, a file, and the same end for large archives.
const END: u32 = 0x0605_4B50;
const LISTED: u32 = 0x0201_4B50;
const LOCAL: u32 = 0x0403_4B50;
const WIDE_END: u32 = 0x0606_4B50;
const WIDE_AT: u32 = 0x0706_4B50;
/// The end without its remark, which has 65,535 bytes at most; the pointer to the wide end, and that itself.
const END_SIZE: usize = 22;
const REMARK: usize = 0xFFFF;
const WIDE_AT_SIZE: usize = 20;
const WIDE_SIZE: usize = 56;
/// An entry of the list without its names, and what stands before a file.
const LISTED_SIZE: usize = 46;
const LOCAL_SIZE: usize = 30;
/// A longer list is nothing anybody could look through, and it is read whole.
const LONGEST_LIST: u64 = 1 << 30;
const PIECE: usize = 256 << 10;

/// When a file was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stamp {
    /// Seconds since 1970-01-01 UTC.
    Known(i64),
    /// By a clock somewhere: year, month, day, hours, minutes and seconds.
    Clock([u16; 6]),
}

/// How the bytes of a name are to be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Text(String),
    /// From before Unicode.
    Old(Vec<u8>),
}

/// An entry of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Listed {
    pub name: Name,
    pub folder: bool,
    pub hidden: bool,
    pub stamp: Stamp,
    pub packed: Packed,
}

/// Where a file is in the archive, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Packed {
    pub size: u64,
    bytes: u64,
    at: u64,
    sum: u32,
    way: u16,
    locked: bool,
}

/// Reads two, four or eight bytes at `at`; zeros behind the end.
fn number<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).copied().unwrap_or([0; N])
}

fn two(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(number(bytes, at))
}

fn four(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(number(bytes, at))
}

fn eight(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(number(bytes, at))
}

/// `size` bytes of `file` at `at`, which have to be there.
fn piece(file: &File, at: u64, size: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; size];
    let mut part = Part { file, at, left: size as u64 };
    part.read_exact(&mut bytes).map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => broken(),
        _ => error,
    })?;
    Ok(bytes)
}

/// Some of a file, whoever else reads it.
struct Part<'a> {
    file: &'a File,
    at: u64,
    left: u64,
}

impl Read for Part<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let most = self.left.min(into.len() as u64) as usize;
        let count = self.file.seek_read(&mut into[..most], self.at)?;
        self.at += count as u64;
        self.left -= count as u64;
        Ok(count)
    }
}

/// Everything that the archive lists.
pub(super) fn list(file: &File) -> io::Result<Vec<Listed>> {
    let size = file.metadata()?.len();
    let tail = size.min((END_SIZE + REMARK + WIDE_AT_SIZE) as u64) as usize;
    let from = size - tail as u64;
    let tail = piece(file, from, tail)?;
    // The last one whose remark fits: a remark may have the same bytes in it.
    let ends = |at: &usize| four(&tail, *at) == END && at + END_SIZE + usize::from(two(&tail, at + 20)) <= tail.len();
    let end = (0..=tail.len().checked_sub(END_SIZE).ok_or_else(unknown)?).rev().find(ends).ok_or_else(unknown)?;
    let mut parts = u32::from(two(&tail, end + 4));
    let mut list = (u64::from(four(&tail, end + 12)), u64::from(four(&tail, end + 16)));
    let mut end_at = from + end as u64;
    if let Some(at) = end.checked_sub(WIDE_AT_SIZE).filter(|at| four(&tail, *at) == WIDE_AT) {
        // Before it, or where it says: something may have been put in front of the archive since.
        let near = (from + at as u64).checked_sub(WIDE_SIZE as u64);
        for place in near.into_iter().chain([eight(&tail, at + 8)]) {
            let Ok(wide) = piece(file, place, WIDE_SIZE) else { continue };
            if four(&wide, 0) == WIDE_END {
                (parts, list, end_at) = (four(&wide, 16), (eight(&wide, 40), eight(&wide, 48)), place);
                break;
            }
        }
    }
    if parts != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "it is one part of several"));
    }
    let (long, said) = list;
    if long > LONGEST_LIST {
        return Err(broken());
    }
    let at = end_at.checked_sub(long).ok_or_else(broken)?;
    // What stands before the archive, as in one that unpacks itself: nothing in it knows of that.
    let before = at.checked_sub(said).ok_or_else(broken)?;
    let bytes = piece(file, at, long as usize)?;
    let mut rest = &bytes[..];
    let mut out = Vec::new();
    while four(rest, 0) == LISTED && rest.len() >= LISTED_SIZE {
        let sizes = [28, 30, 32].map(|at| usize::from(two(rest, at)));
        let all = LISTED_SIZE + sizes.iter().sum::<usize>();
        let entry = rest.get(..all).ok_or_else(broken)?;
        out.push(listed(entry, sizes, before)?);
        rest = &rest[all..];
    }
    // An empty one is as good as any, but a list that begins with something else is none.
    if out.is_empty() && !rest.is_empty() { Err(broken()) } else { Ok(out) }
}

fn unknown() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "it is damaged, or not a ZIP file")
}

fn listed(entry: &[u8], [name, extra, _]: [usize; 3], before: u64) -> io::Result<Listed> {
    let flags = two(entry, 8);
    let name = &entry[LISTED_SIZE..LISTED_SIZE + name];
    let mut extra = &entry[LISTED_SIZE + name.len()..][..extra];
    let (mut bytes, mut size) = (u64::from(four(entry, 20)), u64::from(four(entry, 24)));
    let mut at = u64::from(four(entry, 42));
    let (time, date) = (two(entry, 12), two(entry, 14));
    let mut stamp = Stamp::Clock([
        1980 + (date >> 9),
        (date >> 5 & 15).clamp(1, 12),
        (date & 31).max(1),
        (time >> 11).min(23),
        (time >> 5 & 63).min(59),
        (time & 31).min(29) * 2,
    ]);
    let mut text = None;
    while extra.len() >= 4 {
        let (kind, long) = (two(extra, 0), usize::from(two(extra, 2)));
        // Some programs leave rubbish at its end.
        let Some(what) = extra.get(4..4 + long) else { break };
        match kind {
            // Those that did not fit into four bytes, one after another.
            1 => {
                let mut next = 0;
                for (number, full) in
                    [(&mut size, four(entry, 24)), (&mut bytes, four(entry, 20)), (&mut at, four(entry, 42))]
                {
                    if full == u32::MAX && what.len() >= next + 8 {
                        *number = eight(what, next);
                        next += 8;
                    }
                }
            }
            0x5455 if what.first().is_some_and(|which| which & 1 != 0) && what.len() >= 5 => {
                stamp = Stamp::Known(i64::from(four(what, 1) as i32));
            }
            // NTFS' own, exact to 100 nanoseconds.
            0x000A if two(what, 4) == 1 && what.len() >= 16 => {
                stamp = Stamp::Known(crate::read::seconds(eight(what, 8)));
            }
            // The name in Unicode, as long as it is that of this one.
            0x7075 if what.len() > 5 && four(what, 1) == sum(0, name) => {
                text = std::str::from_utf8(&what[5..]).ok().map(String::from);
            }
            _ => {}
        }
        extra = &extra[4 + long..];
    }
    let name = match (text, std::str::from_utf8(name)) {
        (Some(text), _) => Name::Text(text),
        // Many write UTF-8 and do not say so; hardly anything else looks like it.
        (None, Ok(text)) => Name::Text(text.into()),
        (None, Err(_)) if flags & 0x800 != 0 => Name::Text(String::from_utf8_lossy(name).into_owned()),
        (None, Err(_)) => Name::Old(name.into()),
    };
    let ends = |end: &[char]| match &name {
        Name::Text(name) => name.ends_with(end),
        Name::Old(name) => name.last().is_some_and(|last| end.contains(&char::from(*last))),
    };
    // Marks of files as Windows has them, when it was made there.
    let marks = if matches!(entry[5], 0 | 10 | 11 | 14) { four(entry, 38) } else { 0 };
    let folder = ends(&['/', '\\']) || marks & 0x10 != 0;
    let at = at.checked_add(before).ok_or_else(broken)?;
    let packed = Packed { size, bytes, at, sum: four(entry, 16), way: two(entry, 10), locked: flags & 1 != 0 };
    Ok(Listed { folder, hidden: marks & 2 != 0, stamp, packed, name })
}

/// Unpacks one file and gives it to `tell` in pieces. An error, too, when it is not what the archive says.
pub(super) fn unpack(file: &File, one: Packed, tell: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let not = |words: String| Err(io::Error::new(io::ErrorKind::Unsupported, words));
    if one.locked || one.way == 99 {
        return not("it is locked with a password".into());
    }
    if !matches!(one.way, 0 | 8 | 9) {
        return not(format!("it is packed in a way that Mochi Files does not know (number {})", one.way));
    }
    let head = piece(file, one.at, LOCAL_SIZE)?;
    if four(&head, 0) != LOCAL {
        return Err(broken());
    }
    let at = one.at + LOCAL_SIZE as u64 + u64::from(two(&head, 26)) + u64::from(two(&head, 28));
    let mut from = BufReader::with_capacity(PIECE.min(one.bytes as usize + 1), Part { file, at, left: one.bytes });
    let (mut size, mut added) = (0, 0);
    let mut check = |bytes: &[u8]| {
        size += bytes.len() as u64;
        // Before it is written: a small file can hold more than any drive.
        if size > one.size {
            return Err(broken());
        }
        added = sum(added, bytes);
        tell(bytes)
    };
    if one.way == 0 {
        loop {
            let bytes = from.fill_buf()?;
            if bytes.is_empty() {
                break;
            }
            check(bytes)?;
            let count = bytes.len();
            from.consume(count);
        }
    } else {
        inflate(&mut from, one.way == 9, &mut check)?;
    }
    if (size, added) == (one.size, one.sum) { Ok(()) } else { Err(broken()) }
}

/// For the sum of eight bytes at a time.
const SUMS: [[u32; 256]; 8] = {
    let mut sums = [[0; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let (mut sum, mut bit) = (i as u32, 0);
        while bit < 8 {
            sum = if sum & 1 == 0 { sum >> 1 } else { sum >> 1 ^ 0xEDB8_8320 };
            bit += 1;
        }
        sums[0][i] = sum;
        i += 1;
    }
    let mut step = 1;
    while step < 8 {
        i = 0;
        while i < 256 {
            let before = sums[step - 1][i];
            sums[step][i] = before >> 8 ^ sums[0][(before & 255) as usize];
            i += 1;
        }
        step += 1;
    }
    sums
};

/// The CRC-32 of what came `before` and `bytes`.
pub(super) fn sum(before: u32, bytes: &[u8]) -> u32 {
    let mut sum = !before;
    let (whole, rest) = bytes.as_chunks::<8>();
    for eight in whole {
        let eight = (u64::from_le_bytes(*eight) ^ u64::from(sum)).to_le_bytes();
        sum = eight.iter().zip(SUMS.iter().rev()).fold(0, |all, (byte, sums)| all ^ sums[usize::from(*byte)]);
    }
    for byte in rest {
        sum = sum >> 8 ^ SUMS[0][usize::from(sum as u8 ^ byte)];
    }
    !sum
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A ZIP file made by hand, as other programs make them.
    #[derive(Default)]
    pub struct Maker {
        pub bytes: Vec<u8>,
        list: Vec<u8>,
        count: u16,
    }

    /// What is to be unusual about a file.
    #[derive(Clone, Default)]
    pub struct Odd {
        pub flags: u16,
        pub way: u16,
        pub packed: Option<Vec<u8>>,
        pub size: Option<u32>,
        pub sum: Option<u32>,
        pub marks: u32,
        pub extra: Vec<u8>,
    }

    impl Maker {
        pub fn add(&mut self, name: &[u8], content: &[u8], odd: Odd) -> &mut Self {
            let packed = odd.packed.as_deref().unwrap_or(content);
            let size = odd.size.unwrap_or(content.len() as u32);
            let at = self.bytes.len() as u32;
            let sum = odd.sum.unwrap_or(sum(0, content));
            // 2026-05-17 12:30:10.
            let (time, date) = (12 << 11 | 30 << 5 | 5u16, 46 << 9 | 5 << 5 | 17u16);
            let shared = [
                &odd.flags.to_le_bytes()[..],
                &odd.way.to_le_bytes(),
                &time.to_le_bytes(),
                &date.to_le_bytes(),
                &sum.to_le_bytes(),
                &(packed.len() as u32).to_le_bytes(),
                &size.to_le_bytes(),
                &(name.len() as u16).to_le_bytes(),
            ]
            .concat();
            self.bytes.extend([&LOCAL.to_le_bytes()[..], &[20, 0], &shared, &[3, 0], name, b"???", packed].concat());
            let long = (odd.extra.len() as u16).to_le_bytes();
            let head = [&LISTED.to_le_bytes()[..], &[20, 0, 20, 0], &shared, &long, &[0; 6]].concat();
            let tail = [&odd.marks.to_le_bytes()[..], &at.to_le_bytes(), name, &odd.extra].concat();
            self.list.extend(head.into_iter().chain(tail));
            self.count += 1;
            self
        }

        pub fn end(&self, remark: &[u8]) -> Vec<u8> {
            let (count, at) = (self.count.to_le_bytes(), self.bytes.len() as u32);
            let long = (self.list.len() as u32).to_le_bytes();
            let end = [&END.to_le_bytes()[..], &[0; 4], &count, &count, &long, &at.to_le_bytes()].concat();
            [&self.bytes[..], &self.list, &end, &(remark.len() as u16).to_le_bytes(), remark].concat()
        }
    }

    /// Reads `bytes` from a file, since that is what it does.
    fn with<T>(name: &str, bytes: &[u8], look: impl FnOnce(&File) -> T) -> T {
        let path = std::env::temp_dir().join(format!("mochi-files-zip-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let out = look(&File::open(&path).unwrap());
        std::fs::remove_file(path).unwrap();
        out
    }

    fn content(file: &File, one: Packed) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        unpack(file, one, &mut |bytes| {
            out.extend_from_slice(bytes);
            Ok(())
        })?;
        Ok(out)
    }

    #[test]
    fn the_sum_is_the_one_that_everybody_has() {
        assert_eq!(sum(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(sum(sum(0, b"1234567890123"), b"456"), sum(0, b"1234567890123456"));
    }

    #[test]
    fn names_dates_and_contents_are_read_wherever_the_archive_begins() {
        let mut zip = Maker::default();
        let known = [&0x5455u16.to_le_bytes()[..], &5u16.to_le_bytes(), &[1], &1_800_000_000u32.to_le_bytes()].concat();
        zip.add("Żółć 🍡.txt".as_bytes(), b"hello", Odd::default())
            .add(b"caf\x82.txt", b"", Odd { extra: known, ..Odd::default() })
            .add(b"dir/", b"", Odd { marks: 0x12, ..Odd::default() })
            .add(
                b"many",
                &b"Mochi, mochi, mochi! ".repeat(20),
                Odd { way: 8, packed: Some(include_bytes!("known.bin").to_vec()), ..Odd::default() },
            );
        // A remark that looks like an end, and a program in front of it all.
        let remark = [&b"PK\x05\x06"[..], &[7; 30]].concat();
        let whole = [&b"MZ this unpacks itself"[..], &zip.end(&remark)].concat();
        with("names", &whole, |file| {
            let all = list(file).unwrap();
            assert_eq!(all[0].name, Name::Text("Żółć 🍡.txt".into()));
            assert_eq!(all[0].stamp, Stamp::Clock([2026, 5, 17, 12, 30, 10]));
            assert_eq!(all[1].name, Name::Old(b"caf\x82.txt".to_vec()));
            assert_eq!(all[1].stamp, Stamp::Known(1_800_000_000));
            assert!(all[2].folder && all[2].hidden && !all[0].folder && !all[0].hidden);
            assert_eq!(content(file, all[0].packed).unwrap(), b"hello");
            assert_eq!(content(file, all[1].packed).unwrap(), b"");
            assert_eq!(content(file, all[3].packed).unwrap(), b"Mochi, mochi, mochi! ".repeat(20));
        });
    }

    #[test]
    fn what_is_not_as_it_says_is_not_unpacked() {
        let known = include_bytes!("known.bin").to_vec();
        let mut zip = Maker::default();
        zip.add(b"locked", b"x", Odd { flags: 1, ..Odd::default() })
            .add(b"other", b"x", Odd { way: 14, ..Odd::default() })
            .add(b"sum", b"x", Odd { sum: Some(1), ..Odd::default() })
            .add(b"more", b"", Odd { way: 8, packed: Some(known.clone()), size: Some(10), ..Odd::default() })
            .add(b"less", b"", Odd { way: 8, packed: Some(known), size: Some(9999), ..Odd::default() });
        with("wrong", &zip.end(b""), |file| {
            let all = list(file).unwrap();
            let why = |i: usize| content(file, all[i].packed).unwrap_err();
            assert!(why(0).to_string().contains("password") && why(1).to_string().contains("number 14"));
            assert!((2..5).all(|i| why(i).kind() == io::ErrorKind::InvalidData));
        });
    }

    #[test]
    fn a_damaged_list_gives_an_error_or_a_shorter_list() {
        let mut zip = Maker::default();
        let wide = [&1u16.to_le_bytes()[..], &24u16.to_le_bytes(), &[255; 24]].concat();
        zip.add(b"a", b"one", Odd::default()).add(b"b/c", b"two", Odd { extra: wide, ..Odd::default() });
        let whole = zip.end(b"remark");
        for end in 0..whole.len() - 6 {
            with("cut", &whole[..end], |file| assert!(list(file).is_err(), "cut off after {end}"));
        }
        for at in 0..whole.len() {
            let mut bytes = whole.clone();
            bytes[at] ^= 0xFF;
            with("turned", &bytes, |file| {
                for one in list(file).unwrap_or_default() {
                    let _ = content(file, one.packed);
                }
            });
        }
        with("empty", &Maker::default().end(b""), |file| assert_eq!(list(file).unwrap(), []));
        with("none", b"", |file| assert!(list(file).unwrap_err().to_string().contains("not a ZIP")));
    }

    #[test]
    fn large_archives_have_their_numbers_elsewhere() {
        let mut zip = Maker::default();
        // The size, the packed size and the place, all in eight bytes.
        let numbers = [3u64, 3, 0].map(u64::to_le_bytes).concat();
        let wide = [&1u16.to_le_bytes()[..], &24u16.to_le_bytes(), &numbers].concat();
        zip.add(b"a", b"one", Odd { extra: wide, ..Odd::default() });
        for at in [20, 24, 42] {
            zip.list[at..at + 4].fill(0xFF);
        }
        let (at, long) = (zip.bytes.len() as u64, zip.list.len() as u64);
        let mut end = [&WIDE_END.to_le_bytes()[..], &44u64.to_le_bytes(), &[45, 0, 45, 0], &[0; 8]].concat();
        end.extend([1, 1, long, at].map(u64::to_le_bytes).concat());
        end.extend([&WIDE_AT.to_le_bytes()[..], &[0; 4], &(at + long).to_le_bytes(), &[1, 0, 0, 0]].concat());
        end.extend([&END.to_le_bytes()[..], &[0; 4], &[0xFF; 12], &[0; 2]].concat());
        let whole = [&zip.bytes[..], &zip.list, &end].concat();
        with("wide", &whole, |file| {
            let all = list(file).unwrap();
            assert_eq!(content(file, all[0].packed).unwrap(), b"one");
        });
    }
}
