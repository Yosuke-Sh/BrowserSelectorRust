//! Process memory measurement (PrivateUsage / WorkingSet) and working-set trimming.

use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, K32EmptyWorkingSet, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// (private bytes, working set bytes) of this process.
pub fn usage() -> (usize, usize) {
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: `c` is a valid, correctly sized PROCESS_MEMORY_COUNTERS_EX; the API accepts it
    // through a pointer to the smaller base struct (documented usage).
    unsafe {
        let _ = GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            c.cb,
        );
    }
    (c.PrivateUsage, c.WorkingSetSize)
}

/// Drops all pages from the working set (they are paged back in on demand).
pub fn trim_working_set() {
    // SAFETY: plain call with the current-process pseudo handle.
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}
