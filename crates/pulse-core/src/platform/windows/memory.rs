//! Physical memory and commit charge via `GlobalMemoryStatusEx`.

use crate::collectors::MemoryCollector;
use crate::error::{CollectError, CollectorResult};
use crate::model::MemoryStats;
use crate::platform::windows::util::last_error;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

#[derive(Default)]
pub struct WindowsMemoryCollector;

impl WindowsMemoryCollector {
    pub fn new() -> Self {
        Self
    }
}

impl MemoryCollector for WindowsMemoryCollector {
    fn collect(&mut self) -> CollectorResult<MemoryStats> {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            dwMemoryLoad: 0,
            ullTotalPhys: 0,
            ullAvailPhys: 0,
            ullTotalPageFile: 0,
            ullAvailPageFile: 0,
            ullTotalVirtual: 0,
            ullAvailVirtual: 0,
            ullAvailExtendedVirtual: 0,
        };
        // SAFETY: `status` is a valid MEMORYSTATUSEX with `dwLength` set.
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 {
            return Err(CollectError::api("GlobalMemoryStatusEx", last_error()));
        }
        if status.ullTotalPhys == 0 {
            return Err(CollectError::InvalidData("physical memory"));
        }
        Ok(MemoryStats::from_windows(
            status.ullTotalPhys,
            status.ullAvailPhys,
            status.ullTotalPageFile,
            status.ullAvailPageFile,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_plausible_memory() {
        let mut collector = WindowsMemoryCollector::new();
        let memory = collector.collect().expect("memory sample");
        assert!(memory.total_bytes > 512 * 1024 * 1024);
        assert!(memory.available_bytes <= memory.total_bytes);
        assert!((0.0..=100.0).contains(&memory.usage_percent));
        assert!(memory.commit_total_bytes >= memory.total_bytes);
    }
}
