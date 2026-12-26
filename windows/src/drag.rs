//! Dragging files between this window and others, its own folders included, through OLE. `mochi_windows::dragdrop` does that
//! for Pocket, but does not say where the pointer is, always copies, and takes paths as text, which not all are.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, LPARAM, LRESULT, POINT, POINTL, S_OK,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropSource,
    IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_ESCAPE, VK_LBUTTON};
use windows::Win32::UI::Shell::{HDROP, SHCreateDataObject, SHDoDragDrop};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    GetWindowThreadProcessId, HWND_MESSAGE, MSG, MsgWaitForMultipleObjects, PM_QS_PAINT, PM_QS_POSTMESSAGE,
    PM_QS_SENDMESSAGE, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, QS_PAINT, QS_POSTMESSAGE,
    QS_SENDMESSAGE, QS_TIMER, RegisterClassW, SetWindowLongPtrW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_QUIT, WNDCLASSW, WindowFromPoint,
};
use windows::core::{BOOL, HRESULT, Ref, Result, w};
use windows_core::implement;

use crate::clip;
use crate::com::Com;
use crate::items::Items;

/// The message that begins a drag, with a boxed `Load`.
const BEGIN: u32 = WM_APP + 1;

thread_local! {
    /// What is dragged comes from this window.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// What letting go would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Copy,
    Move,
}

/// Files that other programs get only once they are let go of there: until then nobody has to make them.
pub struct Later {
    /// Where they are by then.
    pub paths: Vec<PathBuf>,
    /// Puts them there, on a thread of its own, unless it is to stop. Whether they are all there, whole.
    pub make: Make,
}

pub type Make = Box<dyn FnOnce(&AtomicBool) -> bool + Send>;

/// What is dragged, for other programs.
enum Load {
    Items(Items),
    Later(Later),
    /// Nothing that they could have.
    Nothing,
}

/// What a window hears while something is dragged over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hear {
    /// These files came over it; none when they are its own.
    Enter(Vec<PathBuf>),
    /// They moved, or a key is held now.
    Over,
    Leave,
    /// They were let go of.
    Drop,
}

/// Where the pointer is, and what may be done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Over {
    /// In the window, pixels.
    pub at: (i32, i32),
    pub ctrl: bool,
    pub shift: bool,
    /// What the other program lets be done with its files.
    pub copy: bool,
    pub moves: bool,
}

type Handler = Box<dyn FnMut(Hear, Over) -> Option<Effect>>;

/// A window that takes files while this lives.
pub struct Target(HWND);

impl Target {
    /// `hear` runs on the window's thread, which this has to be, and gives what letting go would do, or did.
    pub fn start(window: isize, hear: impl FnMut(Hear, Over) -> Option<Effect> + 'static) -> Result<Self> {
        let window = HWND(window as _);
        // It stays until the thread ends.
        unsafe { OleInitialize(None)? };
        unsafe { RegisterDragDrop(window, &taker(window, Box::new(hear)))? };
        Ok(Self(window))
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        // The window may be gone by now.
        let _ = unsafe { RevokeDragDrop(self.0) };
    }
}

fn taker(window: HWND, hear: Handler) -> IDropTarget {
    Taker { window, hear: RefCell::new(hear), files: Cell::new(false) }.into()
}

#[implement(IDropTarget)]
struct Taker {
    window: HWND,
    hear: RefCell<Handler>,
    /// What is over the window are files.
    files: Cell<bool>,
}

/// Which of what is `allowed` stands for `effect`.
fn among(allowed: DROPEFFECT, effect: Option<Effect>) -> DROPEFFECT {
    let wanted = match effect {
        Some(Effect::Move) => [DROPEFFECT_MOVE, DROPEFFECT_NONE],
        // Some only offer a link, and have nothing against a copy.
        Some(Effect::Copy) => [DROPEFFECT_COPY, DROPEFFECT_LINK],
        None => [DROPEFFECT_NONE; 2],
    };
    wanted.into_iter().find(|effect| allowed.0 & effect.0 != 0).unwrap_or(DROPEFFECT_NONE)
}

impl Taker {
    fn answer(&self, hear: Hear, keys: MODIFIERKEYS_FLAGS, at: &POINTL, allowed: DROPEFFECT) -> DROPEFFECT {
        if !self.files.get() {
            return DROPEFFECT_NONE;
        }
        let mut point = POINT { x: at.x, y: at.y };
        let _ = unsafe { ScreenToClient(self.window, &mut point) };
        let may = |effect: DROPEFFECT| allowed.0 & effect.0 != 0;
        let over = Over {
            at: (point.x, point.y),
            ctrl: keys.0 & MK_CONTROL.0 != 0,
            shift: keys.0 & MK_SHIFT.0 != 0,
            copy: may(DROPEFFECT_COPY) || may(DROPEFFECT_LINK),
            moves: may(DROPEFFECT_MOVE),
        };
        // Still busy with the last one: then nothing is done.
        let effect = self.hear.try_borrow_mut().ok().and_then(|mut handler| handler(hear, over));
        among(allowed, effect)
    }
}

impl IDropTarget_Impl for Taker_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let ours = OURS.get();
        let files = if ours { Vec::new() } else { data.as_ref().map(files).unwrap_or_default() };
        self.files.set(ours || !files.is_empty());
        // SAFETY (here and below): OLE gives a place that holds what is allowed, and reads from it what will be done.
        unsafe { *effect = self.answer(Hear::Enter(files), keys, at, *effect) };
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { *effect = self.answer(Hear::Over, keys, at, *effect) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.answer(Hear::Leave, MODIFIERKEYS_FLAGS(0), &POINTL::default(), DROPEFFECT_NONE);
        self.files.set(false);
        Ok(())
    }

    fn Drop(&self, _: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let done = unsafe { self.answer(Hear::Drop, keys, at, *effect) };
        self.files.set(false);
        // A program that hears of a move deletes its files, and here they are not even copied by then. Whoever moves them
        // itself says "nothing": that is how Windows has it.
        unsafe { *effect = if done == DROPEFFECT_MOVE { DROPEFFECT_NONE } else { done } };
        Ok(())
    }
}

/// The files in `data`, if that is what it has.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let wanted = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = (unsafe { data.GetData(&wanted) }) else { return Vec::new() };
    // SAFETY: it was asked for as memory, holds a list of paths, and is released once, after the last use.
    unsafe {
        let files = clip::listed(HDROP(medium.u.hGlobal.0));
        ReleaseStgMedium(&mut medium);
        files
    }
}

/// Where files are dragged from. Lives on the window's thread.
pub struct Source {
    /// Not the window itself: that hears nothing while it is busy, and this lasts as long as the drag.
    window: HWND,
    from: *mut From,
}

struct From {
    window: HWND,
    ended: Box<dyn Fn()>,
}

/// Begins drags, from any thread.
#[derive(Clone, Copy)]
pub struct Starter(isize);

impl Source {
    /// From `window`, on its thread. `ended` is called there when a drag is over, wherever it went.
    pub fn start(window: isize, ended: impl Fn() + 'static) -> Result<Self> {
        unsafe {
            OleInitialize(None)?;
            let class = w!("MochiFilesDrag");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: class, ..Default::default() });
            let (ex, style, parent) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(HWND_MESSAGE));
            let own = CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, parent, None, None, None)?;
            let from = Box::into_raw(Box::new(From { window: HWND(window as _), ended: Box::new(ended) }));
            SetWindowLongPtrW(own, GWLP_USERDATA, from as isize);
            Ok(Self { window: own, from })
        }
    }

    pub fn starter(&self) -> Starter {
        Starter(self.window.0 as isize)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
            // SAFETY: made in `start`, and nobody finds it any more.
            drop(Box::from_raw(self.from));
        }
    }
}

impl Starter {
    /// Begins to drag these. Looks at each of them, which may take long: call it on a thread of its own. Those that Windows
    /// would take for others can be dragged within the window only.
    pub fn begin(self, paths: &[PathBuf]) {
        let _com = Com::start();
        self.send(Items::of(paths).map_or(Load::Nothing, Load::Items));
    }

    /// Begins to drag files that are not there yet. They can only be copied.
    pub fn begin_later(self, later: Later) {
        self.send(Load::Later(later));
    }

    fn send(self, load: Load) {
        let load = Box::into_raw(Box::new(load));
        let sent = unsafe { PostMessageW(Some(HWND(self.0 as _)), BEGIN, WPARAM(0), LPARAM(load as isize)) };
        if sent.is_err() {
            // SAFETY: made above, and nobody has got it.
            drop(unsafe { Box::from_raw(load) });
        }
    }
}

extern "system" fn hear(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message != BEGIN {
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: `send` boxed it, and sends it once.
    let load = unsafe { Box::from_raw(lparam.0 as *mut Load) };
    // SAFETY: it is set in `start`, and taken away on this thread before it is freed.
    if let Some(from) = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const From).as_ref() } {
        // Let go of already: then there was no drag, and one now would drop them at once.
        if unsafe { GetKeyState(VK_LBUTTON.0.into()) } < 0 {
            OURS.set(true);
            let _ = drag(from.window, *load);
            OURS.set(false);
        }
        (from.ended)();
    }
    LRESULT(0)
}

/// Drags them until the button is let go of or Escape is pressed, while the window goes on hearing of everything else.
fn drag(window: HWND, load: Load) -> Result<()> {
    let data: IDataObject = match load {
        Load::Items(items) => items.data()?,
        Load::Later(Later { paths, make }) => {
            let data = promised(&paths)?;
            let source: IDropSource = Giver { make: Cell::new(Some(make)), effect: Cell::default() }.into();
            return unsafe { SHDoDragDrop(Some(window), &data, &source, DROPEFFECT_COPY) }.map(drop);
        }
        // With nothing in it for anybody else.
        Load::Nothing => unsafe { SHCreateDataObject(None, None, None)? },
    };
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // Some programs answer "moved" and leave deleting to the source. Nothing is ever deleted for that: whether the other one
    // has them whole, nobody knows here.
    unsafe { SHDoDragDrop(Some(window), &data, None, allowed) }.map(drop)
}

/// A list of paths where files will be.
fn promised(paths: &[PathBuf]) -> Result<IDataObject> {
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let mut medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
    medium.u.hGlobal = clip::memory(&clip::list(paths))?;
    // SAFETY: the medium is as it says, and is the object's once that has taken it.
    unsafe {
        if let Err(error) = data.SetData(&format, &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(error);
        }
    }
    Ok(data)
}

/// The source of a drag whose files are made when they are let go of over another program that takes them.
#[implement(IDropSource)]
struct Giver {
    make: Cell<Option<Make>>,
    /// What letting go would do, as the program under the pointer has said last.
    effect: Cell<DROPEFFECT>,
}

impl IDropSource_Impl for Giver_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if keys.0 & MK_LBUTTON.0 != 0 {
            return S_OK;
        }
        // This window takes them from where they are, and where nobody wants them nobody has to make them.
        let wanted = self.effect.get() != DROPEFFECT_NONE && !is_over_ours();
        let whole = self.make.take().filter(|_| wanted).is_none_or(wait_for);
        if whole { DRAGDROP_S_DROP } else { DRAGDROP_S_CANCEL }
    }

    fn GiveFeedback(&self, effect: DROPEFFECT) -> HRESULT {
        self.effect.set(effect);
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Whether the pointer is over a window of this process.
fn is_over_ours() -> bool {
    let (mut at, mut process) = (POINT::default(), 0);
    unsafe {
        let _ = GetCursorPos(&mut at);
        GetWindowThreadProcessId(WindowFromPoint(at), Some(&mut process));
    }
    process == std::process::id()
}

/// Has them made, while the windows of this thread go on hearing of everything but keys and the pointer. Escape stops it.
fn wait_for(make: Make) -> bool {
    let stop = Arc::new(AtomicBool::new(false));
    let hears = stop.clone();
    let Ok(thread) = std::thread::Builder::new().name("files-give".into()).spawn(move || make(&hears)) else {
        return false;
    };
    while !thread.is_finished() {
        let mut message = MSG::default();
        unsafe {
            if GetAsyncKeyState(VK_ESCAPE.0.into()) < 0 {
                stop.store(true, Ordering::Relaxed);
            }
            MsgWaitForMultipleObjects(None, false, 20, QS_PAINT | QS_POSTMESSAGE | QS_SENDMESSAGE | QS_TIMER);
            // What the pointer and keys do is for the drag, and stays.
            let kinds = PM_REMOVE | PM_QS_PAINT | PM_QS_POSTMESSAGE | PM_QS_SENDMESSAGE;
            while PeekMessageW(&mut message, None, 0, 0, kinds).as_bool() {
                if message.message == WM_QUIT {
                    // For the loop of the window, which ends after this.
                    PostQuitMessage(message.wParam.0 as i32);
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    thread.join().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn over(target: &IDropTarget, allowed: DROPEFFECT, keys: u32) -> DROPEFFECT {
        let mut effect = allowed;
        unsafe { target.DragOver(MODIFIERKEYS_FLAGS(keys), POINTL { x: 3, y: 4 }, &mut effect) }.unwrap();
        effect
    }

    #[test]
    fn files_are_taken_with_all_letters_and_a_move_is_never_told_to_their_source() {
        unsafe { OleInitialize(None) }.unwrap();
        let at = std::env::temp_dir().join(format!("mochi-files-drag-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        let file = at.join("zażółć 🍡.txt");
        std::fs::write(&file, "x").unwrap();
        // From another folder, as a search finds them.
        let other = at.join("below").join("other.txt");
        std::fs::create_dir(at.join("below")).unwrap();
        std::fs::write(&other, "x").unwrap();
        let data = Items::of(&[file.clone(), other.clone()]).unwrap().data().unwrap();

        let heard: Rc<RefCell<Vec<(Hear, Over)>>> = Rc::default();
        let log = heard.clone();
        let hear = move |hear, over: Over| {
            log.borrow_mut().push((hear, over));
            if over.ctrl { Some(Effect::Copy) } else { Some(Effect::Move) }
        };
        let target = taker(HWND::default(), Box::new(hear));
        let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        let mut effect = all;
        unsafe { target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect) }.unwrap();
        assert_eq!(effect, DROPEFFECT_MOVE);
        assert_eq!(over(&target, all, MK_CONTROL.0), DROPEFFECT_COPY);
        assert_eq!(over(&target, DROPEFFECT_LINK, MK_CONTROL.0), DROPEFFECT_LINK);
        assert_eq!(over(&target, DROPEFFECT_COPY, 0), DROPEFFECT_NONE, "a move that is not allowed is none");
        let mut effect = all;
        unsafe { target.Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect) }.unwrap();
        assert_eq!(effect, DROPEFFECT_NONE, "or its source would delete them");

        let heard = heard.borrow();
        let same = |a: &PathBuf, b: &PathBuf| std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap();
        let both = |files: &[PathBuf]| files.len() == 2 && same(&files[0], &file) && same(&files[1], &other);
        assert!(matches!(&heard[0].0, Hear::Enter(files) if both(files)));
        assert!(heard[1].1.ctrl && heard[1].1.moves && !heard[2].1.moves && heard[2].1.copy);
        assert_eq!(heard.last().unwrap().0, Hear::Drop);
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn files_that_come_later_are_made_once_and_only_when_somebody_takes_them() {
        unsafe { OleInitialize(None) }.unwrap();
        let paths: Vec<PathBuf> = vec![r"C:\not there yet\zażółć 🍡.txt".into(), r"C:\not there yet\dir".into()];
        assert_eq!(files(&promised(&paths).unwrap()), paths);
        let made = Arc::new(AtomicBool::new(false));
        let source = |good: bool| -> IDropSource {
            let made = made.clone();
            let make: Make = Box::new(move |_| {
                made.store(true, Ordering::Relaxed);
                good
            });
            Giver { make: Cell::new(Some(make)), effect: Cell::default() }.into()
        };
        let (held, up) = (MODIFIERKEYS_FLAGS(MK_LBUTTON.0), MODIFIERKEYS_FLAGS(0));
        let was_made = || made.swap(false, Ordering::Relaxed);
        unsafe {
            let one = source(true);
            assert_eq!(one.QueryContinueDrag(false, held), S_OK);
            assert_eq!(one.GiveFeedback(DROPEFFECT_COPY), DRAGDROP_S_USEDEFAULTCURSORS);
            assert!(!was_made(), "while it is held");
            assert_eq!(one.QueryContinueDrag(false, up), DRAGDROP_S_DROP);
            assert!(was_made());
            assert_eq!(one.QueryContinueDrag(false, up), DRAGDROP_S_DROP);
            assert!(!was_made(), "a second time");
            let nowhere = source(true);
            let _ = nowhere.GiveFeedback(DROPEFFECT_NONE);
            assert_eq!(nowhere.QueryContinueDrag(false, up), DRAGDROP_S_DROP);
            assert!(!was_made());
            let bad = source(false);
            let _ = bad.GiveFeedback(DROPEFFECT_COPY);
            assert_eq!(bad.QueryContinueDrag(true, held), DRAGDROP_S_CANCEL);
            assert!(!was_made());
            assert_eq!(bad.QueryContinueDrag(false, up), DRAGDROP_S_CANCEL, "they did not come whole");
        }
    }

    #[test]
    fn what_is_no_file_is_not_heard_of() {
        unsafe { OleInitialize(None) }.unwrap();
        let data: IDataObject = unsafe { SHCreateDataObject(None, None, None) }.unwrap();
        let target = taker(HWND::default(), Box::new(|_, _| panic!("nothing to hear")));
        let mut effect = DROPEFFECT_COPY;
        unsafe { target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect) }.unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        assert_eq!(over(&target, DROPEFFECT_COPY, 0), DROPEFFECT_NONE);
        unsafe { target.DragLeave() }.unwrap();
    }
}
