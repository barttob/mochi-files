//! What is in a file, as a picture: pictures through Windows' codecs, the pages of a PDF, and whatever Windows has a
//! thumbnail for. Asking runs other programs' code: only the helper process may.

use std::path::Path;

use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{GENERIC_READ, SIZE};
use windows::Win32::Globalization::{CP_ACP, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToUInt16WithDefault};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
};
use windows::core::{HSTRING, w};

use crate::bin::tidied;
use crate::change::exact;
use crate::com::Com;
use crate::icon;

/// Rows of pixels: blue, green, red and alpha, the colours already multiplied by alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// How large the picture in the file is.
    pub whole: (u32, u32),
}

/// Looks into files on the thread that made it.
pub struct Eyes {
    wic: IWICImagingFactory,
    _com: Com,
}

impl Eyes {
    /// Also keeps this process from showing message boxes of Windows' own when a codec fails.
    pub fn start() -> crate::Result<Self> {
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        let com = Com::start();
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        Ok(Self { wic, _com: com })
    }

    /// The picture in a file, the right way up and no larger than `most`. Never made larger than it is.
    pub fn picture(&self, path: &Path, most: (u32, u32)) -> crate::Result<Image> {
        let name = HSTRING::from(exact(path).as_path());
        let decoder =
            unsafe { self.wic.CreateDecoderFromFilename(&name, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)? };
        self.decoded(&decoder, most)
    }

    fn decoded(&self, decoder: &IWICBitmapDecoder, most: (u32, u32)) -> crate::Result<Image> {
        let frame = unsafe { decoder.GetFrame(0)? };
        let (mut width, mut height) = (0, 0);
        unsafe { frame.GetSize(&mut width, &mut height)? };
        let turned = orientation(&frame);
        let lies = turned >= 5;
        let whole = if lies { (height, width) } else { (width, height) };
        let shown = fitted(whole, most);
        let (width, height) = if lies { (shown.1, shown.0) } else { shown };
        let scaler = unsafe { self.wic.CreateBitmapScaler()? };
        unsafe { scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)? };
        let format = unsafe { self.wic.CreateFormatConverter()? };
        let (to, custom) = (&GUID_WICPixelFormat32bppPBGRA, WICBitmapPaletteTypeCustom);
        unsafe { format.Initialize(&scaler, to, WICBitmapDitherTypeNone, None, 0.0, custom)? };
        let mut pixels = vec![0; (width * height * 4) as usize];
        unsafe { format.CopyPixels(std::ptr::null(), width * 4, &mut pixels)? };
        Ok(Image { width: shown.0, height: shown.1, pixels: turn(pixels, width, height, turned), whole })
    }

    /// The page of a PDF at this index, or the last when there are fewer, as large as fits into `most`. Then which it is, and how
    /// many there are.
    pub fn pdf(&self, path: &Path, page: u32, most: (u32, u32)) -> crate::Result<(Image, (u32, u32))> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
        let pages = document.PageCount()?;
        let index = page.min(pages.saturating_sub(1));
        let page = document.GetPage(index)?;
        let size = page.Size()?;
        let scale = (most.0 as f32 / size.Width.max(1.0)).min(most.1 as f32 / size.Height.max(1.0));
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(((size.Width * scale) as u32).max(1))?;
        options.SetDestinationHeight(((size.Height * scale) as u32).max(1))?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
        let length = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(length)?.join()?;
        let mut bytes = vec![0; length as usize];
        reader.ReadBytes(&mut bytes)?;
        let memory = unsafe { self.wic.CreateStream()? };
        // SAFETY: the stream reads `bytes`, which outlives every use of it below.
        unsafe { memory.InitializeFromMemory(&bytes)? };
        let decoder =
            unsafe { self.wic.CreateDecoderFromStream(&memory, std::ptr::null(), WICDecodeMetadataCacheOnDemand)? };
        Ok((self.decoded(&decoder, most)?, (index, pages)))
    }

    /// What Windows shows of a file in place of its icon, if anything: a frame of a film, the cover of a song.
    pub fn thumbnail(&self, path: &Path, side: u32) -> Option<Image> {
        self.shown(path, side, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)
    }

    /// The same no larger than `side`, for which Windows has to shrink some.
    pub fn small(&self, path: &Path, side: u32) -> Option<Image> {
        self.shown(path, side, SIIGBF_THUMBNAILONLY)
    }

    fn shown(&self, path: &Path, side: u32, how: SIIGBF) -> Option<Image> {
        // Windows would show another file.
        if tidied(path) {
            return None;
        }
        let item: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok()?;
        let size = SIZE { cx: side as i32, cy: side as i32 };
        let bitmap = unsafe { item.GetImage(size, how) }.ok()?;
        let mut about = BITMAP::default();
        let length = size_of::<BITMAP>() as i32;
        let told = unsafe { GetObjectW(bitmap.into(), length, Some((&raw mut about).cast())) };
        let (width, height) = (about.bmWidth.max(0) as u32, about.bmHeight.max(0) as u32);
        let pixels =
            (told == length && width.max(height) <= icon::LARGEST).then(|| icon::pixels(bitmap, width, height));
        let _ = unsafe { DeleteObject(bitmap.into()) };
        Some(Image { width, height, pixels: pixels??, whole: (0, 0) })
    }
}

/// `whole` as large as it is, or as fits into `most`.
pub(crate) fn fitted(whole: (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(whole.0.max(1)), f64::from(whole.1.max(1)));
    let scale = (f64::from(most.0) / w).min(f64::from(most.1) / h).min(1.0);
    (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1))
}

/// How the camera was held, as pictures have it: 1 is upright, from 5 on they lie on their side.
fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let read = || -> crate::Result<u16> {
        let about = unsafe { frame.GetMetadataQueryReader()? };
        let mut value = PROPVARIANT::default();
        unsafe { about.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value)? };
        Ok(unsafe { PropVariantToUInt16WithDefault(&value, 1) })
    };
    read().ok().filter(|way| (1..=8).contains(way)).unwrap_or(1)
}

/// `pixels`, `width` × `height`, the right way up.
fn turn(pixels: Vec<u8>, width: u32, height: u32, orientation: u16) -> Vec<u8> {
    if orientation <= 1 {
        return pixels;
    }
    let (w, h) = (width as usize, height as usize);
    let (wide, high) = if orientation >= 5 { (h, w) } else { (w, h) };
    let from = pixels.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(pixels.len());
    for y in 0..high {
        for x in 0..wide {
            // Where this one was.
            let (x, y) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            out.extend_from_slice(&from[y * w + x]);
        }
    }
    out
}

/// Text from before Unicode, by the letters this Windows is set to.
pub fn old_text(bytes: &[u8]) -> String {
    by_letters(CP_ACP, bytes)
}

/// The same by those of DOS, which names in archives have.
pub fn dos_text(bytes: &[u8]) -> String {
    by_letters(CP_OEMCP, bytes)
}

fn by_letters(page: u32, bytes: &[u8]) -> String {
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    let count = unsafe { MultiByteToWideChar(page, flags, bytes, None) };
    let mut out = vec![0; count.max(0) as usize];
    let count = unsafe { MultiByteToWideChar(page, flags, bytes, Some(&mut out)) };
    String::from_utf16_lossy(&out[..count.max(0) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_and_are_never_enlarged() {
        assert_eq!(fitted((4000, 3000), (800, 800)), (800, 600));
        assert_eq!(fitted((16, 16), (800, 800)), (16, 16));
        assert_eq!(fitted((10_000, 2), (100, 100)), (100, 1));
    }

    #[test]
    fn a_camera_held_sideways_gives_an_upright_picture() {
        // Two rows: a b c, d e f.
        let pixels: Vec<u8> = (b'a'..=b'f').flat_map(|letter| [letter; 4]).collect();
        let turned = |way| {
            let out = turn(pixels.clone(), 3, 2, way);
            String::from_utf8(out.iter().step_by(4).copied().collect()).unwrap()
        };
        let all: Vec<String> = (1..=8).map(turned).collect();
        assert_eq!(all, ["abcdef", "cbafed", "fedcba", "defabc", "adbecf", "daebfc", "fcebda", "cfbead"]);
    }

    #[test]
    fn a_picture_is_read_by_any_name() {
        let folder = std::env::temp_dir().join(format!("mochi-files-eyes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // One red pixel beside a blue one.
        let mut bmp = b"BM".to_vec();
        for word in [62u32, 0, 54, 40, 2, 1, 1 | 24 << 16, 0, 8, 0, 0, 0, 0] {
            bmp.extend(word.to_le_bytes());
        }
        bmp.extend([0, 0, 255, 255, 0, 0, 0, 0]);
        let eyes = Eyes::start().unwrap();
        for name in ["zażółć 🍡.bmp", "dot.bmp."] {
            let path = folder.join(name);
            std::fs::write(exact(&path), &bmp).unwrap();
            let image = eyes.picture(&path, (100, 100)).unwrap();
            assert_eq!((image.width, image.height, image.whole), (2, 1, (2, 1)));
            assert_eq!(image.pixels, [0, 0, 255, 255, 255, 0, 0, 255]);
        }
        std::fs::write(folder.join("no.png"), "not a picture").unwrap();
        assert!(eyes.picture(&folder.join("no.png"), (100, 100)).is_err());
        assert!(eyes.thumbnail(&folder.join("no.png"), 100).is_none());
        std::fs::remove_dir_all(exact(&folder)).unwrap();
    }

    #[test]
    fn a_pdf_shows_any_of_its_pages() {
        let mut pdf = String::from("%PDF-1.4\n");
        let mut places = Vec::new();
        for (i, object) in [
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 200]>>",
        ]
        .iter()
        .enumerate()
        {
            places.push(pdf.len());
            pdf += &format!("{} 0 obj{object}endobj\n", i + 1);
        }
        let table = pdf.len();
        pdf += "xref\n0 5\n0000000000 65535 f \n";
        places.iter().for_each(|at| pdf += &format!("{at:010} 00000 n \n"));
        pdf += &format!("trailer<</Size 5/Root 1 0 R>>\nstartxref\n{table}\n%%EOF");
        let path = std::env::temp_dir().join(format!("mochi-files-eyes-{}.pdf", std::process::id()));
        std::fs::write(&path, pdf).unwrap();
        let eyes = Eyes::start().unwrap();
        // There is no tenth: the file may have become shorter.
        for (asked, size, is) in [(0, (400, 200), 0), (1, (200, 400), 1), (9, (200, 400), 1)] {
            let (page, which) = eyes.pdf(&path, asked, (400, 400)).unwrap();
            assert_eq!(((page.width, page.height), which), (size, (is, 2)));
            assert!(page.pixels.iter().all(|value| *value == 255), "white paper");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn old_text_is_as_long_as_it_was() {
        assert_eq!(old_text(b"plain"), "plain");
        assert_eq!(old_text(&[]), "");
        assert_eq!(old_text(&[b'a', 0xB9, b'b']).chars().count(), 3);
    }
}
