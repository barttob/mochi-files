//! COM for a thread that calls the shell.

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

/// A single-threaded apartment, which shell extensions expect, while it lives.
pub(crate) struct Com(bool);

impl Com {
    pub(crate) fn start() -> Self {
        // A failure means that the thread is in another apartment already, and must not be balanced.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}
