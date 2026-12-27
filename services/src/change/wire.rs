//! Jobs and what came of them as bytes, between the window and its helper with an administrator's rights.
//!
//! Both are always the same program, so there are no versions. What does not fit is an error, never a guess.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use files_core::entry::Entry;
use files_windows::change::Id;

use super::bring::{Answer, Clash, Pair, Replace, Reply};
use super::many::Named;
use super::merge::Emptied;
use super::pack::Packed;
use super::{Brought, Done, Job, Kept, Stamp, Step, Told, Turn};
use crate::pipe;

/// The longest list, and the longest text in bytes: more is nothing of ours.
const MOST: u32 = 10_000_000;

pub(super) trait Wire: Sized {
    fn put(&self, out: &mut dyn Write) -> io::Result<()>;
    fn take(from: &mut dyn Read) -> io::Result<Self>;
}

fn wrong() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl Wire for u32 {
    fn put(&self, mut out: &mut dyn Write) -> io::Result<()> {
        pipe::write(&mut out, *self)
    }

    fn take(mut from: &mut dyn Read) -> io::Result<Self> {
        pipe::read(&mut from)
    }
}

impl Wire for u64 {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        out.write_all(&self.to_le_bytes())
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        let mut number = [0; 8];
        from.read_exact(&mut number)?;
        Ok(Self::from_le_bytes(number))
    }
}

impl Wire for i64 {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        (*self as u64).put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        u64::take(from).map(|number| number as i64)
    }
}

impl Wire for bool {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        u32::from(*self).put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        match u32::take(from)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(wrong()),
        }
    }
}

impl Wire for usize {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        (*self as u64).put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        Self::try_from(u64::take(from)?).map_err(|_| wrong())
    }
}

impl Wire for String {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        (self.len() as u32).put(out)?;
        out.write_all(self.as_bytes())
    }

    fn take(mut from: &mut dyn Read) -> io::Result<Self> {
        let length = pipe::read_upto(&mut from, MOST)?;
        let mut text = vec![0; length as usize];
        from.read_exact(&mut text)?;
        Self::from_utf8(text).map_err(|_| wrong())
    }
}

impl Wire for PathBuf {
    fn put(&self, mut out: &mut dyn Write) -> io::Result<()> {
        pipe::write_path(&mut out, self)
    }

    fn take(mut from: &mut dyn Read) -> io::Result<Self> {
        pipe::read_path(&mut from)
    }
}

impl Wire for Id {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        self.parts().put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        Wire::take(from).map(Self::from_parts)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        self.is_some().put(out)?;
        self.as_ref().map_or(Ok(()), |one| one.put(out))
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        bool::take(from)?.then(|| T::take(from)).transpose()
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        (self.len() as u32).put(out)?;
        self.iter().try_for_each(|one| one.put(out))
    }

    fn take(mut from: &mut dyn Read) -> io::Result<Self> {
        // It grows as they come, whatever length was said.
        (0..pipe::read_upto(&mut from, MOST)?).map(|_| T::take(from)).collect()
    }
}

impl<T: Wire> Wire for Box<T> {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        T::put(self, out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        T::take(from).map(Self::new)
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        self.0.put(out)?;
        self.1.put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        Ok((A::take(from)?, B::take(from)?))
    }
}

impl Wire for Entry {
    fn put(&self, out: &mut dyn Write) -> io::Result<()> {
        PathBuf::from(self.file_name()).put(out)?;
        (self.folder, self.size).put(out)?;
        (self.modified as u64, self.hidden).put(out)?;
        (self.own_icon, self.pictured).put(out)
    }

    fn take(from: &mut dyn Read) -> io::Result<Self> {
        // The way to it, for one in a folder below.
        let way = PathBuf::take(from)?;
        let name = way.file_name().unwrap_or(way.as_os_str()).to_os_string();
        let (folder, size) = Wire::take(from)?;
        let (modified, hidden): (u64, bool) = Wire::take(from)?;
        let (own_icon, pictured) = Wire::take(from)?;
        let mut entry = Self::new(name, folder, size, modified as i64, hidden);
        entry.own_icon = own_icon;
        entry.pictured = pictured;
        let below = way.parent().filter(|below| !below.as_os_str().is_empty());
        Ok(if let Some(below) = below { entry.below(below) } else { entry })
    }
}

/// The parts of a structure, one after another.
macro_rules! parts {
    ($($type:ident { $($part:ident),* })*) => { $(
        impl Wire for $type {
            fn put(&self, out: &mut dyn Write) -> io::Result<()> {
                $(self.$part.put(out)?;)*
                Ok(())
            }

            fn take(from: &mut dyn Read) -> io::Result<Self> {
                Ok(Self { $($part: Wire::take(from)?),* })
            }
        }
    )* };
}

/// A number for which one it is, then its parts.
macro_rules! kinds {
    ($($type:ident { $($number:literal $kind:ident $(($only:ident))? $({ $($part:ident),* })?),* })*) => { $(
        impl Wire for $type {
            fn put(&self, out: &mut dyn Write) -> io::Result<()> {
                match self {
                    $(Self::$kind $(($only))? $({ $($part),* })? => {
                        u32::put(&$number, out)?;
                        $($only.put(out)?;)?
                        $($($part.put(out)?;)*)?
                    })*
                }
                Ok(())
            }

            fn take(from: &mut dyn Read) -> io::Result<Self> {
                Ok(match u32::take(from)? {
                    $($number => {
                        $(let $only = Wire::take(from)?;)?
                        $($(let $part = Wire::take(from)?;)*)?
                        Self::$kind $(($only))? $({ $($part),* })?
                    })*
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                })
            }
        }
    )* };
}
pub(super) use kinds;

parts! {
    Step { hundredths, speed }
    Clash { here, comes, moves, others, replace, merge }
    Reply { answer, all }
    Brought { from, to, entry }
    Kept { path, kept, id }
    Named { from, to, id }
    Pair { from, to, id, replaced }
    Emptied { kept, folders, aside }
    Packed { paths, to, id }
    Stamp { path, size, modified }
}

kinds! {
    Replace { 0 ToBin, 1 ForGood, 2 Never }
    Answer { 0 KeepBoth, 1 Replace, 2 Skip, 3 Merge }
    Turn { 0 Now, 1 Later, 2 Stopped }
    Job {
        0 NewFolder(folder),
        1 NewFile(folder),
        2 Rename { from, to },
        3 Delete { paths, for_good },
        4 Copy { paths, into },
        5 Move { paths, into, cut },
        6 Undo,
        7 Redo,
        8 AsAdmin(job),
        9 RenameAll(pairs),
        10 Unpack(paths),
        11 Pack { paths, into },
        12 PutBack(paths),
        13 DeleteCopies { paths, for_good, all },
        14 Finish
    }
    Told {
        0 Made { path, entry, fresh },
        1 Removed(path),
        2 Renamed { from, to, entry },
        3 Deleted { gone, no_bin, back, problem },
        4 Restored { back, problem },
        5 Brought { files, problem },
        6 Stopped,
        7 Refused { job, problem }
    }
    Done {
        0 Made { path, folder, id },
        1 Renamed { from, to, id },
        2 Binned(all),
        3 Copied(all),
        4 Moved { all, emptied },
        5 RenamedAll(all),
        6 Packed(done),
        7 PutBack(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn everything_arrives_as_it_was_sent_and_what_is_cut_off_does_not() {
        let half = PathBuf::from(OsString::from_wide(&[0xD83C, u16::from(b'x')]));
        let mut entry = Entry::new(half.clone().into(), false, u64::MAX, -5, true);
        entry.own_icon = true;
        entry.pictured = true;
        let id = Id::from_parts((7, u64::MAX - 1));
        let kept = Kept { path: half.clone(), kept: r"C:\$R".into(), id };
        let job = Job::Move { paths: vec![half.clone(), "b".into()], into: "c".into(), cut: Some(3) };
        let told = Told::Refused { job: Job::AsAdmin(Box::new(job)), problem: "zażółć 🍡".into() };
        let brought = Brought { from: None, to: half.clone(), entry };
        let more = Told::Brought { files: vec![brought], problem: None };
        let all = vec![Pair { from: half.clone(), to: "d".into(), id, replaced: Some(kept.clone()) }];
        let emptied = vec![Emptied { kept: Some(kept), folders: vec!["e".into()], aside: vec![half.clone()] }];
        let done = Done::Moved { all, emptied };
        let mut out = Vec::new();
        ((told.clone(), more.clone()), done).put(&mut out).unwrap();
        let back: ((Told, Told), Done) = Wire::take(&mut &out[..]).unwrap();
        assert_eq!(back.0, (told, more));
        let mut again = Vec::new();
        back.1.put(&mut again).unwrap();
        assert!(out.ends_with(&again));
        for end in 0..out.len() {
            assert!(<((Told, Told), Done)>::take(&mut &out[..end]).is_err(), "{end}");
        }
        let (mut out, below) = (Vec::new(), Entry::new(half.into(), false, 1, 2, false).below(r"x\y".as_ref()));
        below.put(&mut out).unwrap();
        assert_eq!(Entry::take(&mut &out[..]).unwrap(), below, "in a folder below");
        assert!(Job::take(&mut &[99, 0, 0, 0][..]).is_err());
        assert!(Vec::<Id>::take(&mut &[255, 255, 255, 255][..]).is_err(), "far too many");
    }
}
