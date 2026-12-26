//! format_bytes(1073741824) -> "1 GB", counts and local dates.

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Binary units with the labels Windows Explorer uses.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    // Just below 1024 it would round up to "1024 MB".
    while value >= 1023.95 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = if value < 10.0 { 2 } else { 1 };
    let mut number = format!("{value:.decimals$}");
    if number.contains('.') {
        number.truncate(number.trim_end_matches('0').trim_end_matches('.').len());
    }
    format!("{number} {}", UNITS[unit])
}

/// 128430 -> "128,430"
pub fn format_count(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A Windows FILETIME as local "YYYY-MM-DD HH:mm", or "-" if it is not set.
pub fn format_file_time(file_time: u64) -> String {
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let ticks = FILETIME {
        dwLowDateTime: file_time as u32,
        dwHighDateTime: (file_time >> 32) as u32,
    };
    // SAFETY: both calls only read and write the structs passed in; a null zone means the current one.
    let ok = file_time != 0
        && unsafe {
            FileTimeToSystemTime(&ticks, &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
        };
    if !ok {
        return "-".to_owned();
    }
    let t = local;
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_counts() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(100 * 1024 * 1024), "100 MB");
        assert_eq!(format_bytes(1_073_741_824), "1 GB");
        assert_eq!(format_bytes(1_073_741_823), "1 GB");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(6_893_422_510), "6.42 GB");
        assert_eq!(format_count(128_430), "128,430");
        assert_eq!(format_count(34), "34");
    }

    #[test]
    fn file_times_are_dates() {
        assert_eq!(format_file_time(0), "-");
        // Noon UTC on 1 July 2026, which is that day or the next one everywhere.
        let date = format_file_time(134_273_808_000_000_000);
        assert!(date.starts_with("2026-07-0"), "{date}");
        assert_eq!(date.len(), "2026-07-01 12:00".len());
    }
}
