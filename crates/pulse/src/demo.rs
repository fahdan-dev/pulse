//! Deterministic synthetic telemetry used by `--demo` and UI tests.

use pulse_core::model::{
    percent, CpuStats, DiskStats, DriveKind, InterfaceStats, MemoryStats, NetworkStats,
    ProcessInfo, ProcessStats, Snapshot, SystemInfo, VolumeStats,
};
use std::time::SystemTime;

pub struct DemoSampler {
    tick: u64,
    rx_total: u64,
    tx_total: u64,
}

impl Default for DemoSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoSampler {
    pub fn new() -> Self {
        Self {
            tick: 0,
            rx_total: 2_540_000_000,
            tx_total: 342_000_000,
        }
    }

    pub fn next_snapshot(&mut self) -> Snapshot {
        self.tick = self.tick.saturating_add(1);
        let t = self.tick as f64 * 0.45;

        let mut per_core = Vec::with_capacity(8);
        for core in 0..8 {
            let phase = t + core as f64 * 0.7;
            let val = 18.0 + 16.0 * (phase.sin() * 0.5 + 0.5) + (core as f64 % 3.0) * 6.0;
            per_core.push((val as f32).clamp(2.0, 96.0));
        }
        let overall = per_core.iter().sum::<f32>() / per_core.len() as f32;
        let user = (overall * 0.72).clamp(0.0, 100.0);
        let system = (overall - user).clamp(0.0, 100.0);
        let idle = (100.0 - overall).clamp(0.0, 100.0);

        let total_mem = 16 * 1024 * 1024 * 1024u64;
        let used_mem = ((9.4 + 0.35 * (t * 0.5).sin()) * 1024.0 * 1024.0 * 1024.0) as u64;
        let avail_mem = total_mem.saturating_sub(used_mem);
        let commit_total = 24 * 1024 * 1024 * 1024u64;
        let commit_used = used_mem + 2 * 1024 * 1024 * 1024;
        let memory = MemoryStats::from_windows(
            total_mem,
            avail_mem,
            commit_total,
            commit_total.saturating_sub(commit_used),
        );

        let rx_rate = 1_450_000.0 + 950_000.0 * (t * 0.8).sin().abs();
        let tx_rate = 240_000.0 + 180_000.0 * (t * 1.1).cos().abs();
        self.rx_total = self.rx_total.saturating_add(rx_rate as u64);
        self.tx_total = self.tx_total.saturating_add(tx_rate as u64);

        let processes = vec![
            ProcessInfo {
                pid: 14820,
                name: "rust-analyzer.exe".into(),
                cpu_percent: (8.4 + 3.2 * t.sin().abs()) as f32,
                memory_bytes: 1_120 * 1024 * 1024,
                memory_percent: percent(1_120 * 1024 * 1024, total_mem),
                threads: 24,
                cpu_time_secs: 184.2 + self.tick as f64 * 0.25,
            },
            ProcessInfo {
                pid: 9312,
                name: "msedge.exe".into(),
                cpu_percent: (5.2 + 2.1 * (t * 0.7).cos().abs()) as f32,
                memory_bytes: 1_840 * 1024 * 1024,
                memory_percent: percent(1_840 * 1024 * 1024, total_mem),
                threads: 48,
                cpu_time_secs: 412.7 + self.tick as f64 * 0.14,
            },
            ProcessInfo {
                pid: 4416,
                name: "Code.exe".into(),
                cpu_percent: (3.8 + 1.5 * (t * 0.9).sin().abs()) as f32,
                memory_bytes: 940 * 1024 * 1024,
                memory_percent: percent(940 * 1024 * 1024, total_mem),
                threads: 31,
                cpu_time_secs: 295.0 + self.tick as f64 * 0.10,
            },
            ProcessInfo {
                pid: 11240,
                name: "WindowsTerminal.exe".into(),
                cpu_percent: 1.4,
                memory_bytes: 142 * 1024 * 1024,
                memory_percent: percent(142 * 1024 * 1024, total_mem),
                threads: 12,
                cpu_time_secs: 38.6,
            },
            ProcessInfo {
                pid: 2840,
                name: "svchost.exe".into(),
                cpu_percent: 0.9,
                memory_bytes: 118 * 1024 * 1024,
                memory_percent: percent(118 * 1024 * 1024, total_mem),
                threads: 22,
                cpu_time_secs: 92.4,
            },
            ProcessInfo {
                pid: 7180,
                name: "explorer.exe".into(),
                cpu_percent: 0.7,
                memory_bytes: 215 * 1024 * 1024,
                memory_percent: percent(215 * 1024 * 1024, total_mem),
                threads: 41,
                cpu_time_secs: 64.1,
            },
            ProcessInfo {
                pid: 1892,
                name: "dwm.exe".into(),
                cpu_percent: 0.6,
                memory_bytes: 164 * 1024 * 1024,
                memory_percent: percent(164 * 1024 * 1024, total_mem),
                threads: 16,
                cpu_time_secs: 148.9,
            },
            ProcessInfo {
                pid: 16210,
                name: "pulse.exe".into(),
                cpu_percent: 0.2,
                memory_bytes: 8 * 1024 * 1024,
                memory_percent: percent(8 * 1024 * 1024, total_mem),
                threads: 2,
                cpu_time_secs: 1.8,
            },
        ];

        Snapshot {
            captured_at: SystemTime::now(),
            system: SystemInfo {
                hostname: "WORKSTATION".into(),
                username: "developer".into(),
                os_name: "Windows 11 (build 26100)".into(),
                logical_cores: 8,
                uptime_secs: 3 * 86_400 + 7 * 3_600 + 24 * 60 + self.tick,
            },
            cpu: CpuStats {
                overall_usage: overall,
                per_core,
                user_percent: user,
                system_percent: system,
                idle_percent: idle,
            },
            memory,
            disks: DiskStats {
                volumes: vec![
                    VolumeStats::new(
                        "C:",
                        "System",
                        "NTFS",
                        DriveKind::Fixed,
                        512 * 1024 * 1024 * 1024,
                        196 * 1024 * 1024 * 1024,
                    ),
                    VolumeStats::new(
                        "D:",
                        "Projects",
                        "NTFS",
                        DriveKind::Fixed,
                        1024 * 1024 * 1024 * 1024,
                        612 * 1024 * 1024 * 1024,
                    ),
                ],
            },
            network: NetworkStats {
                interfaces: vec![InterfaceStats {
                    name: "Wi-Fi".into(),
                    description: "Wi-Fi 6 802.11ax PCIe Adapter".into(),
                    is_up: true,
                    rx_bytes: self.rx_total,
                    tx_bytes: self.tx_total,
                    link_speed_bps: 650_000_000,
                }],
                rx_bytes_per_sec: rx_rate,
                tx_bytes_per_sec: tx_rate,
                total_rx_bytes: self.rx_total,
                total_tx_bytes: self.tx_total,
            },
            processes: ProcessStats {
                total_threads: processes.iter().map(|p| p.threads).sum(),
                processes,
            },
            warnings: Vec::new(),
        }
    }
}
