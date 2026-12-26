//! The icon Windows shows for a file or folder. Asking runs other programs' code: only the helper process may.

use std::path::Path;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
    HBITMAP,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_FLAGS, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SIIGBF_ICONONLY,
};
use windows::core::HSTRING;

use crate::com::Com;

/// Gives icons on the thread that made it.
pub struct Icons {
    _com: Com,
}

impl Icons {
    /// Also keeps this process from showing message boxes of Windows' own when an extension fails.
    pub fn start() -> Self {
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        Self { _com: Com::start() }
    }

    /// The icon of `path` as `side` rows of `side` pixels: blue, green, red and alpha, the colours already multiplied
    /// by alpha. None when it is only the one that every folder or program without its own has.
    pub fn of(&self, path: &Path, side: u32) -> Option<Vec<u8>> {
        let name = HSTRING::from(path);
        let index = index(&name, FILE_FLAGS_AND_ATTRIBUTES(0), SHGFI_FLAGS(0))?;
        let plain = |name: &HSTRING, attributes| self::index(name, attributes, SHGFI_USEFILEATTRIBUTES);
        let folder = plain(&HSTRING::from("folder"), FILE_ATTRIBUTE_DIRECTORY);
        let program = plain(&HSTRING::from("plain.exe"), FILE_ATTRIBUTE_NORMAL);
        if [folder, program].contains(&Some(index)) {
            return None;
        }
        picture(&name, side)
    }
}

fn picture(name: &HSTRING, side: u32) -> Option<Vec<u8>> {
    let item: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(name, None) }.ok()?;
    let size = SIZE { cx: side as i32, cy: side as i32 };
    let bitmap = unsafe { item.GetImage(size, SIIGBF_ICONONLY) }.ok()?;
    let pixels = pixels(bitmap, side, side);
    let _ = unsafe { DeleteObject(bitmap.into()) };
    pixels
}

/// Where an icon is in Windows' list of them, which is the same for the same icon.
fn index(name: &HSTRING, attributes: FILE_FLAGS_AND_ATTRIBUTES, flags: SHGFI_FLAGS) -> Option<i32> {
    let mut info = SHFILEINFOW::default();
    let size = size_of::<SHFILEINFOW>() as u32;
    let found = unsafe { SHGetFileInfoW(name, attributes, Some(&mut info), size, flags | SHGFI_SYSICONINDEX) };
    (found != 0).then_some(info.iIcon)
}

/// The largest picture asked of a bitmap, pixels each way.
pub(crate) const LARGEST: u32 = 4096;

/// The pixels of `bitmap`, which is `width` × `height`, as in `Icons::of`.
pub(crate) fn pixels(bitmap: HBITMAP, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Below 0 for the top row first.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut out = vec![0u8; (width * height * 4) as usize];
    let screen = unsafe { CreateCompatibleDC(None) };
    // SAFETY: `out` holds `height` rows of `width` pixels of the four bytes asked for.
    let rows =
        unsafe { GetDIBits(screen, bitmap, 0, height, Some(out.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) };
    let _ = unsafe { DeleteDC(screen) };
    if rows != height as i32 {
        return None;
    }
    if out.iter().skip(3).step_by(4).all(|&alpha| alpha == 0) {
        // An old icon without alpha.
        out.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    }
    Some(out)
}
