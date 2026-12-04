use std::time::SystemTime;

/// One immutable sample of the whole machine.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub captured_at: SystemTime,
    pub system: SystemInfo,
    pub cpu: CpuStats,
    pub memory: MemoryStats,
    pub disks: DiskStats,
    pub network: NetworkStats,
    pub processes: ProcessStats,
    /// Non-fatal problems encountered while sampling.
    pub warnings: Vec<String>,
}

impl Snapshot {
    /// An empty snapshot, useful for tests and for the first UI frame.
    pub fn empty() -> Self {
        Self {
            captured_at: SystemTime::now(),
            system: SystemInfo::default(),
            cpu: CpuStats::default(),
            memory: MemoryStats::default(),
            disks: DiskStats::default(),
            network: NetworkStats::default(),
            processes: ProcessStats::default(),
            warnings: Vec::new(),
        }
    }
}

/// Static facts about the machine, collected once at startup.
#[derive(Debug, Clone, Default)]
pub struct SystemInfo {
    pub hostname: String,
    pub username: String,
    pub os_name: String,
    pub logical_cores: usize,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CpuStats {
    /// Total busy percentage, 0.0..=100.0.
    pub overall_usage: f32,
    /// Busy percentage for every logical core.
    pub per_core: Vec<f32>,
    pub user_percent: f32,
    pub system_percent: f32,
    pub idle_percent: f32,
}

impl CpuStats {
    /// Average of the per-core counters, or the overall counter when the
    /// platform does not expose per-core data.
    pub fn average_core_usage(&self) -> f32 {
        if self.per_core.is_empty() {
            return self.overall_usage;
        }
        self.per_core.iter().sum::<f32>() / self.per_core.len() as f32
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub usage_percent: f32,
    /// Commit charge (physical + page file), the number Windows calls "Committed".
    pub commit_total_bytes: u64,
    pub commit_used_bytes: u64,
    pub commit_percent: f32,
    /// Page file usage is included in the commit numbers; kept separately for the UI.
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

impl MemoryStats {
    pub fn from_windows(
        total_bytes: u64,
        available_bytes: u64,
        commit_total_bytes: u64,
        commit_available_bytes: u64,
    ) -> Self {
        let used_bytes = total_bytes.saturating_sub(available_bytes);
        let commit_used_bytes = commit_total_bytes.saturating_sub(commit_available_bytes);
        Self {
            total_bytes,
            available_bytes,
            used_bytes,
            usage_percent: percent(used_bytes, total_bytes),
            commit_total_bytes,
            commit_used_bytes,
            commit_percent: percent(commit_used_bytes, commit_total_bytes),
            swap_total_bytes: commit_total_bytes.saturating_sub(total_bytes),
            swap_used_bytes: commit_used_bytes.saturating_sub(used_bytes),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiskStats {
    pub volumes: Vec<VolumeStats>,
}

impl DiskStats {
    pub fn total_bytes(&self) -> u64 {
        self.volumes.iter().map(|v| v.total_bytes).sum()
    }

    pub fn used_bytes(&self) -> u64 {
        self.volumes.iter().map(|v| v.used_bytes).sum()
    }

    pub fn usage_percent(&self) -> f32 {
        percent(self.used_bytes(), self.total_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    RamDisk,
    Optical,
    Unknown,
}

impl DriveKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Removable => "removable",
            Self::Network => "network",
            Self::RamDisk => "ram",
            Self::Optical => "optical",
            Self::Unknown => "disk",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct VolumeStats {
    /// `C:` style mount point.
    pub mount: String,
    pub label: String,
    pub filesystem: String,
    pub kind: Option<DriveKind>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub usage_percent: f32,
}

impl VolumeStats {
    pub fn new(
        mount: impl Into<String>,
        label: impl Into<String>,
        filesystem: impl Into<String>,
        kind: DriveKind,
        total_bytes: u64,
        free_bytes: u64,
    ) -> Self {
        let used_bytes = total_bytes.saturating_sub(free_bytes);
        Self {
            mount: mount.into(),
            label: label.into(),
            filesystem: filesystem.into(),
            kind: Some(kind),
            total_bytes,
            free_bytes,
            used_bytes,
            usage_percent: percent(used_bytes, total_bytes),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct NetworkStats {
    pub interfaces: Vec<InterfaceStats>,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct InterfaceStats {
    pub name: String,
    pub description: String,
    pub is_up: bool,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub link_speed_bps: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessStats {
    pub processes: Vec<ProcessInfo>,
    pub total_threads: u32,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// CPU usage normalised across all logical cores (Task Manager style).
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    /// Share of physical memory used by the working set.
    pub memory_percent: f32,
    pub threads: u32,
    /// Kernel + user CPU time since process start.
    pub cpu_time_secs: f64,
}

/// `part / whole` as a percentage, guarding against division by zero.
pub fn percent(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 100.0).clamp(0.0, 100.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_handles_zero_denominator() {
        assert_eq!(percent(10, 0), 0.0);
        assert_eq!(percent(0, 100), 0.0);
        assert_eq!(percent(50, 100), 50.0);
    }

    #[test]
    fn memory_math_is_consistent() {
        let m = MemoryStats::from_windows(16_000, 4_000, 20_000, 2_000);
        assert_eq!(m.used_bytes, 12_000);
        assert_eq!(m.usage_percent, 75.0);
        assert_eq!(m.commit_used_bytes, 18_000);
        assert_eq!(m.swap_total_bytes, 4_000);
        assert_eq!(m.swap_used_bytes, 6_000);
    }

    #[test]
    fn volume_percent_never_exceeds_one_hundred() {
        let v = VolumeStats::new("C:", "System", "NTFS", DriveKind::Fixed, 100, 40);
        assert_eq!(v.used_bytes, 60);
        assert_eq!(v.usage_percent, 60.0);
        let v = VolumeStats::new("D:", "", "exFAT", DriveKind::Removable, 0, 0);
        assert_eq!(v.usage_percent, 0.0);
    }

    #[test]
    fn average_core_usage_falls_back_to_overall() {
        let mut cpu = CpuStats {
            overall_usage: 42.0,
            ..CpuStats::default()
        };
        assert_eq!(cpu.average_core_usage(), 42.0);
        cpu.per_core = vec![10.0, 30.0];
        assert_eq!(cpu.average_core_usage(), 20.0);
    }
}
