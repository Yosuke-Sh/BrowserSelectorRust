//! Process memory measurement (PrivateUsage / WorkingSet) and working-set trimming.

use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, K32EmptyWorkingSet, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Memory counters of this process, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryInfo {
    /// Committed private memory (`PrivateUsage`).
    pub private_bytes: usize,
    /// Resident pages (`WorkingSetSize`).
    pub working_set_bytes: usize,
}

/// Reads the counters of the current process (zeros if the call fails).
pub fn current() -> MemoryInfo {
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: `c` is a valid, correctly sized PROCESS_MEMORY_COUNTERS_EX; the API accepts it
    // through a pointer to the smaller base struct (documented usage).
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            c.cb,
        )
    };
    if ok.is_ok() {
        MemoryInfo {
            private_bytes: c.PrivateUsage,
            working_set_bytes: c.WorkingSetSize,
        }
    } else {
        MemoryInfo::default()
    }
}

/// Drops all pages from the working set (they are paged back in on demand).
pub fn trim() {
    // SAFETY: plain call with the current-process pseudo handle.
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_is_nonzero_and_trim_runs() {
        let before = current();
        assert!(before.private_bytes > 0 && before.working_set_bytes > 0);
        trim();
        assert!(current().working_set_bytes <= before.working_set_bytes + (4 << 20));
    }
}
