//! Unpacking gzip (RFC 1952), in which TAR files mostly come. The sum at its end is checked.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};

use super::inflate::{broken, inflate};
use super::zip::{Part, sum};

const PIECE: usize = 256 << 10;
const MARK: [u8; 3] = [0x1F, 0x8B, 8];

/// A file of which some was read too far.
struct Back<R> {
    rest: Vec<u8>,
    at: usize,
    from: R,
}

impl<R: BufRead> Read for Back<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(into)?;
        self.consume(count);
        Ok(count)
    }
}

impl<R: BufRead> BufRead for Back<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.at < self.rest.len() { Ok(&self.rest[self.at..]) } else { self.from.fill_buf() }
    }

    fn consume(&mut self, count: usize) {
        if self.at < self.rest.len() { self.at += count } else { self.from.consume(count) }
    }
}

fn next<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => broken(),
        _ => error,
    })?;
    Ok(bytes)
}

/// Unpacks all of `file` and gives it to `tell` in pieces, an error of which ends it.
pub(super) fn unpack(file: &File, tell: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let part = Part { file, at: 0, left: file.metadata()?.len() };
    let mut from = Back { rest: Vec::new(), at: 0, from: BufReader::with_capacity(PIECE, part) };
    let mut first = true;
    // Several may stand one after another, as programs make them that pack with several threads.
    while !from.fill_buf()?.is_empty() {
        let head = next::<1>(&mut from)?;
        if !first && head != MARK[..1] {
            // Some fill up their files with something.
            return Ok(());
        }
        let head = [&head[..], &next::<9>(&mut from).map_err(|_| unknown())?].concat();
        if head[..3] != MARK {
            return Err(if first { unknown() } else { broken() });
        }
        first = false;
        let flags = head[3];
        if flags & 4 != 0 {
            let long = u16::from_le_bytes(next(&mut from)?);
            io::copy(&mut (&mut from).take(long.into()), &mut io::sink())?;
        }
        // Its name and a remark, which end with a zero.
        for flag in [8, 16] {
            while flags & flag != 0 && next::<1>(&mut from)? != [0] {}
        }
        if flags & 2 != 0 {
            next::<2>(&mut from)?;
        }
        let (mut size, mut added) = (0u32, 0);
        let rest = inflate(&mut from, false, &mut |bytes| {
            size = size.wrapping_add(bytes.len() as u32);
            added = sum(added, bytes);
            tell(bytes)
        })?;
        // What was not yet consumed of the last such rest comes after this one.
        let old = from.rest.split_off(from.at.min(from.rest.len()));
        (from.rest, from.at) = ([rest, old].concat(), 0);
        if (u32::from_le_bytes(next(&mut from)?), u32::from_le_bytes(next(&mut from)?)) != (added, size) {
            return Err(broken());
        }
    }
    if first { Err(unknown()) } else { Ok(()) }
}

fn unknown() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "it is damaged, or not a gzip file")
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::deflate::{END, Packer};
    use super::*;

    pub fn pack(raw: &[u8]) -> Vec<u8> {
        let head = [&MARK[..], &[8, 0, 0, 0, 0, 0, 3], b"name.tar\0"].concat();
        let ends = [sum(0, raw).to_le_bytes(), (raw.len() as u32).to_le_bytes()].concat();
        [&head[..], &Packer::new().part(raw, 0), &END, &ends].concat()
    }

    fn unpacked(bytes: &[u8]) -> io::Result<Vec<u8>> {
        let path = std::env::temp_dir().join(format!("mochi-files-gzip-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let mut out = Vec::new();
        let done = unpack(&File::open(&path).unwrap(), &mut |bytes| {
            out.extend_from_slice(bytes);
            Ok(())
        });
        std::fs::remove_file(path).unwrap();
        done.map(|()| out)
    }

    #[test]
    fn one_or_several_come_out_and_damaged_ones_do_not() {
        let (one, two) = (pack(b"mochi mochi mochi"), pack(b""));
        assert_eq!(unpacked(&one).unwrap(), b"mochi mochi mochi");
        let three = [&one[..], &two, &one, &[0; 40]].concat();
        assert_eq!(unpacked(&three).unwrap(), b"mochi mochi mochi".repeat(2));
        for end in 0..one.len() {
            assert!(unpacked(&one[..end]).is_err(), "{end}");
        }
        for at in one.len() - 8..one.len() {
            let mut bytes = one.clone();
            bytes[at] ^= 1;
            assert!(unpacked(&bytes).is_err(), "its sum");
        }
        assert!(unpacked(b"something else").unwrap_err().to_string().contains("not a gzip"));
    }
}
