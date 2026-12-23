# Pulse Architecture

Pulse is split into two workspace crates so operating-system data collection never leaks into application state or terminal rendering:

```
+-------------------------------------------------------------------+
|                        crates/pulse (binary)                      |
|                                                                   |
|  main.rs (CLI + terminal guard + mpsc sampler thread)             |
|     ├── state.rs   (AppState, HistorySeries, filtering, sorting)  |
|     ├── config.rs  (TOML persistence, intervals, sort defaults)   |
|     ├── ui.rs      (Ratatui layout, graphs, tables, modals)       |
|     ├── report.rs  (--once plain-text report)                     |
|     └── demo.rs    (--demo synthetic snapshot generator)          |
+---------------------------------+---------------------------------+
                                  | Snapshot / Collector
                                  v
+-------------------------------------------------------------------+
|                     crates/pulse-core (library)                   |
|                                                                   |
|  model.rs      (Snapshot, CpuStats, MemoryStats, DiskStats, ...)  |
|  collectors.rs (CpuCollector, MemoryCollector, DiskCollector,     |
|                 NetworkCollector, ProcessCollector, Collector)    |
|  format.rs     (binary byte units, rates, uptime, percentages)    |
|  error.rs      (CollectError, CollectorResult)                    |
|  platform/                                                        |
|     ├── mod.rs (cfg-gated backend selection)                      |
|     └── windows/                                                  |
|           ├── cpu.rs     (GetSystemTimes + NtQuerySystemInfo)     |
|           ├── memory.rs  (GlobalMemoryStatusEx)                   |
|           ├── disk.rs    (GetLogicalDrives, GetDiskFreeSpaceExW)  |
|           ├── network.rs (GetIfTable2Ex, excludes filters/loop)   |
|           └── process.rs (Toolhelp32 + GetProcessTimes + PSAPI)   |
+-------------------------------------------------------------------+
```

## Design Boundaries

### 1. Platform Isolation (`pulse_core::platform`)

Every subsystem exposes a narrow trait in `crates/pulse-core/src/collectors.rs`:

- `CpuCollector`
- `MemoryCollector`
- `DiskCollector`
- `NetworkCollector`
- `ProcessCollector`

Only `crates/pulse-core/src/platform/mod.rs` knows which OS backend is compiled. Everything above `Collector` (`AppState`, `ui`, `report`, `config`) operates exclusively on plain Rust structs in `pulse_core::model`.

### 2. Adding Future Linux Support

Linux support is excluded from v1.0.0 by design. To add Linux in a future release:

1. Create `crates/pulse-core/src/platform/linux/` implementing the five collector traits using `/proc/stat`, `/proc/meminfo`, `statvfs` / `/proc/mounts`, `/proc/net/dev`, and `/proc/<pid>/{stat,statm}`.
2. Add `#[cfg(target_os = "linux")] mod linux;` and `create_collector()` / `uptime_secs()` wiring in `crates/pulse-core/src/platform/mod.rs`.
3. Retain `model.rs`, `AppState`, `config.rs`, and `ui.rs` unchanged.

### 3. Windows Collectors & Privilege Model

Pulse never requests `SeDebugPrivilege` or UAC elevation:

| Subsystem | Native API | Failure / Access Handling |
|---|---|---|
| CPU (overall) | `GetSystemTimes` | Delta over kernel, user, and idle `FILETIME` ticks |
| CPU (per-core) | `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` | Falls back cleanly if kernel buffer size changes (`STATUS_INFO_LENGTH_MISMATCH` retry loop) |
| Memory & Commit | `GlobalMemoryStatusEx` | Computes physical RAM, commit charge, and pagefile deltas safely with saturating arithmetic |
| Disks | `GetLogicalDrives`, `GetDriveTypeW`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW` | Skips disconnected/unready optical or removable drives; skips `DRIVE_REMOTE` so offline shares cannot stall polling |
| Network | `GetIfTable2Ex(MibIfTableNormal)` + `FreeMibTable` | Excludes loopback (`IF_TYPE_SOFTWARE_LOOPBACK`), tunnel (`IF_TYPE_TUNNEL`), down links, and `FilterInterface` rows to avoid double-counting packets |
| Processes | `CreateToolhelp32Snapshot`, `Process32FirstW`/`NextW`, `OpenProcess`, `GetProcessTimes`, `GetProcessMemoryInfo` | Uses `PROCESS_QUERY_LIMITED_INFORMATION` (falling back to `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` for working set); tracks process creation timestamps so recycled PIDs never corrupt CPU deltas; protected system processes degrade gracefully to `0 B` / `0.0%` |
| Uptime & OS | `GetTickCount64`, `RtlGetVersion` | Accurate build numbers (`Windows 11` build >= 22000) without an application manifest |

### 4. Separation of Polling and UI Rendering

In TUI mode (`crates/pulse/src/main.rs`), `Collector` lives on a dedicated `pulse-collector` worker thread communicating with the UI loop via `std::sync::mpsc` channels:

- **Worker thread** samples on the configured interval (`recv_timeout`) and sends `(Snapshot, Duration)` to the UI thread.
- **UI thread** polls Crossterm input every 40 ms, drains new snapshots into `AppState`, and redraws only when a snapshot, key event, or terminal resize marks the screen dirty.
- Interval changes (`+`/`-` or Settings) and `Space` resume/F5 refresh immediately wake the collector via `CollectorCmd` without waiting for a previous sleep to expire.
- A `TerminalGuard` plus custom panic hook guarantees raw mode and the alternate screen are always restored on exit or panic.

### 5. Allocation-Free Process Search

`AppState` owns the process list in sorted order and re-sorts it in place with `sort_unstable_by` whenever a snapshot arrives or sort settings change. `visible_processes()` returns a lazy iterator over that slice; filtering scans process names and stack-formatted PID digits with ASCII case-insensitive byte comparisons, requiring every whitespace-separated term to match. Selection, navigation, and rendering-by-reference do not clone the process list. A test-only counting global allocator in `state.rs` asserts zero allocations across matching, iteration, and selection.
