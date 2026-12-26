//! Starting this program again as administrator, after Windows has asked the user, and the pipes to talk to it: it cannot
//! have a standard input and output from here.

use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_CANCELLED, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, HANDLE, HLOCAL, LocalFree,
    WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_NOWAIT, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, SetNamedPipeHandleState,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessId, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::access;
use crate::com::Com;

/// How often it is looked whether the other end is there.
const BEAT: Duration = Duration::from_millis(10);

/// A process started here.
pub struct Helper {
    process: OwnedHandle,
    id: u32,
}

impl Helper {
    /// This process itself, for tests.
    pub fn this() -> Self {
        // SAFETY: nothing is asked of the caller, and the copy is ours alone.
        let process = unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess().0) }.try_clone_to_owned();
        Self { process: process.expect("every process may have itself"), id: std::process::id() }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn is_over(&self) -> bool {
        unsafe { WaitForSingleObject(HANDLE(self.process.as_raw_handle()), 0) == WAIT_OBJECT_0 }
    }
}

/// Starts this program as administrator with `arguments`, which are plain words. Waits until the user has answered
/// Windows' question; None when the answer was no.
pub fn start(arguments: &str) -> io::Result<Option<Helper>> {
    let exe = HSTRING::from(std::env::current_exe()?.as_path());
    let arguments = HSTRING::from(arguments);
    let _com = Com::start();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        // Otherwise the question may only blink in the taskbar.
        hwnd: unsafe { GetForegroundWindow() },
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    match unsafe { ShellExecuteExW(&mut info) } {
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
        done => done.map_err(coded)?,
    }
    if info.hProcess.is_invalid() {
        return Err(io::ErrorKind::NotFound.into());
    }
    // SAFETY: Windows gave the handle to us alone.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    let id = unsafe { GetProcessId(info.hProcess) };
    Ok(Some(Helper { process, id }))
}

fn coded(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xFFFF)
}

/// This process's end of a pipe that is used one way. Only this user and administrators can open the other end, only from this
/// PC, and only one can.
pub struct End(OwnedHandle);

/// A name that nobody can guess, for two pipes.
pub fn name() -> String {
    // Seeded by Windows.
    let part = |salt: u8| RandomState::new().hash_one(salt);
    format!(r"\\.\pipe\MochiFiles-{}-{:016x}{:016x}", std::process::id(), part(0), part(1))
}

impl End {
    pub fn new(name: &str) -> io::Result<Self> {
        let mut user = PWSTR::null();
        let token = access::User::this().ok_or(io::ErrorKind::PermissionDenied)?;
        // SAFETY: the string is ended by a 0, and freed once it was copied.
        let user = unsafe {
            ConvertSidToStringSidW(token.sid(), &mut user).map_err(coded)?;
            let text = user.to_string();
            LocalFree(Some(HLOCAL(user.0.cast())));
            text.map_err(io::Error::other)?
        };
        let allowed = HSTRING::from(format!("D:P(A;;GA;;;{user})(A;;GA;;;BA)"));
        let mut all = PSECURITY_DESCRIPTOR::default();
        // SAFETY: what is made here is freed below, once the pipe has it.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&allowed, SDDL_REVISION_1, &mut all, None) }
            .map_err(coded)?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: all.0,
            bInheritHandle: false.into(),
        };
        // It does not wait for the other end, so that one that never comes holds up nobody.
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // Both ways, though it is used for one: an end that only reads may not change how it waits.
        let flags = PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let pipe = unsafe { CreateNamedPipeW(&HSTRING::from(name), flags, mode, 1, 65536, 65536, 0, Some(&security)) };
        let error = io::Error::last_os_error();
        unsafe { LocalFree(Some(HLOCAL(all.0))) };
        if pipe.is_invalid() {
            return Err(error);
        }
        // SAFETY: CreateNamedPipeW succeeded, so the handle is open and owned by nobody else.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(pipe.0) }))
    }

    /// Waits until the process `id` has opened the other end, or `over` says that it never will.
    pub fn wait_for(self, id: u32, over: &dyn Fn() -> bool) -> io::Result<File> {
        let pipe = HANDLE(self.0.as_raw_handle());
        loop {
            match unsafe { ConnectNamedPipe(pipe, None) } {
                Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => break,
                // It was there, and has gone again.
                Err(error) if error.code() == ERROR_NO_DATA.to_hresult() => return Err(coded(error)),
                Err(error) if error.code() != ERROR_PIPE_LISTENING.to_hresult() => return Err(coded(error)),
                _ if over() => return Err(io::ErrorKind::NotConnected.into()),
                _ => std::thread::sleep(BEAT),
            }
        }
        let mut other = 0;
        unsafe { GetNamedPipeClientProcessId(pipe, &mut other) }.map_err(coded)?;
        if other != id {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mode = PIPE_READMODE_BYTE | PIPE_WAIT;
        unsafe { SetNamedPipeHandleState(pipe, Some(&mode), None, None) }.map_err(coded)?;
        Ok(self.0.into())
    }
}

/// Opens the other end of the pipe `name`; `writes` when it is for writing here.
pub fn open(name: &str, writes: bool) -> io::Result<File> {
    // Whoever has made it may know who is here, but not act as that.
    OpenOptions::new().read(!writes).write(writes).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn only_the_process_meant_can_be_at_the_other_end() {
        let name = name();
        assert_ne!(name, super::name());
        let ours = std::process::id();
        for (writes, id, right) in [(true, ours, true), (false, ours, true), (true, ours + 1, false)] {
            let end = End::new(&name).unwrap();
            assert!(End::new(&name).is_err(), "nobody can put another one in its place");
            let there = name.clone();
            let other = std::thread::spawn(move || {
                std::thread::sleep(3 * BEAT);
                let mut other = open(&there, !writes).unwrap();
                let mut heard = [0; 5];
                if writes {
                    let _ = other.read_exact(&mut heard);
                } else {
                    other.write_all(b"hello").unwrap();
                    // Whoever hangs up before anybody looks was never there.
                    std::thread::sleep(10 * BEAT);
                }
                heard
            });
            let mut mine = match end.wait_for(id, &|| false) {
                Ok(mine) => mine,
                Err(_) => {
                    assert!(!right);
                    continue;
                }
            };
            assert!(right);
            if writes {
                mine.write_all(b"hello").unwrap();
                assert_eq!(&other.join().unwrap(), b"hello");
            } else {
                let mut heard = Vec::new();
                mine.read_to_end(&mut heard).unwrap();
                assert_eq!(heard, b"hello");
            }
        }
        let end = End::new(&name).unwrap();
        assert_eq!(end.wait_for(ours, &|| true).unwrap_err().kind(), io::ErrorKind::NotConnected);
    }
}
