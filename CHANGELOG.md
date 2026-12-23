# Changelog

All notable changes to pulse are documented here.

## [Unreleased]

## [1.1.0] - 2026-12-23

### Added

- Interactive winutil-style PowerShell installer (`install.ps1`) with a menu, silent install/update/uninstall, user `PATH` setup, Start Menu and Desktop shortcuts, checksum-verified downloads, status reporting, and CI syntax validation.

### Changed

- Process matching, sorting, and selection now avoid heap allocations: the snapshot is sorted in place, `visible_processes()` is a lazy iterator, and PID digits are matched from a stack buffer instead of formatted strings.
- Process search now matches space-separated terms as a case-insensitive AND search against process names or PID substrings, jumps to the first match when searching hides the selected PID, and shows an empty state when nothing matches. The UI label is now **Search**.
- The process table renders visible rows by reference instead of cloning every process each frame.
- Updated the LICENSE copyright holder.

## [1.0.0] - 2026-12-05

### Added

- Native Windows collectors for CPU, memory, disks, network, and processes using `GetSystemTimes`, `NtQuerySystemInformation`, `GlobalMemoryStatusEx`, `GetLogicalDrives`, `GetDiskFreeSpaceExW`, `GetIfTable2Ex`, Toolhelp32, `GetProcessTimes`, and `GetProcessMemoryInfo`.
- Per-logical-core CPU utilization, overall user/system/idle breakdown, and rolling CPU sparkline history.
- Physical RAM, available memory, commit charge, and pagefile monitoring with history graphs.
- Local volume enumeration with labels, filesystems, capacity bars, and usage percentages.
- Network RX/TX throughput, dual sparklines, cumulative counters, link speeds, and filtering of loopback, tunnel, and NDIS filter interfaces.
- Process table with CPU%, memory, PID, name, thread count, CPU time, sorting, reverse sorting, substring filtering, and a Process Inspector dialog.
- Ratatui dashboard with live-updating panels, per-core bars/compact grid, settings, and help overlays.
- Background collector thread with configurable polling (`250 ms`–`10,000 ms`), pause/resume, and force refresh.
- TOML configuration persistence at `%APPDATA%\pulse\config.toml`.
- `--once`, `--demo`, `--benchmark`, `--interval`, `--sort`, and `--config` CLI modes.
- PowerShell launcher, profile function installer, and Desktop shortcut installer.
- Automated tests for calculations, collectors, state management, rendering, configuration, and CLI behavior.
- Windows CI workflow, architecture documentation, screenshots, and MIT license.

### Validation

- Release binary: `1,185,792` bytes (`1.13 MiB`).
- Collector latency (5 subsystems): `9.62 ms` min, `11.23 ms` avg, `12.07 ms` p95 on Windows 11 build 26300 with 8 logical cores.
- Memory footprint: `5.49 MiB` peak working set.
- Self CPU overhead: `0.5%` average at 250 ms polling; about `0.1%` at the default 1000 ms interval.
- Cross-checked memory, CPU, volumes, interface counters, and process working sets against Windows CIM, `Get-Volume`, `Get-NetAdapterStatistics`, and `Get-Process`.

### Known Limitations

- Linux support is intentionally excluded from 1.0.0; collectors are isolated behind shared traits for a future backend.
- Protected system processes may report `0 B` memory and `0%` CPU without elevation.
- Mapped network drives are skipped to prevent offline shares from stalling the sampler.
