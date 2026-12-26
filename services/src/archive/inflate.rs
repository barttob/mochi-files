//! Unpacking what Deflate has packed (RFC 1951), and Deflate64, which Windows itself uses for files of 2 GB and more. What
//! comes out goes on in pieces, so a file of any size takes the same memory. Nothing in the packed bytes is trusted.

use std::io::{self, BufRead};

use super::deflate::fixed;

/// The longest code, bits, and those that are looked up in one step.
const LONGEST: usize = 15;
const FAST: u32 = 10;
/// How far back a repeated part can be, and how much is unpacked before it goes on.
const BACK: usize = 64 << 10;
const PIECE: usize = 256 << 10;
/// Zeros that are taken for what follows the end, since more bits are looked at than a code may have.
const BEYOND: u32 = 8;

/// The order in which the lengths of the codes for lengths come.
pub(super) const LENGTHS: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
/// How long a repeated part is at least, and the bits that say how much longer.
pub(super) const LONG: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
/// How far back it is at least, and the same. The last two are only in Deflate64.
pub(super) const FAR: [(u32, u8); 32] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
    (32769, 14),
    (49153, 14),
];

pub(super) fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "it is damaged")
}

/// The bits of the packed bytes, the lowest of each first.
struct Bits<'a, R> {
    from: &'a mut R,
    held: u64,
    count: u32,
    /// So many bytes of `held` are behind the end.
    beyond: u32,
}

impl<R: BufRead> Bits<'_, R> {
    /// Has at least 56 bits held.
    fn fill(&mut self) -> io::Result<()> {
        while self.count < 56 {
            let bytes = self.from.fill_buf()?;
            if let Some(eight) = bytes.first_chunk::<8>() {
                let whole = (63 - self.count) / 8;
                self.held |= u64::from_le_bytes(*eight) << self.count;
                self.count += whole * 8;
                // What does not fit whole comes again.
                self.held &= u64::MAX >> (64 - self.count);
                self.from.consume(whole as usize);
            } else if let Some(byte) = bytes.first() {
                self.held |= u64::from(*byte) << self.count;
                self.count += 8;
                self.from.consume(1);
            } else if self.beyond == BEYOND {
                return Err(broken());
            } else {
                self.beyond += 1;
                self.count += 8;
            }
        }
        Ok(())
    }

    /// The next bits, 16 at most, of which `fill` has held enough.
    fn take(&mut self, count: u32) -> u32 {
        let bits = self.held & ((1 << count) - 1);
        self.held >>= count;
        self.count -= count;
        bits as u32
    }

    /// Whether everything that was taken was there.
    fn check(&self) -> io::Result<()> {
        if self.count >= self.beyond * 8 { Ok(()) } else { Err(broken()) }
    }
}

/// Which bits stand for which number.
struct Codes {
    /// For the next bits the number and, in the lowest four, how many of them it takes; 0 for longer ones.
    fast: Vec<u16>,
    /// How many codes there are of each length, and their numbers by code.
    count: [u16; LONGEST + 1],
    numbers: Vec<u16>,
}

impl Codes {
    /// From how long the code of each number is, 0 for none.
    fn new(lengths: &[u8]) -> io::Result<Self> {
        let mut count = [0u16; LONGEST + 1];
        lengths.iter().for_each(|length| count[usize::from(*length)] += 1);
        count[0] = 0;
        let (mut left, mut starts, mut next) = (1i32, [0u16; LONGEST + 2], [0u16; LONGEST + 1]);
        let mut code = 0u16;
        for length in 1..=LONGEST {
            left = left * 2 - i32::from(count[length]);
            if left < 0 {
                return Err(broken());
            }
            starts[length + 1] = starts[length] + count[length];
            next[length] = code;
            code = (code + count[length]) << 1;
        }
        let mut numbers = vec![0; usize::from(starts[LONGEST + 1])];
        let mut fast = vec![0; 1 << FAST];
        for (number, length) in lengths.iter().enumerate().filter(|(_, length)| **length > 0) {
            let at = usize::from(*length);
            numbers[usize::from(starts[at])] = number as u16;
            starts[at] += 1;
            let code = next[at];
            next[at] += 1;
            if u32::from(*length) <= FAST {
                // Codes come with their highest bit first, unlike everything else.
                let first = usize::from(code.reverse_bits() >> (16 - at));
                for slot in fast.iter_mut().skip(first).step_by(1 << at) {
                    *slot = (number as u16) << 4 | u16::from(*length);
                }
            }
        }
        Ok(Self { fast, count, numbers })
    }

    /// The next number, for which at least 15 bits are held.
    fn next<R: BufRead>(&self, bits: &mut Bits<R>) -> io::Result<usize> {
        let found = self.fast[(bits.held & ((1 << FAST) - 1)) as usize];
        if found != 0 {
            bits.take(u32::from(found & 15));
            return Ok(usize::from(found >> 4));
        }
        let (mut code, mut first, mut at) = (0i32, 0i32, 0i32);
        for length in 1..=LONGEST {
            code |= ((bits.held >> (length - 1)) & 1) as i32;
            let count = i32::from(self.count[length]);
            if code - count < first {
                bits.take(length as u32);
                return Ok(usize::from(self.numbers[(at + code - first) as usize]));
            }
            (at, first) = (at + count, (first + count) << 1);
            code <<= 1;
        }
        Err(broken())
    }
}

/// What was unpacked last, for the parts that come again.
struct Out<'a> {
    bytes: Vec<u8>,
    /// So much of it has gone on.
    told: usize,
    tell: &'a mut dyn FnMut(&[u8]) -> io::Result<()>,
}

impl Out<'_> {
    /// Passes it on when there is enough, or `all`.
    fn on(&mut self, all: bool) -> io::Result<()> {
        if !all && self.bytes.len() < BACK + PIECE {
            return Ok(());
        }
        (self.tell)(&self.bytes[self.told..])?;
        let old = self.bytes.len().saturating_sub(BACK);
        self.bytes.drain(..old);
        self.told = self.bytes.len();
        Ok(())
    }

    fn again(&mut self, back: usize, long: usize) -> io::Result<()> {
        let from = self.bytes.len().checked_sub(back).ok_or_else(broken)?;
        if back >= long {
            self.bytes.extend_from_within(from..from + long);
        } else {
            // It repeats what it is writing.
            for i in from..from + long {
                self.bytes.push(self.bytes[i]);
            }
        }
        Ok(())
    }
}

/// Unpacks `from` to its end and gives it to `tell` in pieces, an error of which ends it. `wide` for Deflate64. Gives the bytes
/// behind the end that were read already.
pub(super) fn inflate<R: BufRead>(
    from: &mut R,
    wide: bool,
    tell: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Vec<u8>> {
    let mut bits = Bits { from, held: 0, count: 0, beyond: 0 };
    let mut out = Out { bytes: Vec::with_capacity(BACK + PIECE + (64 << 10)), told: 0, tell };
    loop {
        bits.fill()?;
        let last = bits.take(1) == 1;
        match bits.take(2) {
            0 => stored(&mut bits, &mut out)?,
            1 => {
                let lengths: Vec<u8> = (0..288).map(fixed).collect();
                block(&mut bits, &mut out, &Codes::new(&lengths)?, &Codes::new(&[5; 32])?, wide)?;
            }
            2 => {
                let (long, far) = codes(&mut bits)?;
                block(&mut bits, &mut out, &long, &far, wide)?;
            }
            _ => return Err(broken()),
        }
        bits.check()?;
        if last {
            out.on(true)?;
            bits.take(bits.count % 8);
            let rest = (bits.count / 8).saturating_sub(bits.beyond) as usize;
            return Ok(bits.held.to_le_bytes()[..rest].to_vec());
        }
    }
}

/// A part that is not packed.
fn stored<R: BufRead>(bits: &mut Bits<R>, out: &mut Out) -> io::Result<()> {
    bits.take(bits.count % 8);
    bits.fill()?;
    let (size, check) = (bits.take(16), bits.take(16));
    if size != !check & 0xFFFF {
        return Err(broken());
    }
    for _ in 0..size {
        if bits.count == 0 {
            bits.fill()?;
        }
        let byte = bits.take(8) as u8;
        out.bytes.push(byte);
    }
    out.on(false)
}

/// The codes that a part brings along, themselves packed.
fn codes<R: BufRead>(bits: &mut Bits<R>) -> io::Result<(Codes, Codes)> {
    let (long, far, count) = (bits.take(5) as usize + 257, bits.take(5) as usize + 1, bits.take(4) as usize + 4);
    let mut lengths = [0; 19];
    for at in &LENGTHS[..count] {
        bits.fill()?;
        lengths[*at] = bits.take(3) as u8;
    }
    let packed = Codes::new(&lengths)?;
    let mut lengths: Vec<u8> = Vec::with_capacity(long + far);
    while lengths.len() < long + far {
        bits.fill()?;
        let (length, times) = match packed.next(bits)? {
            16 => (*lengths.last().ok_or_else(broken)?, 3 + bits.take(2)),
            17 => (0, 3 + bits.take(3)),
            18 => (0, 11 + bits.take(7)),
            length => (length as u8, 1),
        };
        lengths.extend(std::iter::repeat_n(length, times as usize));
    }
    // Without a code for its end, a part would have none.
    if lengths.len() > long + far || lengths[256] == 0 {
        return Err(broken());
    }
    Ok((Codes::new(&lengths[..long])?, Codes::new(&lengths[long..])?))
}

fn block<R: BufRead>(bits: &mut Bits<R>, out: &mut Out, long: &Codes, far: &Codes, wide: bool) -> io::Result<()> {
    loop {
        bits.fill()?;
        let number = long.next(bits)?;
        match number {
            0..256 => out.bytes.push(number as u8),
            256 => return out.on(false),
            _ => {
                let (least, more) = match LONG.get(number - 257) {
                    Some(_) if wide && number == 285 => (3, 16),
                    Some((least, more)) => (usize::from(*least), u32::from(*more)),
                    None => return Err(broken()),
                };
                let length = least + bits.take(more) as usize;
                bits.fill()?;
                let number = far.next(bits)?;
                if number >= 30 && !wide {
                    return Err(broken());
                }
                let (least, more) = *FAR.get(number).ok_or_else(broken)?;
                let back = least + bits.take(u32::from(more));
                out.again(back as usize, length)?;
                out.on(false)?;
            }
        }
        if out.bytes.len() >= BACK + PIECE {
            out.on(false)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpacked(bytes: &[u8], wide: bool) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        inflate(&mut &bytes[..], wide, &mut |piece| {
            out.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(out)
    }

    /// "Mochi, mochi, mochi! " 20 times, with codes that everybody knows.
    const KNOWN: &[u8] = include_bytes!("known.bin");
    /// Numbers from 0 to 499, one after another, with codes of its own.
    const OWN: &[u8] = include_bytes!("own.bin");

    fn numbers() -> Vec<u8> {
        (0..500).map(|n| n.to_string()).collect::<Vec<_>>().join(" ").into_bytes()
    }

    #[test]
    fn every_kind_of_part_comes_out_as_it_went_in() {
        assert_eq!(unpacked(KNOWN, false).unwrap(), "Mochi, mochi, mochi! ".repeat(20).as_bytes());
        assert_eq!(unpacked(OWN, false).unwrap(), numbers());
        assert_eq!(unpacked(&[1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'], false).unwrap(), b"abc");
        assert_eq!(unpacked(&[3, 0], false).unwrap(), b"");
        // Deflate64 only differs where something is far away or very long.
        assert_eq!(unpacked(OWN, true).unwrap(), numbers());
    }

    #[test]
    fn whatever_is_damaged_ends_with_an_error_and_never_goes_on_for_ever() {
        for end in 0..OWN.len() {
            assert!(unpacked(&OWN[..end], false).is_err(), "cut off after {end}");
        }
        // A bit turned here and there: it may come out wrong, which the sum of the file tells, but it comes to an end.
        for bytes in [KNOWN, OWN] {
            for bit in (0..bytes.len() * 8).step_by(7) {
                let mut bytes = bytes.to_vec();
                bytes[bit / 8] ^= 1 << (bit % 8);
                let mut size = 0;
                for wide in [false, true] {
                    let _ = inflate(&mut &bytes[..], wide, &mut |piece| {
                        size += piece.len();
                        if size > 1 << 20 { Err(broken()) } else { Ok(()) }
                    });
                }
            }
        }
        // Something further back than there is.
        assert!(unpacked(&[3, 2, 0], false).is_err() && unpacked(&[7], false).is_err());
    }

    #[test]
    fn it_stops_when_nobody_wants_more() {
        let stopped = inflate(&mut &OWN[..], false, &mut |_| Err(io::ErrorKind::Interrupted.into()));
        assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
}
