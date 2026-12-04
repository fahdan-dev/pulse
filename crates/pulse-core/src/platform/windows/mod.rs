//! Windows 10/11 collectors.

mod cpu;
mod disk;
mod memory;
mod network;
mod process;
mod util;

use crate::collectors::Collector;
use crate::error::CollectorResult;
use crate::model::SystemInfo;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

pub fn create_collector() -> CollectorResult<Collector> {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let system = SystemInfo {
        hostname: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "windows".to_string()),
        username: std::env::var("USERNAME").unwrap_or_default(),
        os_name: util::os_name(),
        logical_cores,
        uptime_secs: uptime_secs().unwrap_or(0),
    };
    Ok(Collector::new_with_collectors(
        system,
        Box::new(cpu::WindowsCpuCollector::new()),
        Box::new(memory::WindowsMemoryCollector::new()),
        Box::new(disk::WindowsDiskCollector::new()),
        Box::new(network::WindowsNetworkCollector::new()),
        Box::new(process::WindowsProcessCollector::new()),
    ))
}

pub fn uptime_secs() -> CollectorResult<u64> {
    // SAFETY: GetTickCount64 has no preconditions.
    Ok(unsafe { GetTickCount64() } / 1000)
}

#[cfg(test)]
mod tests {
    use crate::collectors::Collector;
    use std::thread::sleep;
    use std::time::Duration;

    #[test]
    fn end_to_end_snapshot_is_consistent() {
        let mut collector = Collector::new().expect("collectors");
        sleep(Duration::from_millis(180));
        let snapshot = collector.sample();
        assert!(snapshot.warnings.is_empty(), "warnings: {:?}", snapshot.warnings);
        assert!(snapshot.system.logical_cores >= 1);
        assert!(!snapshot.cpu.per_core.is_empty());
        assert_eq!(snapshot.cpu.per_core.len(), snapshot.system.logical_cores);
        assert!(snapshot.memory.total_bytes > 0);
        assert!(snapshot.memory.used_bytes <= snapshot.memory.total_bytes);
        assert!(!snapshot.disks.volumes.is_empty());
        assert!(!snapshot.processes.processes.is_empty());
        assert!(snapshot
            .processes
            .processes
            .iter()
            .any(|p| p.pid == std::process::id()));
        assert!((0.0..=100.0).contains(&snapshot.cpu.overall_usage));
    }
}
