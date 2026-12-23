//! Local wall-clock text for epoch seconds.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

fn local(t: i64) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from(t.checked_add(11_644_473_600)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: every pointer refers to a live local value.
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut out).ok()?;
    }
    Some(out)
}

/// `dd/MM HH:mm`.
pub fn day_time(t: i64) -> String {
    local(t).map_or_else(
        || "—".into(),
        |s| {
            format!(
                "{:02}/{:02} {:02}:{:02}",
                s.wDay, s.wMonth, s.wHour, s.wMinute
            )
        },
    )
}

/// `HH:mm`.
pub fn time(t: i64) -> String {
    local(t).map_or_else(
        || "—".into(),
        |s| format!("{:02}:{:02}", s.wHour, s.wMinute),
    )
}

/// `2h10`, `45 min`.
pub fn duration(minutes: f64) -> String {
    let m = minutes.max(0.0).floor() as i64;
    if m >= 60 {
        format!("{}h{:02}", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}
