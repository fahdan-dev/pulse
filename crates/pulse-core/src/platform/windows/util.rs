//! Small helpers shared by the Windows collectors.

use windows_sys::Win32::Foundation::{GetLastError, FILETIME};

/// Encode a Rust string as a NUL-terminated UTF-16 buffer for `*W` APIs.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decode a NUL-terminated UTF-16 buffer, stopping at the first NUL.
pub fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Combine the two halves of a `FILETIME` into a 64-bit tick count.
pub fn filetime_to_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Read the thread-local last-error code.
pub fn last_error() -> u32 {
    // SAFETY: GetLastError has no preconditions.
    unsafe { GetLastError() }
}

/// Best-effort OS name using `RtlGetVersion`, which reports the real build
/// number even when the executable has no compatibility manifest.
pub fn os_name() -> String {
    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }

    let mut info = OsVersionInfoW {
        size: std::mem::size_of::<OsVersionInfoW>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };
    // SAFETY: `info` is a valid, correctly sized OSVERSIONINFOW structure.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status < 0 {
        return "Windows".to_string();
    }
    let name = match (info.major, info.build) {
        (10, 22_000..) => "Windows 11",
        (10, _) => "Windows 10",
        (6, 3) => "Windows 8.1",
        (6, 2) => "Windows 8",
        (6, 1) => "Windows 7",
        _ => "Windows",
    };
    format!("{name} (build {})", info.build)
}
