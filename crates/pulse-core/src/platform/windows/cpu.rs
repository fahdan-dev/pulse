//! CPU utilisation from `GetSystemTimes` and per-core counters from
//! `NtQuerySystemInformation(SystemProcessorPerformanceInformation)`.

use crate::collectors::CpuCollector;
use crate::error::{CollectError, CollectorResult};
use crate::model::CpuStats;
use crate::platform::windows::util::{filetime_to_u64, last_error};
use std::ffi::c_void;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::GetSystemTimes;

const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: u32 = 8;
const STATUS_SUCCESS: i32 = 0;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

/// Layout of `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION` (48 bytes on x64).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPerformance {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
    reserved: u32,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(
        class: u32,
        information: *mut c_void,
        length: u32,
        returned_length: *mut u32,
    ) -> i32;
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

impl CpuTimes {
    fn total(self) -> u64 {
        self.kernel.saturating_add(self.user)
    }

    /// Busy percentage between two samples. Kernel time includes idle time.
    fn busy_percent(self, previous: Self) -> f32 {
        let total_delta = self.total().saturating_sub(previous.total());
        let idle_delta = self.idle.saturating_sub(previous.idle);
        if total_delta == 0 {
            return 0.0;
        }
        let busy = total_delta.saturating_sub(idle_delta);
        (busy as f64 / total_delta as f64 * 100.0).clamp(0.0, 100.0) as f32
    }
}

pub struct WindowsCpuCollector {
    previous_total: Option<CpuTimes>,
    previous_cores: Vec<CpuTimes>,
    cores: usize,
}

impl WindowsCpuCollector {
    pub fn new() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            previous_total: None,
            previous_cores: Vec::new(),
            cores,
        }
    }

    fn read_total() -> CollectorResult<CpuTimes> {
        let mut idle = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = idle;
        let mut user = idle;
        // SAFETY: All three pointers refer to valid FILETIME values.
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return Err(CollectError::api("GetSystemTimes", last_error()));
        }
        Ok(CpuTimes {
            idle: filetime_to_u64(idle),
            kernel: filetime_to_u64(kernel),
            user: filetime_to_u64(user),
        })
    }

    fn read_cores(&self) -> CollectorResult<Vec<CpuTimes>> {
        let entry_size = std::mem::size_of::<ProcessorPerformance>();
        // Over-allocate for hot-added CPUs; the API reports the real count.
        let mut capacity = (self.cores + 8).max(16);
        let mut buffer: Vec<u64> = Vec::new();

        for _ in 0..4 {
            let bytes = capacity * entry_size;
            buffer.clear();
            buffer.resize(bytes.div_ceil(8), 0);
            let mut returned: u32 = 0;
            // SAFETY: `buffer` is aligned to 8 bytes and has `bytes` writable
            // bytes; the kernel writes at most `returned` bytes into it.
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    bytes as u32,
                    &mut returned,
                )
            };
            if status == STATUS_SUCCESS {
                let count = if returned as usize >= entry_size {
                    (returned as usize / entry_size).min(buffer.len() * 8 / entry_size)
                } else {
                    self.cores
                };
                let entries = buffer.as_ptr().cast::<ProcessorPerformance>();
                let mut cores = Vec::with_capacity(count);
                for index in 0..count {
                    // SAFETY: `index` is bounded by the number of complete
                    // entries that fit in the allocated buffer.
                    let entry = unsafe { *entries.add(index) };
                    cores.push(CpuTimes {
                        idle: entry.idle_time.max(0) as u64,
                        kernel: entry.kernel_time.max(0) as u64,
                        user: entry.user_time.max(0) as u64,
                    });
                }
                return Ok(cores);
            }
            if status != STATUS_INFO_LENGTH_MISMATCH {
                return Err(CollectError::InvalidData("per-core CPU counters"));
            }
            // The kernel tells us how many bytes it needs; add slack for CPUs
            // that appeared between the call and the retry.
            capacity = ((returned as usize / entry_size) + 8).max(capacity + 8);
        }
        Err(CollectError::InvalidData("per-core CPU counters"))
    }
}

impl CpuCollector for WindowsCpuCollector {
    fn collect(&mut self) -> CollectorResult<CpuStats> {
        let total = Self::read_total()?;
        let per_core_times = self.read_cores().unwrap_or_default();

        let mut stats = CpuStats::default();
        if let Some(previous) = self.previous_total {
            let total_delta = total.total().saturating_sub(previous.total());
            let idle_delta = total.idle.saturating_sub(previous.idle);
            let user_delta = total.user.saturating_sub(previous.user);
            let kernel_delta = total.kernel.saturating_sub(previous.kernel);
            let system_delta = kernel_delta.saturating_sub(idle_delta);
            stats.overall_usage = total.busy_percent(previous);
            if total_delta > 0 {
                stats.user_percent =
                    (user_delta as f64 / total_delta as f64 * 100.0).clamp(0.0, 100.0) as f32;
                stats.system_percent =
                    (system_delta as f64 / total_delta as f64 * 100.0).clamp(0.0, 100.0) as f32;
                stats.idle_percent =
                    (idle_delta as f64 / total_delta as f64 * 100.0).clamp(0.0, 100.0) as f32;
            }
        }

        if !per_core_times.is_empty() {
            let mut per_core = Vec::with_capacity(per_core_times.len());
            for (index, current) in per_core_times.iter().enumerate() {
                let usage = match self.previous_cores.get(index) {
                    Some(previous) => current.busy_percent(*previous),
                    None => 0.0,
                };
                per_core.push(usage);
            }
            stats.per_core = per_core;
        }

        self.previous_total = Some(total);
        self.previous_cores = per_core_times;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_percent_matches_task_manager_style_math() {
        let previous = CpuTimes {
            idle: 100,
            kernel: 200,
            user: 100,
        };
        // 100 ticks of idle out of 200 total => 50% busy.
        let current = CpuTimes {
            idle: 200,
            kernel: 300,
            user: 200,
        };
        assert_eq!(current.busy_percent(previous), 50.0);
    }

    #[test]
    fn busy_percent_handles_no_elapsed_time() {
        let sample = CpuTimes {
            idle: 10,
            kernel: 20,
            user: 10,
        };
        assert_eq!(sample.busy_percent(sample), 0.0);
    }

    #[test]
    fn per_core_count_matches_logical_processors() {
        let collector = WindowsCpuCollector::new();
        let cores = collector.read_cores().expect("per-core counters");
        assert_eq!(cores.len(), collector.cores);
    }
}
