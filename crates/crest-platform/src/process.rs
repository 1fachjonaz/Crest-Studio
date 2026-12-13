//! Memory use of the running Crest process — shown in the status bar and
//! used for every RAM number we publish.

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// Physical RAM currently mapped for the process (Task Manager:
    /// "Arbeitssatz"). Includes shared pages such as system DLLs.
    pub working_set: u64,
    /// Memory only this process uses (Task Manager: "Arbeitsspeicher
    /// (privater Arbeitssatz)" / commit charge). The number to compare.
    pub private: u64,
}

#[cfg(windows)]
pub fn memory() -> Result<Memory> {
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        )?;
    }
    Ok(Memory {
        working_set: c.WorkingSetSize as u64,
        private: c.PrivateUsage as u64,
    })
}

#[cfg(target_os = "linux")]
pub fn memory() -> Result<Memory> {
    let s = std::fs::read_to_string("/proc/self/status")
        .map_err(|e| crate::PlatformError::Os(e.to_string()))?;
    let field = |name: &str| -> u64 {
        s.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024
    };
    Ok(Memory {
        working_set: field("VmRSS:"),
        private: field("RssAnon:"),
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn memory() -> Result<Memory> {
    Err(crate::PlatformError::Unsupported)
}

#[cfg(test)]
mod tests {
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn reports_nonzero_memory() {
        let m = super::memory().unwrap();
        assert!(m.working_set > 0);
        assert!(m.private > 0);
    }
}
