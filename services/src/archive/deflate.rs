//! Packing with Deflate (RFC 1951), in parts that several threads can do at the same time. Each part is unpacked again and
//! compared before anybody gets it: a mistake in here must never cost a file.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::io;

use super::inflate::{FAR, LENGTHS, LONG, inflate};

/// How far back a repeated part can be, and how long it is at most.
pub(super) const BACK: usize = 32 << 10;
const LONGEST: usize = 258;
/// How many earlier places are looked at for the longest one.
const PLACES: usize = 48;
/// One this long is taken without a look whether the next byte begins a longer one.
const ENOUGH: usize = 32;
/// Three bytes from further away than this cost more than they save.
const NEAR: usize = 4096;
const HASH: u32 = 15;
/// So many signs have codes of their own.
const BLOCK: usize = 24 << 10;
/// What marks a repeated part among the signs: its length less 3, and how far back it is less 1.
const AGAIN: u32 = 1 << 31;
/// The last block of a file: nothing, and then the end.
pub(super) const END: [u8; 2] = [3, 0];

/// Bits as Deflate has them, the lowest of each byte first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    /// 32 at most.
    fn put(&mut self, bits: u32, count: u32) {
        self.held |= u64::from(bits) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    fn whole(&mut self) {
        if self.count > 0 {
            self.put(0, 8 - self.count);
        }
    }
}

/// Which bits stand for which number.
struct Codes {
    lengths: Vec<u8>,
    codes: Vec<u16>,
}

impl Codes {
    fn new(lengths: Vec<u8>) -> Self {
        let (mut next, mut code) = ([0u16; 17], 0u16);
        for (length, next) in (0u8..=15).zip(&mut next).skip(1) {
            *next = code;
            code = (code + lengths.iter().filter(|known| **known == length).count() as u16) << 1;
        }
        let give = |length: &u8| match usize::from(*length) {
            0 => 0,
            length => {
                let code = next[length];
                next[length] += 1;
                // Codes come with their highest bit first, unlike everything else.
                code.reverse_bits() >> (16 - length)
            }
        };
        let codes = lengths.iter().map(give).collect();
        Self { lengths, codes }
    }

    /// The shortest codes for numbers that occur so often, of `most` bits at most. There are at least two, since some
    /// programs cannot read fewer.
    fn of(counts: &[u32], most: usize) -> Self {
        let mut counts = counts.to_vec();
        for i in 0..2 {
            if counts.iter().filter(|count| **count > 0).count() < 2 && counts[i] == 0 {
                counts[i] = 1;
            }
        }
        let mut used: Vec<usize> = (0..counts.len()).filter(|number| counts[*number] > 0).collect();
        // Two that are the rarest become one, until there is one left.
        let mut above = vec![0usize; used.len()];
        let mut heap: BinaryHeap<_> =
            used.iter().enumerate().map(|(i, number)| Reverse((counts[*number], i))).collect();
        while let (Some(Reverse((a, i))), Some(Reverse((b, j)))) = (heap.pop(), heap.pop()) {
            (above[i], above[j]) = (above.len(), above.len());
            heap.push(Reverse((a + b, above.len())));
            above.push(0);
            if heap.len() == 1 {
                break;
            }
        }
        let mut deep = vec![0usize; above.len()];
        for i in (0..above.len() - 1).rev() {
            deep[i] = deep[above[i]] + 1;
        }
        let mut many = vec![0usize; most + 1];
        deep[..used.len()].iter().for_each(|deep| many[(*deep).min(most)] += 1);
        // Those that would be too long were cut off, which makes too many: others get longer until it fits.
        let mut all: usize = (1..=most).map(|length| many[length] << (most - length)).sum();
        while all > 1 << most {
            many[most] -= 1;
            if let Some(length) = (1..most).rev().find(|length| many[*length] > 0) {
                many[length] -= 1;
                many[length + 1] += 2;
            }
            all -= 1;
        }
        used.sort_by_key(|number| (Reverse(counts[*number]), *number));
        let mut lengths = vec![0; counts.len()];
        let by_length = (1..=most).flat_map(|length| std::iter::repeat_n(length as u8, many[length]));
        used.into_iter().zip(by_length).for_each(|(number, length)| lengths[number] = length);
        Self::new(lengths)
    }

    fn put(&self, bits: &mut Bits, number: usize) {
        bits.put(u32::from(self.codes[number]), u32::from(self.lengths[number]));
    }
}

/// The number for a length less 3, and that for a way back less 1.
fn long(length: usize) -> usize {
    match length {
        0..8 => length,
        255 => 28,
        _ => {
            let high = length.ilog2() as usize;
            4 * high - 4 + (length >> (high - 2) & 3)
        }
    }
}

fn far(back: usize) -> usize {
    match back {
        0..4 => back,
        _ => {
            let high = back.ilog2() as usize;
            2 * high + (back >> (high - 1) & 1)
        }
    }
}

/// The parts of a sign for something repeated: which numbers, and what comes after each in how many bits.
fn again(sign: u32) -> [(usize, u32, u32); 2] {
    let (length, back) = ((sign >> 16 & 0xFF) as usize, (sign & 0x7FFF) as usize);
    let (long, far) = (long(length), far(back));
    let ((least, more), (near, further)) = (LONG[long], FAR[far]);
    [(257 + long, (length + 3 - usize::from(least)) as u32, more.into()), (far, back as u32 + 1 - near, further.into())]
}

/// The lengths of codes, themselves put shorter: each with what comes after it in how many bits.
fn shorter(lengths: &[u8]) -> Vec<(usize, u32, u32)> {
    let (mut out, mut rest) = (Vec::new(), lengths);
    while let Some(first) = rest.first() {
        let same = rest.iter().take_while(|length| *length == first).count();
        let took = match (*first, same) {
            (0, 11..) => {
                out.push((18, same.min(138) as u32 - 11, 7));
                same.min(138)
            }
            (0, 3..) => {
                out.push((17, same as u32 - 3, 3));
                same
            }
            (_, 4..) => {
                out.extend([(usize::from(*first), 0, 0), (16, (same - 1).min(6) as u32 - 3, 2)]);
                1 + (same - 1).min(6)
            }
            _ => {
                out.push((usize::from(*first), 0, 0));
                1
            }
        };
        rest = &rest[took..];
    }
    out
}

pub(super) struct Packer {
    /// The last place where three bytes with this sum were, from 1, and the one before each.
    last: Vec<u32>,
    before: Vec<u32>,
    signs: Vec<u32>,
}

impl Packer {
    pub fn new() -> Self {
        Self { last: vec![0; 1 << HASH], before: vec![0; BACK], signs: Vec::with_capacity(BLOCK + LONGEST) }
    }

    /// Packs `bytes` from `from` on; what is before that has gone out already, and can be repeated. What comes out ends with
    /// a whole byte, and others or `END` have to follow.
    pub fn part(&mut self, bytes: &[u8], from: usize) -> Vec<u8> {
        let packed = self.pack(bytes, from);
        if is_right(&packed, bytes, from) { packed } else { stored(&bytes[from..]) }
    }

    fn pack(&mut self, bytes: &[u8], from: usize) -> Vec<u8> {
        self.last.fill(0);
        self.signs.clear();
        (0..from).for_each(|at| self.note(bytes, at));
        let mut bits = Bits::default();
        let (mut at, mut begun, mut alone) = (from, from, 0usize);
        while at < bytes.len() {
            let (mut length, mut back) = self.find(bytes, at, 2);
            self.note(bytes, at);
            if length > 2 {
                while length < ENOUGH && at + 1 < bytes.len() {
                    let (longer, there) = self.find(bytes, at + 1, length);
                    if longer <= length {
                        break;
                    }
                    self.signs.push(bytes[at].into());
                    at += 1;
                    self.note(bytes, at);
                    (length, back) = (longer, there);
                }
                self.signs.push(AGAIN | (length as u32 - 3) << 16 | (back as u32 - 1));
                (at + 1..at + length).for_each(|at| self.note(bytes, at));
                at += length;
                alone = 0;
            } else {
                // Where nothing comes again it is looked for less and less.
                let step = (1 + alone / 64).min(32).min(bytes.len() - at);
                self.signs.extend(bytes[at..at + step].iter().map(|byte| u32::from(*byte)));
                at += step;
                alone += step;
            }
            if self.signs.len() >= BLOCK {
                self.block(&mut bits, &bytes[begun..at]);
                begun = at;
            }
        }
        if begun < at {
            self.block(&mut bits, &bytes[begun..at]);
        }
        // An empty part ends with a whole byte.
        bits.put(0, 3);
        bits.whole();
        bits.out.extend([0, 0, 0xFF, 0xFF]);
        bits.out
    }

    fn slot(bytes: &[u8], at: usize) -> Option<usize> {
        let three = bytes.get(at..at + 3)?;
        let number = u32::from_le_bytes([three[0], three[1], three[2], 0]);
        Some((number.wrapping_mul(0x9E37_79B1) >> (32 - HASH)) as usize)
    }

    fn note(&mut self, bytes: &[u8], at: usize) {
        if let Some(slot) = Self::slot(bytes, at) {
            self.before[at % BACK] = self.last[slot];
            self.last[slot] = at as u32 + 1;
        }
    }

    /// The longest part from before that comes again at `at`, if it is longer than `least`: how long, and how far back.
    fn find(&self, bytes: &[u8], at: usize, least: usize) -> (usize, usize) {
        let none = (0, 0);
        let Some(slot) = Self::slot(bytes, at) else { return none };
        let here = &bytes[at..bytes.len().min(at + LONGEST)];
        let (mut best, mut back, mut there) = (least, 0, self.last[slot]);
        for _ in 0..PLACES {
            let Some(place) = (there as usize).checked_sub(1).filter(|place| at - place <= BACK) else { break };
            if best >= here.len() {
                break;
            }
            let old = &bytes[place..place + here.len()];
            if old[best] == here[best] {
                let length = same(old, here);
                if length > best && (length > 3 || at - place <= NEAR) {
                    (best, back) = (length, at - place);
                }
            }
            let next = self.before[place % BACK];
            if next >= there {
                break;
            }
            there = next;
        }
        if back == 0 { none } else { (best, back) }
    }

    /// Writes what `signs` stand for, which is `raw`, in the shortest of the three ways there are.
    fn block(&mut self, bits: &mut Bits, raw: &[u8]) {
        let (mut longs, mut fars) = ([0u32; 286], [0u32; 30]);
        longs[256] = 1;
        for sign in &self.signs {
            if sign & AGAIN == 0 {
                longs[*sign as usize] += 1;
            } else {
                let [(long, ..), (far, ..)] = again(*sign);
                longs[long] += 1;
                fars[far] += 1;
            }
        }
        let own = [Codes::of(&longs, 15), Codes::of(&fars, 15)];
        let count = |codes: &Codes, least: usize| {
            codes.lengths.iter().rposition(|length| *length > 0).map_or(least, |last| (last + 1).max(least))
        };
        let (long, far) = (count(&own[0], 257), count(&own[1], 1));
        let lengths = [&own[0].lengths[..long], &own[1].lengths[..far]].concat();
        let short = shorter(&lengths);
        let mut kinds = [0u32; 19];
        short.iter().for_each(|(number, ..)| kinds[*number] += 1);
        let codes = Codes::of(&kinds, 7);
        let kinds = LENGTHS.iter().rposition(|number| codes.lengths[*number] > 0).map_or(4, |last| (last + 1).max(4));

        let fixed = [Codes::new((0..288).map(fixed).collect()), Codes::new(vec![5; 30])];
        let size = |[long, far]: &[Codes; 2]| {
            let of = |counts: &[u32], codes: &Codes| -> u64 {
                counts.iter().zip(&codes.lengths).map(|(count, length)| u64::from(*count) * u64::from(*length)).sum()
            };
            of(&longs, long) + of(&fars, far)
        };
        let head = 14 + 3 * kinds as u64;
        let head = head + short.iter().map(|(n, _, more)| u64::from(codes.lengths[*n]) + u64::from(*more)).sum::<u64>();
        // What comes after the codes is the same for both, and only matters beside the third way.
        let more = self.signs.iter().filter(|sign| *sign & AGAIN != 0);
        let more: u64 = more.flat_map(|sign| again(*sign)).map(|(.., count)| u64::from(count)).sum();
        let (with_own, with_fixed) = (head + size(&own), size(&fixed));
        if with_own.min(with_fixed) + more >= 8 * (raw.len() as u64 + 5 * (raw.len() / 0xFFFF + 1) as u64) {
            stored_in(bits, raw);
            self.signs.clear();
            return;
        }
        let [longs, fars] = if with_own < with_fixed {
            bits.put(2 << 1, 3);
            bits.put(long as u32 - 257, 5);
            bits.put(far as u32 - 1, 5);
            bits.put(kinds as u32 - 4, 4);
            LENGTHS[..kinds].iter().for_each(|number| bits.put(codes.lengths[*number].into(), 3));
            for (number, after, count) in short {
                codes.put(bits, number);
                bits.put(after, count);
            }
            own
        } else {
            bits.put(1 << 1, 3);
            fixed
        };
        for sign in self.signs.drain(..) {
            if sign & AGAIN == 0 {
                longs.put(bits, sign as usize);
            } else {
                for ((number, after, count), codes) in again(sign).into_iter().zip([&longs, &fars]) {
                    codes.put(bits, number);
                    bits.put(after, count);
                }
            }
        }
        longs.put(bits, 256);
    }
}

/// How long the code of each number is that needs none brought along.
pub(super) fn fixed(number: usize) -> u8 {
    match number {
        0..144 => 8,
        144..256 => 9,
        256..280 => 7,
        _ => 8,
    }
}

/// How many bytes are the same at the start of both, which are of one length.
fn same(a: &[u8], b: &[u8]) -> usize {
    let mut length = 0;
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        let other = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if other != 0 {
            return length + other.trailing_zeros() as usize / 8;
        }
        length += 8;
    }
    length + a[length..].iter().zip(&b[length..]).take_while(|(a, b)| a == b).count()
}

fn stored_in(bits: &mut Bits, raw: &[u8]) {
    for raw in raw.chunks(0xFFFF) {
        bits.put(0, 3);
        bits.whole();
        let size = raw.len() as u16;
        bits.out.extend(size.to_le_bytes().into_iter().chain((!size).to_le_bytes()));
        bits.out.extend(raw);
    }
}

/// `raw` as it is, as a part.
fn stored(raw: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    stored_in(&mut bits, raw);
    bits.out
}

/// Whether `packed` gives `bytes` from `from` on, when what is before that is there.
fn is_right(packed: &[u8], bytes: &[u8], from: usize) -> bool {
    let whole = [&stored(&bytes[..from]), packed, &END].concat();
    let mut rest = bytes;
    let done = inflate(&mut &whole[..], false, &mut |out| {
        rest = rest.strip_prefix(out).ok_or(io::ErrorKind::InvalidData)?;
        Ok(())
    });
    done.is_ok() && rest.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that are different each time, and the same in each test.
    fn noise(count: usize, below: u32) -> Vec<u8> {
        let mut state = 7u32;
        let next = |_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 16) % below) as u8
        };
        (0..count).map(next).collect()
    }

    #[test]
    fn whatever_goes_in_comes_out_again_and_smaller() {
        let text = include_bytes!("deflate.rs").repeat(4);
        let mut long = b"far away".to_vec();
        long.extend(noise(BACK - 8, 256));
        long.extend(b"far away");
        let rare: Vec<u8> = (0..24u32).flat_map(|n| vec![n as u8; 1 << (n / 2).min(16)]).collect();
        let mut packer = Packer::new();
        for (raw, most) in [
            (vec![], 5),
            (b"a".to_vec(), 9),
            (b"ab".to_vec(), 10),
            (vec![0; 1_000_000], 1_100),
            (text.clone(), text.len() / 10),
            (noise(300_000, 256), 300_080),
            (noise(300_000, 4), 92_000),
            (long, BACK + 30),
            (rare, 2_000),
            ((0..=255).collect(), 270),
        ] {
            let packed = packer.pack(&raw, 0);
            assert!(is_right(&packed, &raw, 0), "{} bytes", raw.len());
            assert!(packed.len() <= most, "{} bytes in {}", raw.len(), packed.len());
        }
        // The second part of a file can repeat the first.
        let (twice, half) = (noise(20_000, 256).repeat(2), 20_000);
        let packed = packer.pack(&twice, half);
        assert!(is_right(&packed, &twice, half) && packed.len() < 400, "{}", packed.len());
    }

    #[test]
    fn a_part_that_is_wrong_is_noticed() {
        let raw = b"mochi mochi mochi mochi".repeat(9);
        let packed = Packer::new().pack(&raw, 0);
        assert!(!is_right(&packed, &raw[1..], 0) && !is_right(&packed, &raw[..raw.len() - 1], 0));
        assert!(!is_right(&packed[..packed.len() - 5], &raw, 0));
        assert!(is_right(&stored(&raw), &raw, 0));
    }

    #[test]
    fn codes_never_get_too_long() {
        // Each as often as the two before together, which makes the longest codes there are.
        let mut counts = vec![1u32, 1];
        while counts.len() < 40 {
            counts.push(counts[counts.len() - 1] + counts[counts.len() - 2]);
        }
        for most in [7, 15] {
            let codes = Codes::of(&counts, most);
            assert!(codes.lengths.iter().all(|length| (1..=most).contains(&usize::from(*length))));
            let room: u32 = codes.lengths.iter().map(|length| 1 << (most - usize::from(*length))).sum();
            assert_eq!(room, 1 << most);
        }
    }

    /// Run with `--release --ignored --nocapture` and a file in `MOCHI_MEASURE`.
    #[test]
    #[ignore = "measures"]
    fn measure_packing() {
        let raw = std::fs::read(std::env::var_os("MOCHI_MEASURE").unwrap()).unwrap();
        let start = std::time::Instant::now();
        let mut packer = Packer::new();
        let size: usize = raw.chunks(512 << 10).map(|raw| packer.part(raw, 0).len()).sum();
        println!("{} to {size} bytes in {:?}, by one thread", raw.len(), start.elapsed());
    }
}
