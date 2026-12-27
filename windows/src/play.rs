//! Playing films and songs through Windows' own media engine, which sees to the sound, the time and going back and forth. It runs
//! other programs' code, the codecs: only the helper process may.

use std::fs::File;
use std::io;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, HMODULE, RECT, S_FALSE, S_OK, STG_E_INVALIDFUNCTION};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaEngine,
    IMFMediaEngineClassFactory, IMFMediaEngineEx, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
    MF_E_CANNOT_CREATE_SINK, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT,
    MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_FORCEMUTE, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG,
    STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{BSTR, HRESULT, IUnknown, Interface, PCSTR, implement, s, w};

use crate::change::exact;
use crate::com::Com;
use crate::preview::{Image, fitted};

/// Blue, green, red and alpha, a byte each.
const COLOURS: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;

/// What happened to what is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It can be played, and how long it is is known.
    Ready,
    Ended,
    /// Windows cannot play it.
    Failed,
}

/// The graphics card, which reads films with a tenth of the work.
struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}

enum Canvas {
    /// In memory.
    Paper(IWICBitmap),
    /// On the card, and one that can be read from there.
    Card(ID3D11Texture2D, ID3D11Texture2D),
}

/// Plays one file, on the thread that made it.
pub struct Player {
    engine: IMFMediaEngineEx,
    wic: IWICImagingFactory,
    card: Option<Card>,
    /// Where the engine puts each picture.
    canvas: Option<(Canvas, (u32, u32))>,
    /// The time of the last picture given.
    last: Option<i64>,
    heard: Receiver<Heard>,
    _com: Com,
}

impl Player {
    /// Begins to read the file at `path`. It does not play by itself. When `silent` nobody hears it, and it needs nothing that
    /// makes a sound.
    pub fn open(path: &Path, silent: bool) -> crate::Result<Self> {
        let com = Com::start();
        let media = Media::load()?;
        let (tx, heard) = channel();
        let hear: IMFMediaEngineNotify = Hear(tx).into();
        let how = media.attributes()?;
        // Without one the processor does it.
        let card = Card::find(&media).ok();
        // SAFETY: COM calls on objects of this thread; the engine keeps what it needs of them.
        unsafe {
            how.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &hear.cast::<IUnknown>()?)?;
            how.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, COLOURS.0 as u32)?;
            if let Some(card) = &card {
                how.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &card.manager.cast::<IUnknown>()?)?;
            }
            let maker: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine: IMFMediaEngineEx =
                maker.CreateInstance(if silent { MF_MEDIA_ENGINE_FORCEMUTE.0 as u32 } else { 0 }, &how)?.cast()?;
            let bytes = media.bytes(&Bytes::open(path)?.into())?;
            // The name tells it what kind of file to expect.
            engine.SetSourceFromByteStream(&bytes, &BSTR::from(path.to_string_lossy().as_ref()))?;
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok(Self { engine, wic, card, canvas: None, last: None, heard, _com: com })
        }
    }

    /// What happened since the last time.
    pub fn heard(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }

    /// Whether it cannot be played because this PC has nothing that makes a sound.
    pub fn is_deaf(&self) -> bool {
        let error = unsafe { self.engine.GetError().map(|error| error.GetExtendedErrorCode()) };
        matches!(error, Ok(Err(error)) if error.code() == MF_E_CANNOT_CREATE_SINK)
    }

    /// Why it cannot be played, as Windows numbers it.
    pub fn problem(&self) -> String {
        match unsafe { self.engine.GetError() } {
            Ok(error) => unsafe { format!("{}, {:?}", error.GetErrorCode(), error.GetExtendedErrorCode()) },
            Err(error) => error.to_string(),
        }
    }

    pub fn play(&self) -> crate::Result<()> {
        unsafe { self.engine.Play() }
    }

    pub fn pause(&self) -> crate::Result<()> {
        unsafe { self.engine.Pause() }
    }

    /// Goes to so many seconds from its start.
    pub fn go_to(&self, seconds: f64) -> crate::Result<()> {
        unsafe { self.engine.SetCurrentTime(seconds) }
    }

    /// Seconds from its start.
    pub fn at(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    /// How long it is, seconds; None when nobody knows.
    pub fn length(&self) -> Option<f64> {
        Some(unsafe { self.engine.GetDuration() }).filter(|length| length.is_finite())
    }

    /// The picture that is to be seen now, no larger than `most`, if there is another than the last one.
    pub fn picture(&mut self, most: (u32, u32)) -> crate::Result<Option<Image>> {
        let (engine, mut time): (&IMFMediaEngine, i64) = (&self.engine, 0);
        // S_FALSE says that there is none yet, which the usual way of calling it takes for one.
        let there = unsafe { (engine.vtable().OnVideoStreamTick)(engine.as_raw(), &mut time) };
        if there != S_OK {
            return Ok(None);
        }
        let (mut w, mut h, mut wide, mut high) = (0, 0, 0, 0);
        unsafe {
            self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h))?;
            self.engine.GetVideoAspectRatio(Some(&mut wide), Some(&mut high))?;
        }
        if w == 0 || h == 0 {
            return Ok(None);
        }
        // Not every film has square pixels.
        if wide > 0 && high > 0 {
            w = ((u64::from(h) * u64::from(wide) / u64::from(high)) as u32).max(1);
        }
        let size = fitted((w, h), most);
        if self.canvas.as_ref().is_none_or(|(_, has)| *has != size) {
            self.canvas = Some((self.canvas(size)?, size));
        } else if self.last == Some(time) {
            return Ok(None);
        }
        let Some((canvas, _)) = &self.canvas else { return Ok(None) };
        let all = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        let mut pixels = vec![0; (size.0 * size.1 * 4) as usize];
        match (canvas, &self.card) {
            (Canvas::Paper(paper), _) => unsafe {
                self.engine.TransferVideoFrame(paper, None, &all, None)?;
                paper.CopyPixels(std::ptr::null(), size.0 * 4, &mut pixels)?;
            },
            (Canvas::Card(there, here), Some(card)) => {
                unsafe { self.engine.TransferVideoFrame(there, None, &all, None)? };
                card.read(there, here, size.0 as usize * 4, &mut pixels)?;
            }
            (Canvas::Card(..), None) => return Ok(None),
        }
        // Films have no alpha, and not every codec says so.
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
        self.last = Some(time);
        Ok(Some(Image { width: size.0, height: size.1, pixels, whole: (w, h) }))
    }
}

impl Player {
    fn canvas(&self, (width, height): (u32, u32)) -> crate::Result<Canvas> {
        let Some(card) = &self.card else {
            let format = &GUID_WICPixelFormat32bppPBGRA;
            let paper = unsafe { self.wic.CreateBitmap(width, height, format, WICBitmapCacheOnLoad)? };
            return Ok(Canvas::Paper(paper));
        };
        let about = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: COLOURS,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let here = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..about
        };
        let make = |about: &D3D11_TEXTURE2D_DESC| -> crate::Result<ID3D11Texture2D> {
            let mut out = None;
            unsafe { card.device.CreateTexture2D(about, None, Some(&mut out))? };
            out.ok_or_else(|| E_FAIL.into())
        };
        Ok(Canvas::Card(make(&about)?, make(&here)?))
    }
}

impl Card {
    fn find(media: &Media) -> crate::Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: COM calls on this thread. The engine uses the device on threads of its own, so it is protected first.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let (Some(device), Some(context)) = (device, context) else { return Err(E_FAIL.into()) };
        unsafe {
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        let manager = media.manager(&device)?;
        Ok(Self { device, context, manager })
    }

    /// Copies what is in `there` to `pixels`, in rows of `row` bytes, by way of `here`.
    fn read(
        &self,
        there: &ID3D11Texture2D,
        here: &ID3D11Texture2D,
        row: usize,
        pixels: &mut [u8],
    ) -> crate::Result<()> {
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopyResource(here, there);
            self.context.Map(here, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        }
        for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
            // SAFETY: as long as it is mapped, each row begins `RowPitch` bytes after the last one and is at least so long.
            let from =
                unsafe { std::slice::from_raw_parts(map.pData.cast::<u8>().add(y * map.RowPitch as usize), row) };
            line.copy_from_slice(from);
        }
        unsafe { self.context.Unmap(here, 0) };
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = unsafe { self.engine.Shutdown() };
    }
}

#[implement(IMFMediaEngineNotify)]
struct Hear(Sender<Heard>);

impl IMFMediaEngineNotify_Impl for Hear_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> crate::Result<()> {
        let heard = match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Heard::Ready,
            MF_MEDIA_ENGINE_EVENT_ENDED => Heard::Ended,
            MF_MEDIA_ENGINE_EVENT_ERROR => Heard::Failed,
            _ => return Ok(()),
        };
        let _ = self.0.send(heard);
        Ok(())
    }
}

/// Of mfplat.dll, which every process of this program would load at its start if these were linked as others are.
struct Media {
    manager: unsafe extern "system" fn(*mut u32, *mut *mut std::ffi::c_void) -> HRESULT,
    attributes: unsafe extern "system" fn(*mut *mut std::ffi::c_void, u32) -> HRESULT,
    bytes: unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT,
}

impl Media {
    fn load() -> crate::Result<Self> {
        type Function = unsafe extern "system" fn() -> isize;
        let library = unsafe { LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)? };
        let find = |name: PCSTR| -> crate::Result<Function> {
            unsafe { GetProcAddress(library, name) }.ok_or_else(windows::core::Error::from_thread)
        };
        // SAFETY: these are the types that the functions with these names have.
        unsafe {
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(s!("MFStartup"))?);
            start(MF_VERSION, 0).ok()?;
            Ok(Self {
                manager: std::mem::transmute::<
                    Function,
                    unsafe extern "system" fn(*mut u32, *mut *mut std::ffi::c_void) -> HRESULT,
                >(find(s!("MFCreateDXGIDeviceManager"))?),
                attributes: std::mem::transmute::<
                    Function,
                    unsafe extern "system" fn(*mut *mut std::ffi::c_void, u32) -> HRESULT,
                >(find(s!("MFCreateAttributes"))?),
                bytes: std::mem::transmute::<
                    Function,
                    unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT,
                >(find(s!("MFCreateMFByteStreamOnStream"))?),
            })
        }
    }

    /// Shares `device` with the engine.
    fn manager(&self, device: &ID3D11Device) -> crate::Result<IMFDXGIDeviceManager> {
        let (mut token, mut out) = (0, std::ptr::null_mut());
        // SAFETY: as below.
        unsafe {
            let manager: IMFDXGIDeviceManager =
                (self.manager)(&mut token, &mut out).and_then(|| windows::core::Type::from_abi(out))?;
            manager.ResetDevice(device, token)?;
            Ok(manager)
        }
    }

    fn attributes(&self) -> crate::Result<IMFAttributes> {
        let mut out = std::ptr::null_mut();
        // SAFETY: it puts an object of that type there, or fails.
        unsafe { (self.attributes)(&mut out, 3).and_then(|| windows::core::Type::from_abi(out)) }
    }

    fn bytes(&self, stream: &IStream) -> crate::Result<IMFByteStream> {
        let mut out = std::ptr::null_mut();
        // SAFETY: as above, and it keeps the stream as long as it needs it.
        unsafe { (self.bytes)(stream.as_raw(), &mut out).and_then(|| windows::core::Type::from_abi(out)) }
    }
}

/// A file to read from, whatever its name, that others may move, rename and delete meanwhile.
#[implement(IStream)]
struct Bytes {
    file: File,
    size: u64,
    at: AtomicU64,
}

impl Bytes {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(exact(path))?;
        Ok(Self { size: file.metadata()?.len(), file, at: AtomicU64::new(0) })
    }
}

impl ISequentialStream_Impl for Bytes_Impl {
    fn Read(&self, to: *mut std::ffi::c_void, count: u32, done: *mut u32) -> HRESULT {
        // SAFETY: whoever calls has room for `count` bytes at `to`, and for a number at `done` unless it is null.
        let room = unsafe { std::slice::from_raw_parts_mut(to.cast::<u8>(), count as usize) };
        let from = self.at.load(Ordering::Relaxed);
        let mut read = 0;
        while read < room.len() {
            match self.file.seek_read(&mut room[read..], from + read as u64) {
                Ok(0) => break,
                Ok(more) => read += more,
                Err(error) => return windows::core::Error::from(error).code(),
            }
        }
        self.at.store(from + read as u64, Ordering::Relaxed);
        if !done.is_null() {
            unsafe { *done = read as u32 };
        }
        if read < room.len() { S_FALSE } else { S_OK }
    }

    fn Write(&self, _: *const std::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for Bytes_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, new: *mut u64) -> crate::Result<()> {
        let start = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.at.load(Ordering::Relaxed),
            STREAM_SEEK_END => self.size,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let at = start.checked_add_signed(by).ok_or(STG_E_INVALIDFUNCTION)?;
        self.at.store(at, Ordering::Relaxed);
        if !new.is_null() {
            // SAFETY: there is room for it when it is not null.
            unsafe { *new = at };
        }
        Ok(())
    }

    fn Stat(&self, about: *mut STATSTG, _: &STATFLAG) -> crate::Result<()> {
        // SAFETY: there is room for one.
        unsafe { *about = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.size, ..Default::default() } };
        Ok(())
    }

    fn SetSize(&self, _: u64) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CopyTo(&self, _: windows::core::Ref<'_, IStream>, _: u64, _: *mut u64, _: *mut u64) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Revert(&self) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> crate::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Clone(&self) -> crate::Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Run with `--release --ignored --nocapture` and files in `MOCHI_FILMS`, by `;`.
    #[test]
    #[ignore = "measures"]
    fn measure_playing() {
        for path in std::env::var("MOCHI_FILMS").unwrap().split(';') {
            let start = Instant::now();
            let mut player = Player::open(Path::new(path), true).unwrap();
            let (mut first, mut pictures, mut took, mut size) = (None, 0, Duration::ZERO, None);
            let mut told = Vec::new();
            player.play().unwrap();
            while start.elapsed() < Duration::from_secs(4) {
                let before = Instant::now();
                if let Some(image) = player.picture((1280, 1280)).unwrap() {
                    took += before.elapsed();
                    pictures += 1;
                    first.get_or_insert(start.elapsed());
                    size = Some((image.width, image.height, image.whole));
                    if pictures == 30
                        && let Ok(to) = std::env::var("MOCHI_SHOTS")
                    {
                        let name = Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
                        let mut out = format!("{} {} ", image.width, image.height).into_bytes();
                        out.extend(image.pixels);
                        std::fs::write(Path::new(&to).join(name + ".raw"), out).unwrap();
                    }
                }
                told.extend(player.heard());
                std::thread::sleep(Duration::from_millis(3));
            }
            println!(
                "{path}: {told:?} at {:.2} of {:?}, first {first:?}, {pictures} of {size:?}, {:?} each",
                player.at(),
                player.length(),
                took.checked_div(pictures),
            );
        }
    }
}
