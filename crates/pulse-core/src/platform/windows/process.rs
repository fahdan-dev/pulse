//! Process enumeration via the Toolhelp32 API, with per-process CPU time from
//! `GetProcessTimes` and working-set size from `GetProcessMemoryInfo`.

use crate::collectors::ProcessCollector;
use crate::error::{CollectError, CollectorResult};
use crate::model::{ProcessInfo, ProcessStats};
use crate::platform::windows::util::{filetime_to_u64, from_wide, last_error};
use std::collections::HashMap;
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_READ,
};

const FILETIME_TICKS_PER_SEC: f64 = 10_000_000.0;

/// A process sample retained for the next CPU delta.
#[derive(Clone, Copy)]
struct ProcessSample {
    creation: u64,
    cpu_ticks: u64,
}

pub struct WindowsProcessCollector {
    previous: HashMap<u32, ProcessSample>,
    last_sample: Instant,
    cores: usize,
}

impl WindowsProcessCollector {
    pub fn new() -> Self {
        Self {
            previous: HashMap::new(),
            last_sample: Instant::now(),
            cores: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
        }
    }
}

impl Default for WindowsProcessCollector {
    fn default() -> Self {
        Self::new()
    }
}

/// Closes a Win32 handle on drop, including on early returns.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: The handle is owned by this value and closed exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl OwnedHandle {
    fn open(pid: u32, access: u32) -> Option<Self> {
        // SAFETY: OpenProcess has no pointer preconditions.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
}

fn read_times(handle: HANDLE) -> Option<(u64, u64)> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut creation = zero;
    let mut exit = zero;
    let mut kernel = zero;
    let mut user = zero;
    // SAFETY: All pointers refer to valid FILETIME values and `handle` has
    // query access.
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    Some((
        filetime_to_u64(creation),
        filetime_to_u64(kernel).saturating_add(filetime_to_u64(user)),
    ))
}

fn read_working_set(handle: HANDLE) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
    };
    // SAFETY: `counters` is valid with `cb` set and `handle` has query access.
    let ok = unsafe {
        GetProcessMemoryInfo(handle, &mut counters, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32)
    };
    if ok == 0 {
        None
    } else {
        Some(counters.WorkingSetSize as u64)
    }
}

fn process_name(entry: &PROCESSENTRY32W) -> String {
    let name = from_wide(&entry.szExeFile);
    if name.is_empty() {
        format!("pid-{}", entry.th32ProcessID)
    } else {
        name
    }
}

impl ProcessCollector for WindowsProcessCollector {
    fn collect(&mut self, memory_total_bytes: u64) -> CollectorResult<ProcessStats> {
        // SAFETY: TH32CS_SNAPPROCESS with pid 0 has no pointer preconditions.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(CollectError::api(
                "CreateToolhelp32Snapshot",
                last_error(),
            ));
        }
        let snapshot = OwnedHandle(snapshot);

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            cntUsage: 0,
            th32ProcessID: 0,
            th32DefaultHeapID: 0,
            th32ModuleID: 0,
            cntThreads: 0,
            th32ParentProcessID: 0,
            pcPriClassBase: 0,
            dwFlags: 0,
            szExeFile: [0; 260],
        };

        // SAFETY: `entry` is valid with `dwSize` set and the snapshot is open.
        let mut has_entry = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_sample).as_secs_f64();
        let mut processes = Vec::new();
        let mut total_threads = 0u32;
        let mut samples: HashMap<u32, ProcessSample> = HashMap::new();

        while has_entry {
            let pid = entry.th32ProcessID;
            let threads = entry.cntThreads;
            total_threads = total_threads.saturating_add(threads);
            let name = process_name(&entry);

            let mut cpu_ticks = 0u64;
            let mut creation = 0u64;
            let mut memory_bytes = 0u64;
            let mut has_times = false;

            if let Some(handle) = OwnedHandle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
                if let Some((created, ticks)) = read_times(handle.0) {
                    creation = created;
                    cpu_ticks = ticks;
                    has_times = true;
                }
                if let Some(bytes) = read_working_set(handle.0) {
                    memory_bytes = bytes;
                } else if let Some(strong) = OwnedHandle::open(
                    pid,
                    PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
                ) {
                    // Some builds require the stronger access mask for
                    // GetProcessMemoryInfo; this still works without elevation
                    // for processes owned by the current user.
                    memory_bytes = read_working_set(strong.0).unwrap_or(0);
                }
            }

            let mut cpu_percent = 0.0f32;
            if has_times {
                samples.insert(
                    pid,
                    ProcessSample {
                        creation,
                        cpu_ticks,
                    },
                );
                // Keep the creation time so a recycled PID starts from zero
                // instead of inheriting the previous process's CPU time.
                if let Some(previous) = self
                    .previous
                    .get(&pid)
                    .filter(|sample| sample.creation == creation)
                {
                    if elapsed > 0.0 && cpu_ticks >= previous.cpu_ticks {
                        let seconds =
                            (cpu_ticks - previous.cpu_ticks) as f64 / FILETIME_TICKS_PER_SEC;
                        let percent = seconds / elapsed / self.cores as f64 * 100.0;
                        cpu_percent = percent.clamp(0.0, 100.0) as f32;
                    }
                }
            }

            processes.push(ProcessInfo {
                pid,
                name,
                cpu_percent,
                memory_bytes,
                memory_percent: crate::model::percent(memory_bytes, memory_total_bytes),
                threads,
                cpu_time_secs: cpu_ticks as f64 / FILETIME_TICKS_PER_SEC,
            });

            // SAFETY: `entry` is valid and the snapshot is open.
            has_entry = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
        }

        self.previous = samples;
        self.last_sample = now;

        processes.sort_by(|a, b| {
            b.cpu_percent
                .total_cmp(&a.cpu_percent)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
                .then_with(|| a.pid.cmp(&b.pid))
        });

        Ok(ProcessStats {
            processes,
            total_threads,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;
    use std::time::Duration;

    #[test]
    fn enumerates_processes_and_tracks_self() {
        let mut collector = WindowsProcessCollector::new();
        let first = collector.collect(16 * 1024 * 1024 * 1024).expect("first");
        sleep(Duration::from_millis(150));
        let second = collector.collect(16 * 1024 * 1024 * 1024).expect("second");

        assert!(!second.processes.is_empty());
        assert!(second.total_threads > 0);
        let me = second
            .processes
            .iter()
            .find(|p| p.pid == std::process::id())
            .expect("current process is listed");
        assert!(me.memory_bytes > 0);
        assert!(me.threads > 0);
        assert!((0.0..=100.0).contains(&me.cpu_percent));
        assert!(first.processes.iter().all(|p| !p.name.is_empty()));
    }

    #[test]
    fn survives_processes_disappearing_between_samples() {
        let mut collector = WindowsProcessCollector::new();
        collector.collect(0).expect("first sample");
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "more"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("spawn short-lived process");
        let pid = child.id();
        assert!(collector
            .collect(0)
            .expect("sample with child")
            .processes
            .iter()
            .any(|p| p.pid == pid));
        let _ = child.kill();
        let _ = child.wait();
        let after = collector.collect(0).expect("sample after exit");
        assert!(!after.processes.iter().any(|p| p.pid == pid));
    }
}
