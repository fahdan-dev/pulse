//! Logical volume capacity via `GetLogicalDrives`, `GetDriveTypeW`,
//! `GetDiskFreeSpaceExW` and `GetVolumeInformationW`.

use crate::collectors::DiskCollector;
use crate::error::CollectorResult;
use crate::model::{DiskStats, DriveKind, VolumeStats};
use crate::platform::windows::util::{from_wide, wide};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

// Drive types returned by GetDriveTypeW. The official constants live in a
// module that is otherwise unused, so they are defined locally.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

#[derive(Default)]
pub struct WindowsDiskCollector;

impl WindowsDiskCollector {
    pub fn new() -> Self {
        Self
    }
}

fn drive_kind(raw: u32) -> Option<DriveKind> {
    match raw {
        DRIVE_FIXED => Some(DriveKind::Fixed),
        DRIVE_REMOVABLE => Some(DriveKind::Removable),
        DRIVE_REMOTE => Some(DriveKind::Network),
        DRIVE_CDROM => Some(DriveKind::Optical),
        DRIVE_RAMDISK => Some(DriveKind::RamDisk),
        _ => None,
    }
}

impl DiskCollector for WindowsDiskCollector {
    fn collect(&mut self) -> CollectorResult<DiskStats> {
        // SAFETY: GetLogicalDrives has no preconditions.
        let mask = unsafe { GetLogicalDrives() };
        let mut volumes = Vec::new();

        for index in 0..26u32 {
            if mask & (1 << index) == 0 {
                continue;
            }
            let letter = (b'A' + index as u8) as char;
            let mount = format!("{letter}:");
            let root = wide(&format!("{letter}:\\"));

            // SAFETY: `root` is NUL-terminated.
            let kind_raw = unsafe { GetDriveTypeW(root.as_ptr()) };
            let Some(kind) = drive_kind(kind_raw) else {
                continue;
            };
            // Skip mapped network drives: querying a disconnected share can
            // block for seconds, which would stall the sampler.
            if kind == DriveKind::Network {
                continue;
            }

            let mut free_to_caller: u64 = 0;
            let mut total: u64 = 0;
            let mut total_free: u64 = 0;
            // SAFETY: All pointers refer to valid u64 values and `root` is
            // NUL-terminated.
            let ok = unsafe {
                GetDiskFreeSpaceExW(
                    root.as_ptr(),
                    &mut free_to_caller,
                    &mut total,
                    &mut total_free,
                )
            };
            // Empty optical/removable drives fail here; that is expected.
            if ok == 0 || total == 0 {
                continue;
            }

            let mut label_buffer = [0u16; 261];
            let mut fs_buffer = [0u16; 261];
            let mut serial = 0u32;
            let mut max_component = 0u32;
            let mut flags = 0u32;
            // SAFETY: Buffers are correctly sized and `root` is NUL-terminated.
            let named = unsafe {
                GetVolumeInformationW(
                    root.as_ptr(),
                    label_buffer.as_mut_ptr(),
                    label_buffer.len() as u32,
                    &mut serial,
                    &mut max_component,
                    &mut flags,
                    fs_buffer.as_mut_ptr(),
                    fs_buffer.len() as u32,
                )
            };
            let (label, filesystem) = if named != 0 {
                (from_wide(&label_buffer), from_wide(&fs_buffer))
            } else {
                (String::new(), String::new())
            };

            volumes.push(VolumeStats::new(
                mount,
                label,
                filesystem,
                kind,
                total,
                total_free,
            ));
        }

        volumes.sort_by(|a, b| a.mount.cmp(&b.mount));
        Ok(DiskStats { volumes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_volume() {
        let mut collector = WindowsDiskCollector::new();
        let disks = collector.collect().expect("disk sample");
        assert!(!disks.volumes.is_empty(), "expected a system volume");
        for volume in &disks.volumes {
            assert!(volume.mount.ends_with(':'));
            assert!(volume.total_bytes > 0);
            assert!(volume.free_bytes <= volume.total_bytes);
            assert!((0.0..=100.0).contains(&volume.usage_percent));
        }
    }
}
