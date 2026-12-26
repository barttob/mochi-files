//! What a TAR file holds: a head of 512 bytes before each file, and before that sometimes others for what does not fit into it.
//! It is read from its start to its end, and nothing in it is trusted.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use super::inflate::broken;
use super::zip::{Name, Stamp};
use super::{Kept, Listed};

const BLOCK: usize = 512;
/// The longest name or list of numbers that is read.
const LONGEST: u64 = 1 << 20;

/// What the bytes that come next are.
enum Now {
    Head,
    /// About the file after it: of which kind, how long, and what there is of it.
    About(u8, u64, Vec<u8>),
    /// More about where the holes in a file are; then so many bytes of it.
    Holes(u64),
    /// Nothing to be looked at.
    Skip(u64),
    /// Behind the end.
    Over,
}

/// What was said about the next file before its head.
#[derive(Default)]
struct About {
    name: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    size: Option<u64>,
    modified: Option<i64>,
    holes: bool,
}

pub(super) struct Reader {
    now: Now,
    /// The part of a block that has come.
    block: Vec<u8>,
    at: u64,
    /// There have to be so many bytes in all.
    needs: u64,
    about: About,
    known: bool,
    /// Where files are, for those that are another name of one.
    files: HashMap<Vec<u8>, (u64, u64)>,
    out: Vec<Listed>,
}

/// The bytes before the first zero.
fn text(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len())]
}

/// A number in digits of 8, or, when it is too large for those, in bytes.
fn number(bytes: &[u8]) -> io::Result<i64> {
    if bytes[0] & 0x80 != 0 {
        let below = bytes[0] == 0xFF;
        let start = if below { -1i64 } else { i64::from(bytes[0] & 0x7F) };
        let more = |number: i64, byte: &u8| number.checked_mul(256).map(|number| number | i64::from(*byte));
        return bytes[1..].iter().try_fold(start, more).ok_or_else(broken);
    }
    let digits = std::str::from_utf8(text(bytes)).map_err(|_| broken())?.trim();
    if digits.is_empty() { Ok(0) } else { i64::from_str_radix(digits, 8).map_err(|_| broken()) }
}

fn whole(size: u64) -> u64 {
    size.next_multiple_of(BLOCK as u64)
}

fn name(bytes: &[u8]) -> Name {
    match std::str::from_utf8(bytes) {
        Ok(text) => Name::Text(text.into()),
        Err(_) => Name::Old(bytes.into()),
    }
}

impl Reader {
    pub fn new() -> Self {
        Self {
            now: Now::Head,
            block: Vec::with_capacity(BLOCK),
            at: 0,
            needs: 0,
            about: About::default(),
            known: false,
            files: HashMap::new(),
            out: Vec::new(),
        }
    }

    /// How many of the bytes that come next need not be read.
    pub fn may_skip(&self) -> u64 {
        if let Now::Skip(left) = self.now { left } else { 0 }
    }

    pub fn skip(&mut self, count: u64) {
        self.at += count;
        if let Now::Skip(left) = &mut self.now {
            *left -= count.min(*left);
            if *left == 0 {
                self.now = Now::Head;
            }
        }
    }

    pub fn is_over(&self) -> bool {
        matches!(self.now, Now::Over)
    }

    /// The next bytes, however many.
    pub fn read(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let skipped = match self.now {
                Now::Over => return Ok(()),
                Now::Skip(left) => left.min(bytes.len() as u64),
                _ => 0,
            };
            if skipped > 0 {
                self.skip(skipped);
                bytes = &bytes[skipped as usize..];
                continue;
            }
            let (some, rest) = bytes.split_at(bytes.len().min(BLOCK - self.block.len()));
            self.block.extend_from_slice(some);
            self.at += some.len() as u64;
            bytes = rest;
            if self.block.len() == BLOCK {
                let block = std::mem::take(&mut self.block);
                self.whole_block(&block)?;
                self.block = block;
                self.block.clear();
            }
        }
        Ok(())
    }

    fn whole_block(&mut self, block: &[u8]) -> io::Result<()> {
        match std::mem::replace(&mut self.now, Now::Head) {
            Now::About(kind, left, mut so_far) => {
                let some = left.min(BLOCK as u64);
                so_far.extend_from_slice(&block[..some as usize]);
                if left > some {
                    self.now = Now::About(kind, left - some, so_far);
                } else {
                    self.said(kind, &so_far)?;
                }
                Ok(())
            }
            Now::Holes(size) => {
                self.now = if block[504] != 0 { Now::Holes(size) } else { Now::Skip(size) };
                self.go_on();
                Ok(())
            }
            _ => self.head(block),
        }
    }

    /// Nothing to skip is the next head.
    fn go_on(&mut self) {
        if matches!(self.now, Now::Skip(0)) {
            self.now = Now::Head;
        }
    }

    /// What was said about the next file.
    fn said(&mut self, kind: u8, bytes: &[u8]) -> io::Result<()> {
        match kind {
            b'L' => self.about.name = Some(text(bytes).to_vec()),
            b'K' => self.about.link = Some(text(bytes).to_vec()),
            _ => {
                // Lines such as `21 path=a/long/name`, each with its own length first.
                let mut rest = bytes;
                while !rest.is_empty() {
                    let space = rest.iter().position(|byte| *byte == b' ').ok_or_else(broken)?;
                    let digits = std::str::from_utf8(&rest[..space]).ok().and_then(|digits| digits.parse().ok());
                    let length: usize = digits.filter(|length| *length > space + 1).ok_or_else(broken)?;
                    let line = rest.get(space + 1..length - 1).ok_or_else(broken)?;
                    rest = &rest[length..];
                    let is = line.iter().position(|byte| *byte == b'=').ok_or_else(broken)?;
                    let (key, value) = (&line[..is], &line[is + 1..]);
                    let digits = || std::str::from_utf8(value).map_err(|_| broken());
                    match key {
                        b"path" => self.about.name = Some(value.to_vec()),
                        b"linkpath" => self.about.link = Some(value.to_vec()),
                        b"size" => self.about.size = Some(digits()?.parse().map_err(|_| broken())?),
                        b"mtime" => {
                            let whole = digits()?.split('.').next().unwrap_or_default();
                            self.about.modified = Some(whole.parse().map_err(|_| broken())?);
                        }
                        _ => self.about.holes |= key.starts_with(b"GNU.sparse."),
                    }
                }
            }
        }
        Ok(())
    }

    fn head(&mut self, block: &[u8]) -> io::Result<()> {
        if block.iter().all(|byte| *byte == 0) {
            (self.now, self.known) = (Now::Over, true);
            return Ok(());
        }
        let sum: i64 =
            block.iter().enumerate().map(|(i, byte)| if (148..156).contains(&i) { 32 } else { i64::from(*byte) }).sum();
        if number(&block[148..156]).ok() != Some(sum) {
            return Err(if self.known { broken() } else { unknown() });
        }
        self.known = true;
        let kind = block[156];
        let size = u64::try_from(number(&block[124..136])?).map_err(|_| broken())?;
        if matches!(kind, b'L' | b'K' | b'x') {
            if size > LONGEST {
                return Err(broken());
            }
            self.needs = self.at + size;
            if size > 0 {
                self.now = Now::About(kind, size, Vec::new());
            }
            return Ok(());
        }
        let about = if kind == b'g' { About::default() } else { std::mem::take(&mut self.about) };
        // A link has no bytes, whatever it says.
        let size = if matches!(kind, b'1' | b'2' | b'5') { 0 } else { about.size.unwrap_or(size) };
        self.needs = self.at.checked_add(size).filter(|end| *end < u64::MAX / 2).ok_or_else(broken)?;
        self.now = if kind == b'S' && block[482] != 0 { Now::Holes(whole(size)) } else { Now::Skip(whole(size)) };
        self.go_on();
        if matches!(kind, b'g' | b'3' | b'4' | b'6') {
            // About all files, or a device, which Windows has none of.
            return Ok(());
        }
        let mut path = about.name.unwrap_or_else(|| {
            let (name, before) = (text(&block[..100]), text(&block[345..500]));
            // GNU has something else there.
            if &block[257..263] == b"ustar\0" && !before.is_empty() {
                [before, b"/", name].concat()
            } else {
                name.into()
            }
        });
        let link = about.link.unwrap_or_else(|| text(&block[157..257]).into());
        let folder = kind == b'5' || (matches!(kind, 0 | b'0') && path.ends_with(b"/"));
        let (mut kept, mut long) = (Kept::At(self.at), size);
        match kind {
            0 | b'0' | b'7' if !about.holes => _ = self.files.insert(path.clone(), (self.at, size)),
            b'5' => {}
            // Another name of a file before it.
            b'1' => match self.files.get(&link) {
                Some((at, size)) => (kept, long) = (Kept::At(*at), *size),
                None => kept = Kept::Odd,
            },
            // As in a ZIP file: what it leads to, as text.
            b'2' => {
                let to: Arc<str> = String::from_utf8_lossy(&link).into();
                (long, kept) = (to.len() as u64, Kept::Text(to));
            }
            _ => kept = Kept::Odd,
        }
        while path.starts_with(b"./") {
            path.drain(..2);
        }
        let stamp = Stamp::Known(about.modified.map_or_else(|| number(&block[136..148]), Ok)?);
        self.out.push(Listed { name: name(&path), folder, hidden: false, stamp, size: long, kept });
        Ok(())
    }

    /// Everything in it, once all of it has been read. The end itself may be missing, but not the bytes of a file.
    pub fn end(self) -> io::Result<Vec<Listed>> {
        match self.now {
            _ if !self.known => Err(unknown()),
            Now::Over => Ok(self.out),
            Now::Head if !self.block.is_empty() => Err(broken()),
            Now::About(..) | Now::Holes(_) => Err(broken()),
            _ if self.needs > self.at => Err(broken()),
            _ => Ok(self.out),
        }
    }
}

fn unknown() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "it is damaged, or not a TAR file")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A file as `tar` puts it in.
    pub fn add(out: &mut Vec<u8>, name: &str, kind: u8, link: &str, content: &[u8]) {
        let mut head = vec![0; BLOCK];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        head[136..147].copy_from_slice(format!("{:011o}", 1_700_000_000).as_bytes());
        head[156] = kind;
        head[157..157 + link.len()].copy_from_slice(link.as_bytes());
        head[257..263].copy_from_slice(b"ustar\0");
        finish(&mut head);
        out.extend(head);
        out.extend(content);
        out.resize(out.len().next_multiple_of(BLOCK), 0);
    }

    fn finish(head: &mut [u8]) {
        head[148..156].fill(b' ');
        let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
        head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    }

    fn list(bytes: &[u8], piece: usize) -> io::Result<Vec<Listed>> {
        let mut reader = Reader::new();
        bytes.chunks(piece).try_for_each(|bytes| reader.read(bytes))?;
        reader.end()
    }

    fn names(all: &[Listed]) -> Vec<&str> {
        all.iter().map(|one| if let Name::Text(name) = &one.name { name.as_str() } else { "?" }).collect()
    }

    fn sample() -> Vec<u8> {
        let mut tar = Vec::new();
        add(&mut tar, "./dir/", b'5', "", b"");
        add(&mut tar, "./dir/a.txt", b'0', "", b"hello");
        let long = format!("{}/ż.txt", "long".repeat(40));
        let line = format!(" path={long}\n");
        let record = format!("{}{line}", line.len() + 3);
        add(&mut tar, "PaxHeader", b'x', "", format!("{record}12 size=600\n19 mtime=12345.678\n").as_bytes());
        add(&mut tar, "short", b'0', "", &[7; 600]);
        add(&mut tar, "././@LongLink", b'L', "", format!("{}\0", "g".repeat(130)).as_bytes());
        add(&mut tar, "gggg", b'0', "", b"");
        add(&mut tar, "same.txt", b'1', "./dir/a.txt", b"");
        add(&mut tar, "link", b'2', "dir/a.txt", b"");
        add(&mut tar, "device", b'3', "", b"");
        tar
    }

    #[test]
    fn long_names_links_and_numbers_are_read_in_pieces_of_any_size() {
        let mut tar = sample();
        tar.extend([0; 1024]);
        tar.extend(b"what is behind the end does not matter");
        for piece in [1, 511, 700, 100_000] {
            let all = list(&tar, piece).unwrap();
            let long = format!("{}/ż.txt", "long".repeat(40));
            assert_eq!(names(&all), ["dir/", "dir/a.txt", &long, &"g".repeat(130), "same.txt", "link"]);
            assert!(all[0].folder && all[1..].iter().all(|one| !one.folder));
            assert_eq!((all[2].size, all[2].stamp), (600, Stamp::Known(12345)));
            assert_eq!((all[1].stamp, all[4].size), (Stamp::Known(1_700_000_000), 5));
            assert!(matches!((&all[1].kept, &all[4].kept), (Kept::At(a), Kept::At(b)) if a == b && *a == 1024));
            assert!(matches!(&all[5].kept, Kept::Text(to) if &**to == "dir/a.txt"));
        }
    }

    #[test]
    fn numbers_that_do_not_fit_are_in_bytes() {
        assert_eq!(number(&[0x80, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0]).unwrap(), 2 << 32);
        assert_eq!(number(&[0xFF; 12]).unwrap(), -1);
        assert_eq!(number(b"  644 \0").unwrap(), 0o644);
        assert!(number(&[0xBF; 12]).is_err() && number(b"9\0").is_err());
    }

    #[test]
    fn damaged_ones_give_an_error_or_a_shorter_list() {
        let tar = sample();
        for end in 0..tar.len() {
            // Between two files nobody can know that there were more.
            if let Ok(all) = list(&tar[..end], 512) {
                assert!(all.len() <= 6 && end > 0);
            }
        }
        for at in 0..tar.len() {
            let mut bytes = tar.clone();
            bytes[at] ^= 0xFF;
            let _ = list(&bytes, 4096);
        }
        assert!(list(b"", 1).unwrap_err().to_string().contains("not a TAR"));
        assert!(list(&[b'x'; 2000], 512).unwrap_err().to_string().contains("not a TAR"));
        assert!(list(&tar[..1024 + 3], 512).is_err(), "in the middle of a file");
    }
}
