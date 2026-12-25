//! The clocks of Windows that wake needs (SPEC §5.6 W6, W7): the monotonic tick, the boot it
//! belongs to, and the local hour.

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Milliseconds since this boot. A change of the wall clock does not move it.
pub fn tick_ms() -> u64 {
    // SAFETY: no arguments and no preconditions.
    unsafe { GetTickCount64() }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The boot counter Windows keeps in the registry (`BootId`), readable by every user. `None` when
/// it cannot be read: the caller must then not treat two ticks as comparable (D50).
pub fn boot_id() -> Option<String> {
    let key = wide(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters",
    );
    let name = wide("BootId");
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: both names are null-terminated, and the buffer and its size describe `value`.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (r == ERROR_SUCCESS).then(|| format!("boot-{value}"))
}

/// The local hour (0–23) of an instant in Unix seconds.
pub fn local_hour(t: i64) -> Option<u8> {
    let ticks = u64::try_from(t.checked_add(11_644_473_600)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: a zeroed SYSTEMTIME is a valid output buffer.
    let (mut utc, mut out): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer refers to a live local value; null selects the current time zone.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut out) != 0
    };
    ok.then_some(out.wHour as u8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_windows_clocks_answer() {
        let a = super::tick_ms();
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(super::tick_ms() > a);
        assert_eq!(super::boot_id(), super::boot_id());
        assert!(super::boot_id().is_some_and(|b| b.starts_with("boot-")));
        assert!(super::local_hour(1_766_000_000).is_some_and(|h| h < 24));
    }
}
