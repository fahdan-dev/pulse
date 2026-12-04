//! Shared collector interfaces and the facade used by the UI.
//!
//! Every subsystem is a trait so a future Linux backend can be dropped in
//! without touching application state or rendering code.

use crate::error::CollectorResult;
use crate::model::{CpuStats, DiskStats, MemoryStats, NetworkStats, ProcessStats, Snapshot, SystemInfo};
use std::time::Instant;

pub trait CpuCollector: Send {
    fn collect(&mut self) -> CollectorResult<CpuStats>;
}

pub trait MemoryCollector: Send {
    fn collect(&mut self) -> CollectorResult<MemoryStats>;
}

pub trait DiskCollector: Send {
    fn collect(&mut self) -> CollectorResult<DiskStats>;
}

pub trait NetworkCollector: Send {
    fn collect(&mut self) -> CollectorResult<NetworkStats>;
}

pub trait ProcessCollector: Send {
    fn collect(&mut self, memory_total_bytes: u64) -> CollectorResult<ProcessStats>;
}

/// All collectors for the current platform.
pub struct Collector {
    pub system: SystemInfo,
    cpu: Box<dyn CpuCollector>,
    memory: Box<dyn MemoryCollector>,
    disk: Box<dyn DiskCollector>,
    network: Box<dyn NetworkCollector>,
    process: Box<dyn ProcessCollector>,
}

impl Collector {
    /// Create collectors for the host platform and prime rate-based counters.
    ///
    /// The first call to [`Collector::sample`] warms up counters, so CPU and
    /// network rates are meaningful from the second sample onward.
    pub fn new() -> CollectorResult<Self> {
        let mut collector = crate::platform::create_collector()?;
        // Prime delta-based collectors; failures here are non-fatal because
        // `sample` will surface persistent problems.
        let _ = collector.cpu.collect();
        let _ = collector.network.collect();
        let _ = collector.process.collect(0);
        collector.system.uptime_secs = crate::platform::uptime_secs().unwrap_or(0);
        Ok(collector)
    }

    /// Assemble a collector from platform implementations.
    pub(crate) fn new_with_collectors(
        system: SystemInfo,
        cpu: Box<dyn CpuCollector>,
        memory: Box<dyn MemoryCollector>,
        disk: Box<dyn DiskCollector>,
        network: Box<dyn NetworkCollector>,
        process: Box<dyn ProcessCollector>,
    ) -> Self {
        Self {
            system,
            cpu,
            memory,
            disk,
            network,
            process,
        }
    }

    pub fn system(&self) -> &SystemInfo {
        &self.system
    }

    /// Sample every subsystem. Individual failures are reported as warnings so
    /// one broken collector never takes down the dashboard.
    pub fn sample(&mut self) -> Snapshot {
        let started = Instant::now();
        let mut warnings = Vec::new();

        let memory = match self.memory.collect() {
            Ok(m) => m,
            Err(err) => {
                warnings.push(format!("memory: {err}"));
                MemoryStats::default()
            }
        };

        let cpu = match self.cpu.collect() {
            Ok(c) => c,
            Err(err) => {
                warnings.push(format!("cpu: {err}"));
                CpuStats::default()
            }
        };

        let disks = match self.disk.collect() {
            Ok(d) => d,
            Err(err) => {
                warnings.push(format!("disk: {err}"));
                DiskStats::default()
            }
        };

        let network = match self.network.collect() {
            Ok(n) => n,
            Err(err) => {
                warnings.push(format!("network: {err}"));
                NetworkStats::default()
            }
        };

        let processes = match self.process.collect(memory.total_bytes) {
            Ok(p) => p,
            Err(err) => {
                warnings.push(format!("processes: {err}"));
                ProcessStats::default()
            }
        };

        self.system.uptime_secs = crate::platform::uptime_secs().unwrap_or(self.system.uptime_secs);
        let _ = started;

        Snapshot {
            captured_at: std::time::SystemTime::now(),
            system: self.system.clone(),
            cpu,
            memory,
            disks,
            network,
            processes,
            warnings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    struct FakeCpu;
    impl CpuCollector for FakeCpu {
        fn collect(&mut self) -> CollectorResult<CpuStats> {
            Ok(CpuStats {
                overall_usage: 12.0,
                per_core: vec![10.0, 14.0],
                ..CpuStats::default()
            })
        }
    }
    struct FakeMemory;
    impl MemoryCollector for FakeMemory {
        fn collect(&mut self) -> CollectorResult<MemoryStats> {
            Ok(MemoryStats::from_windows(1000, 250, 1200, 200))
        }
    }
    struct FakeDisk;
    impl DiskCollector for FakeDisk {
        fn collect(&mut self) -> CollectorResult<DiskStats> {
            Ok(DiskStats::default())
        }
    }
    struct FakeNet;
    impl NetworkCollector for FakeNet {
        fn collect(&mut self) -> CollectorResult<NetworkStats> {
            Ok(NetworkStats::default())
        }
    }
    struct FakeProcess;
    impl ProcessCollector for FakeProcess {
        fn collect(&mut self, total: u64) -> CollectorResult<ProcessStats> {
            assert_eq!(total, 1000);
            Ok(ProcessStats::default())
        }
    }

    #[test]
    fn facade_samples_all_collectors() {
        let mut c = Collector {
            system: SystemInfo::default(),
            cpu: Box::new(FakeCpu),
            memory: Box::new(FakeMemory),
            disk: Box::new(FakeDisk),
            network: Box::new(FakeNet),
            process: Box::new(FakeProcess),
        };
        let s = c.sample();
        assert_eq!(s.cpu.overall_usage, 12.0);
        assert_eq!(s.memory.used_bytes, 750);
        assert!(s.warnings.is_empty());
    }
}
