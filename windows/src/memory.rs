//! How much memory a process has to itself.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::Result;

/// The private working set of the process `pid`, bytes: what Task Manager shows as "Memory". Before Windows 11 22H2 an error.
pub fn private_working_set(pid: u32) -> Result<usize> {
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        // SAFETY: Windows is told how large the structure is, and begins it like the shorter one.
        let asked = GetProcessMemoryInfo(process, (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(), size);
        let _ = CloseHandle(process);
        asked?;
    }
    Ok(memory.PrivateWorkingSetSize)
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_process_has_some() {
        let before = super::private_working_set(std::process::id()).unwrap();
        let held = vec![1u8; 64 << 20];
        let with = super::private_working_set(std::process::id()).unwrap();
        assert!(before > 100_000 && with > before + (32 << 20), "{before} {with}");
        drop(held);
        assert!(super::private_working_set(0).is_err());
    }
}
