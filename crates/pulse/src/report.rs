//! Plain-text system report for `--once` mode.

use crate::config::SortColumn;
use pulse_core::format;
use pulse_core::model::Snapshot;
use std::fmt::Write;

pub fn render_once_report(snapshot: &Snapshot, sort_by: SortColumn, limit: usize) -> String {
    let mut out = String::new();

    let _ = writeln!(
        out,
        "pulse {} | {} ({}) | {} cores | up {}",
        env!("CARGO_PKG_VERSION"),
        snapshot.system.hostname,
        snapshot.system.os_name,
        snapshot.system.logical_cores,
        format::uptime(snapshot.system.uptime_secs),
    );
    let _ = writeln!(out, "{}", "-".repeat(78));

    let _ = writeln!(
        out,
        "CPU     : {:>5}  (user {}, sys {}, idle {})",
        format::percent(snapshot.cpu.overall_usage),
        format::percent(snapshot.cpu.user_percent),
        format::percent(snapshot.cpu.system_percent),
        format::percent(snapshot.cpu.idle_percent),
    );
    if !snapshot.cpu.per_core.is_empty() {
        let cores: Vec<String> = snapshot
            .cpu
            .per_core
            .iter()
            .enumerate()
            .map(|(i, v)| format!("C{i:02}:{}", format::percent(*v)))
            .collect();
        let _ = writeln!(out, "Cores   : {}", cores.join("  "));
    }

    let _ = writeln!(
        out,
        "Memory  : {} / {} ({}) | avail {}",
        format::bytes(snapshot.memory.used_bytes),
        format::bytes(snapshot.memory.total_bytes),
        format::percent(snapshot.memory.usage_percent),
        format::bytes(snapshot.memory.available_bytes),
    );
    let _ = writeln!(
        out,
        "Commit  : {} / {} ({}) | pagefile {} / {}",
        format::bytes(snapshot.memory.commit_used_bytes),
        format::bytes(snapshot.memory.commit_total_bytes),
        format::percent(snapshot.memory.commit_percent),
        format::bytes(snapshot.memory.swap_used_bytes),
        format::bytes(snapshot.memory.swap_total_bytes),
    );

    if snapshot.disks.volumes.is_empty() {
        let _ = writeln!(out, "Disks   : none");
    } else {
        for (idx, vol) in snapshot.disks.volumes.iter().enumerate() {
            let prefix = if idx == 0 { "Disks   :" } else { "         " };
            let label = if vol.label.is_empty() {
                vol.kind.map(|k| k.label()).unwrap_or("disk")
            } else {
                vol.label.as_str()
            };
            let _ = writeln!(
                out,
                "{prefix} {} ({}, {})  {} / {} ({})",
                vol.mount,
                label,
                if vol.filesystem.is_empty() {
                    "—"
                } else {
                    vol.filesystem.as_str()
                },
                format::bytes(vol.used_bytes),
                format::bytes(vol.total_bytes),
                format::percent(vol.usage_percent),
            );
        }
    }

    let _ = writeln!(
        out,
        "Network : RX {}  TX {}  (total RX {}, TX {})",
        format::rate(snapshot.network.rx_bytes_per_sec),
        format::rate(snapshot.network.tx_bytes_per_sec),
        format::bytes(snapshot.network.total_rx_bytes),
        format::bytes(snapshot.network.total_tx_bytes),
    );
    for iface in &snapshot.network.interfaces {
        let _ = writeln!(
            out,
            "          {} [{}] ({})",
            iface.name,
            format::bitrate(iface.link_speed_bps),
            iface.description,
        );
    }

    let mut procs = snapshot.processes.processes.clone();
    procs.sort_by(|a, b| {
        let ord = match sort_by {
            SortColumn::Cpu => b
                .cpu_percent
                .total_cmp(&a.cpu_percent)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes)),
            SortColumn::Memory => b
                .memory_bytes
                .cmp(&a.memory_bytes)
                .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent)),
            SortColumn::Pid => a.pid.cmp(&b.pid),
            SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortColumn::Threads => b.threads.cmp(&a.threads),
            SortColumn::Time => b.cpu_time_secs.total_cmp(&a.cpu_time_secs),
        };
        ord.then_with(|| a.pid.cmp(&b.pid))
    });

    let _ = writeln!(
        out,
        "\nTop {} of {} processes ({} threads) sorted by {}:",
        limit.min(procs.len()),
        procs.len(),
        snapshot.processes.total_threads,
        sort_by.label(),
    );
    let _ = writeln!(
        out,
        "{:>7}  {:<28}  {:>6}  {:>10}  {:>6}  {:>5}",
        "PID", "NAME", "CPU%", "MEM", "MEM%", "THR"
    );
    for proc_info in procs.into_iter().take(limit) {
        let _ = writeln!(
            out,
            "{:>7}  {:<28}  {:>6}  {:>10}  {:>6}  {:>5}",
            proc_info.pid,
            format::truncate(&proc_info.name, 28),
            format::percent(proc_info.cpu_percent),
            format::bytes(proc_info.memory_bytes),
            format::percent(proc_info.memory_percent),
            proc_info.threads,
        );
    }

    if !snapshot.warnings.is_empty() {
        let _ = writeln!(out, "\nWarnings: {}", snapshot.warnings.join("; "));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::DemoSampler;

    #[test]
    fn renders_non_empty_report() {
        let mut demo = DemoSampler::new();
        let snap = demo.next_snapshot();
        let text = render_once_report(&snap, SortColumn::Cpu, 5);
        assert!(text.contains("CPU     :"));
        assert!(text.contains("Memory  :"));
        assert!(text.contains("Disks   :"));
        assert!(text.contains("Network :"));
        assert!(text.contains("rust-analyzer.exe"));
    }
}
