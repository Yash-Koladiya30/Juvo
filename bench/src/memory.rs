//! Peak memory of this process. Run one model per process so peaks do not mix.

/// Peak memory in bytes, or `None` when the OS will not say.
#[cfg(target_os = "macos")]
pub fn peak_bytes() -> Option<u64> {
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: a zeroed, correctly sized struct for the requested flavor.
    let r = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            (&mut info as *mut libc::rusage_info_v4).cast(),
        )
    };
    // The footprint covers GPU buffers; resident size covers mapped model files.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: valid out pointer. `ru_maxrss` is in bytes on macOS.
    let u = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    let footprint = (r == 0).then_some(info.ri_lifetime_max_phys_footprint);
    let resident = (u == 0).then_some(usage.ru_maxrss as u64);
    footprint.max(resident)
}

/// Peak memory in bytes, or `None` when the OS will not say.
#[cfg(target_os = "windows")]
pub fn peak_bytes() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: correctly sized struct for the current process.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) }.ok()?;
    Some(c.PeakWorkingSetSize as u64)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn peak_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn peak_is_plausible() {
        let b = super::peak_bytes().expect("supported OS");
        assert!(b > 1024 * 1024, "{b}");
    }
}
