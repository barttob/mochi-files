//! Win+E for this program. Newer builds of Windows 11 start Explorer for it without looking into the registry, so there it has
//! to be taken from the keyboard, on a thread of its own, as `mochi_windows::keyboard` does for other keys.

use std::cell::RefCell;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_E, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};
use windows::core::{Error, Result};

/// A key that means nothing. Pressed while Win is held, it keeps Windows from opening Start once that is let go of.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

struct Hook {
    pressed: Box<dyn Fn()>,
    /// E was kept from Windows, which must not hear of its release either.
    held: bool,
}

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

/// Takes Win+E while it lives.
pub struct WinE {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

/// What becomes of the key E.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Windows,
    Kept,
    /// Kept, and it is the shortcut.
    Shortcut,
}

/// Whether E going `down`, or up, is the shortcut, when only Win is held or not, and after one that was kept or not.
fn judge(down: bool, only_win: bool, held: &mut bool) -> Key {
    match (down, *held) {
        // It comes again and again while it is held.
        (true, true) => Key::Kept,
        (true, false) if only_win => {
            *held = true;
            Key::Shortcut
        }
        (false, true) => {
            *held = false;
            Key::Kept
        }
        _ => Key::Windows,
    }
}

impl WinE {
    /// `pressed` is called on that thread, and must return at once: all keys wait for it.
    pub fn start(pressed: impl Fn() + Send + 'static) -> Result<Self> {
        let (tx, begun) = sync_channel(1);
        let run = move || listen(Box::new(pressed), &tx);
        let thread = std::thread::Builder::new().name("files-win-e".into()).spawn(run)?;
        let id = begun.recv().map_err(|_| Error::empty())??;
        Ok(Self { id, thread: Some(thread) })
    }
}

impl Drop for WinE {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(pressed: Box<dyn Fn()>, begun: &SyncSender<Result<u32>>) {
    let mut message = MSG::default();
    // Makes the thread's queue, before anybody posts to it.
    let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
    HOOK.set(Some(Hook { pressed, held: false }));
    let hook = unsafe { GetModuleHandleW(None) }
        .and_then(|module| unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0) });
    let hook = match hook {
        Ok(hook) => hook,
        Err(error) => return drop(begun.send(Err(error))),
    };
    let _ = begun.send(Ok(unsafe { GetCurrentThreadId() }));
    // Windows calls the hook from in here.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
    let _ = unsafe { UnhookWindowsHookEx(hook) };
    HOOK.set(None);
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, about: LPARAM) -> LRESULT {
    // SAFETY: for this code Windows gives the KBDLLHOOKSTRUCT of the key.
    let key = (code == HC_ACTION as i32).then(|| unsafe { (*(about.0 as *const KBDLLHOOKSTRUCT)).vkCode });
    if key == Some(u32::from(VK_E.0)) && take(matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN)) {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, message, about) }
}

/// Whether E is kept from Windows.
fn take(down: bool) -> bool {
    let is = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
    let only_win = (is(VK_LWIN) || is(VK_RWIN)) && !is(VK_CONTROL) && !is(VK_MENU) && !is(VK_SHIFT);
    HOOK.with_borrow_mut(|hook| {
        let Some(hook) = hook else { return false };
        let key = judge(down, only_win, &mut hook.held);
        if key == Key::Shortcut {
            let input = |flags| {
                let ki = KEYBDINPUT { wVk: NOTHING, dwFlags: flags, ..Default::default() };
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
            };
            unsafe { SendInput(&[input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
            (hook.pressed)();
        }
        key != Key::Windows
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presses keys, which whoever sits at the PC would notice.
    #[test]
    #[ignore = "presses Win+E"]
    fn windows_does_not_hear_of_it() {
        let (tx, pressed) = std::sync::mpsc::channel();
        let hook = WinE::start(move || tx.send(()).unwrap()).unwrap();
        let key = |key, flags| {
            let ki = KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() };
            let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
            unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        };
        let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
        for (which, flags) in [(VK_LWIN, down), (VK_E, down), (VK_E, down), (VK_E, up), (VK_LWIN, up)] {
            key(which, flags);
        }
        assert!(pressed.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
        assert!(pressed.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "once");
        drop(hook);
    }

    #[test]
    fn only_win_and_e_alone_is_taken_and_only_once() {
        let mut held = false;
        let mut key = |down, only_win| judge(down, only_win, &mut held);
        assert_eq!([key(true, false), key(false, false)], [Key::Windows; 2], "an e in a text");
        // Held for a while, and Win let go of first.
        assert_eq!([key(true, true), key(true, true), key(true, false)], [Key::Shortcut, Key::Kept, Key::Kept]);
        assert_eq!([key(false, false), key(true, false)], [Key::Kept, Key::Windows]);
        assert_eq!(key(false, true), Key::Windows, "it was not kept, so Windows waits for its release");
    }
}
