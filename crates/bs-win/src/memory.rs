//! Process memory measurement (PrivateUsage / WorkingSet) and working-set trimming.

use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, K32EmptyWorkingSet, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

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

/// Milliseconds since this process was created by the OS (includes loader time before `main`).
pub fn ms_since_process_start() -> Option<f64> {
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all out-pointers are valid locals; the pseudo handle is always valid.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    let created = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    // FILETIME counts 100 ns ticks since 1601; the Unix epoch is 11_644_473_600 s later.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let now_ticks = (now.as_nanos() / 100) as u64 + 116_444_736_000_000_000;
    Some(now_ticks.saturating_sub(created) as f64 / 10_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_age_is_small_and_positive() {
        let age = ms_since_process_start().unwrap();
        assert!((0.0..600_000.0).contains(&age), "{age}");
    }

    #[test]
    fn current_is_nonzero_and_trim_runs() {
        let before = current();
        assert!(before.private_bytes > 0 && before.working_set_bytes > 0);
        trim();
        assert!(current().working_set_bytes <= before.working_set_bytes + (4 << 20));
    }
}
