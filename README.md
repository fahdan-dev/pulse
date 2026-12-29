# pulse

[![CI](https://github.com/fahdan-dev/pulse/actions/workflows/ci.yml/badge.svg)](https://github.com/fahdan-dev/pulse/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/fahdan-dev/pulse)](https://github.com/fahdan-dev/pulse/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A fast, lightweight terminal system monitor written in Rust using Ratatui, Crossterm, and native Windows APIs — zero external runtime dependencies and no administrator privileges required.

![Pulse Dashboard](docs/screenshots/dashboard.svg)

## Features

- **CPU Telemetry**: Overall utilization (`user` / `sys` / `idle`), live sparkline history, and per-logical-core bars or compact grid (`v` to toggle).
- **Memory & Commit**: Physical RAM usage, available memory, history sparkline, commit charge, and pagefile usage.
- **Disk Volumes**: Logical drive enumeration with filesystem, volume label, capacity bars, and free/used totals.
- **Network Throughput**: Live `RX` / `TX` byte rates, dual throughput sparklines, cumulative counters, and active interface link speeds (loopback and NDIS filter sublayers excluded for Task Manager-accurate totals).
- **Process Table & Inspector**: Live process list sorted by `CPU%`, `MEM`, `PID`, `NAME`, `THR`, or `TIME`, allocation-free case-insensitive search (`/`) with space-separated AND terms matched against process names or PIDs, first-match selection while typing, PID-anchored selection across refreshes, and an inline Process Inspector (`Enter`).
- **Configurable & Low Overhead**: Background collector thread decoupled from UI rendering, configurable polling (`250 ms` – `10,000 ms`), and persistent TOML settings (`%APPDATA%\pulse\config.toml`).

## Screenshots

### Live Windows 11 Telemetry
![Live Windows 11 Telemetry](docs/screenshots/dashboard-live.svg)

### Process Inspector & Settings
| Process Inspector (`Enter`) | Settings (`s`) |
|---|---|
| ![Process Inspector](docs/screenshots/process-inspector.svg) | ![Settings](docs/screenshots/settings.svg) |

## Installation

### Option 1: One-Line Installer (Recommended)

Run in PowerShell or Windows Terminal (no administrator rights required):

```powershell
irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1 | iex
```

This opens an interactive installer menu where you can install/update `pulse`, add it to your user `PATH`, create Start Menu / Desktop shortcuts, check status, launch `pulse`, or uninstall cleanly.

**Non-interactive install / update / uninstall:**

```powershell
# Install silently (adds %LOCALAPPDATA%\pulse to user PATH + Start Menu shortcut)
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1))) -Action install -Quiet

# Install with a Desktop shortcut
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1))) -Action install -DesktopShortcut

# Uninstall cleanly
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/fahdan-dev/pulse/main/install.ps1))) -Action uninstall -Force
```

The installer verifies the release download against `pulse.exe.sha256` before installing to `%LOCALAPPDATA%\pulse\pulse.exe`.

### Option 2: Direct Binary Download

Download the latest release from GitHub:

**[Download pulse.exe v1.1.0](https://github.com/fahdan-dev/pulse/releases/download/v1.1.0/pulse.exe)**

SHA-256: `ae08f4a9c494300122b9f99137e87948792efe2efdc6e3e5ec14a627e7810a10`

Verify the download in PowerShell:

```powershell
Get-FileHash .\pulse.exe -Algorithm SHA256
```

Or use the copy included in the repository:

- `dist/pulse.exe` (also built at `target/release/pulse.exe`)

Run directly from PowerShell or Windows Terminal:

```powershell
.\dist\pulse.exe
```

### Option 3: Build from Source

Requires Rust `1.82+` on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`):

```powershell
git clone https://github.com/fahdan-dev/pulse.git
cd pulse
cargo build --release
.\target\release\pulse.exe
```

Run `--demo` if you want to preview the UI with animated synthetic data:

```powershell
.\target\release\pulse.exe --demo
```

### Optional: Local Repo PowerShell Shortcut

If you cloned the repository and want `pulse` wired directly to `dist\pulse.exe`:

```powershell
.\scripts\install-shortcut.ps1
pulse
```

## CLI Usage

```text
pulse [OPTIONS]

OPTIONS:
    --once                 Sample once and print a plain-text summary
    --demo                 Run with synthetic telemetry instead of live OS APIs
    --benchmark [N]        Measure sampler latency and self-overhead over N samples
    -i, --interval <MS>    Polling interval in milliseconds (250..=10000)
    -s, --sort <COL>       Initial process sort (cpu, mem, pid, name, thr, time)
    -c, --config <PATH>    Path to config.toml
    -h, --help             Print help information
    -V, --version          Print version information
```

## Keyboard Controls

| Key | Action |
|---|---|
| `q` / `Ctrl+C` | Quit |
| `j` / `k` or `↑` / `↓` | Move process selection |
| `PgUp` / `PgDn` / `g` / `G` | Page or jump to top / bottom |
| `Enter` / `i` | Inspect selected process |
| `/` | Search processes by name or PID; space-separated terms must all match (`Enter` applies, `Esc` clears) |
| `c` / `m` / `p` / `n` / `t` / `T` | Sort by CPU%, Memory, PID, Name, Threads, or CPU Time |
| `Tab` / `r` | Cycle sort column / Reverse sort direction |
| `Space` / `F5` | Pause or resume live updates / Force refresh |
| `+` / `-` or `]` / `[` | Increase / decrease polling interval (`±250 ms`) |
| `v` | Toggle per-core CPU bars vs compact grid |
| `s` | Open Settings dialog (`w` saves `config.toml`) |
| `?` / `F1` | Toggle Help dialog |

## Configuration

Settings persist to `%APPDATA%\pulse\config.toml` (or `--config <PATH>`):

```toml
interval_ms = 1000
sort_by = "cpu"
sort_desc = true
core_view = "bars"
history_len = 120
top_processes_once = 15
```

## Measured Resource Consumption & Validation

Measured on **Windows 11 Build 26300 (8 logical cores, ~250 active processes)** with `pulse.exe --benchmark 25`:

- **Release binary size**: `1,185,792` bytes (`1.13 MiB`)
- **Collector latency (all 5 subsystems)**: `9.62 ms` min · `11.23 ms` avg · `12.07 ms` p95
- **Memory footprint**: `5.49 MiB` peak working set
- **Self CPU overhead**: `0.5%` avg at `250 ms` polling (`~0.1%` at default `1000 ms`)

### Accuracy Verification vs Windows Utilities

Cross-checked live against Windows CIM (`Win32_OperatingSystem`, `Win32_PerfFormattedData_PerfOS_Processor`), `Get-Volume`, `Get-NetAdapterStatistics`, and `Get-Process`:

- Physical RAM total/free (`7.24 GiB` / `1.29–1.39 GiB`) matches `Win32_OperatingSystem`.
- Volume used/total capacities (`C:`, `D:`, `M:`) match `Get-Volume`.
- Active interface byte counters (`Wi-Fi`) match `Get-NetAdapterStatistics` after filtering NDIS lightweight filter sublayers (`FLAG_FILTER_INTERFACE`).
- Non-protected process working-set sizes and thread counts match `Get-Process` (`WorkingSet64` / `Threads.Count`). Protected kernel/antimalware processes (`Memory Compression`, `MsMpEng.exe`) are handled gracefully without elevation.

## Development & Testing

```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -- --demo
```

CI runs Clippy, the full test suite, and a release build on Windows for every push and pull request.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for module boundaries, Windows API details, and how to add future platform backends such as Linux.

## License

    Copyright (c) 2026 Fazuki

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions :

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.
