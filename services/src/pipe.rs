//! Numbers and paths between this program and its helpers, over their standard input and output.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The longest path, UTF-16 units: more is nothing of ours.
const LONGEST: u32 = 32_768;

pub(crate) fn write(out: &mut impl Write, number: u32) -> io::Result<()> {
    out.write_all(&number.to_le_bytes())
}

pub(crate) fn read(from: &mut impl Read) -> io::Result<u32> {
    let mut number = [0; 4];
    from.read_exact(&mut number)?;
    Ok(u32::from_le_bytes(number))
}

pub(crate) fn read_upto(from: &mut impl Read, most: u32) -> io::Result<u32> {
    let number = read(from)?;
    if number > most { Err(io::ErrorKind::InvalidData.into()) } else { Ok(number) }
}

/// Letter for letter, whether or not it is valid Unicode.
pub(crate) fn write_path(out: &mut impl Write, path: &Path) -> io::Result<()> {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    write(out, units.len() as u32)?;
    out.write_all(&units.into_iter().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

pub(crate) fn read_path(from: &mut impl Read) -> io::Result<PathBuf> {
    let mut name = vec![0; read_upto(from, LONGEST)? as usize * 2];
    from.read_exact(&mut name)?;
    let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    Ok(OsString::from_wide(&units).into())
}
