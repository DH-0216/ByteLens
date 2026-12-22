//! Data used per app on past days, from the records Windows keeps. Needs no admin rights,
//! and includes time when ByteLens was closed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Foundation::DateTime;
use windows::Networking::Connectivity::{NetworkInformation, NetworkUsageStates, TriStates};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime,
};

pub const DAYS: usize = 30;
/// 100-nanosecond ticks, the unit of a Windows file time.
const DAY: u64 = 24 * 60 * 60 * 10_000_000;

pub struct Day {
    pub month: u16,
    pub day: u16,
    /// (received, sent) per app name.
    pub apps: HashMap<String, (u64, u64)>,
}

fn ticks(time: &SYSTEMTIME) -> u64 {
    let mut out = FILETIME::default();
    // SAFETY: both pointers are valid; an impossible date leaves zero.
    unsafe { SystemTimeToFileTime(time, &mut out) };
    u64::from(out.dwHighDateTime) << 32 | u64::from(out.dwLowDateTime)
}

/// The local date `back` days before today (-1 is tomorrow), and the UTC time it starts.
/// Converting each midnight on its own keeps days right across a clock change.
fn midnight(today: &SYSTEMTIME, back: i64) -> (SYSTEMTIME, DateTime) {
    let start = SYSTEMTIME {
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
        ..*today
    };
    let naive = ticks(&start).saturating_add_signed(-back * DAY as i64);
    let naive = FILETIME {
        dwLowDateTime: naive as u32,
        dwHighDateTime: (naive >> 32) as u32,
    };
    let mut local = SYSTEMTIME::default();
    let mut utc = SYSTEMTIME::default();
    // SAFETY: all pointers are valid; a null time zone means the current one.
    unsafe {
        FileTimeToSystemTime(&naive, &mut local);
        TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc);
    }
    let start = DateTime {
        UniversalTime: ticks(&utc) as i64,
    };
    (local, start)
}

/// The file name of a path, or the id itself. Windows gives no id for some traffic.
fn app_name(id: &str) -> &str {
    match id.rsplit('\\').next() {
        Some(name) if !name.is_empty() => name,
        _ => "Other",
    }
}

/// Hands the last [`DAYS`] days to `publish`, newest first, summed over every saved network.
/// A full load takes several seconds, so each day is shown as soon as it is read.
/// Returns true if some network could not be read, so the totals may be low.
pub fn load(cancel: &AtomicBool, publish: &dyn Fn(Day)) -> windows::core::Result<bool> {
    let profiles: Vec<_> = NetworkInformation::GetConnectionProfiles()?
        .into_iter()
        .collect();
    let states = NetworkUsageStates {
        Roaming: TriStates::DoNotCare,
        Shared: TriStates::DoNotCare,
    };
    let mut today = SYSTEMTIME::default();
    // SAFETY: writes the current time.
    unsafe { GetLocalTime(&mut today) };

    // The same program can be recorded with different capitals; the first spelling wins.
    let mut spellings: HashMap<String, String> = HashMap::new();
    let mut failure = None;
    let mut answered = false;
    for back in 0..DAYS as i64 {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let (date, start) = midnight(&today, back);
        let (_, end) = midnight(&today, back - 1);
        let mut apps: HashMap<String, (u64, u64)> = HashMap::new();
        // Start every network's query before waiting: they take about 50 ms each.
        let queries: Vec<_> = profiles
            .iter()
            .map(|p| p.GetAttributedNetworkUsageAsync(start, end, states))
            .collect();
        for query in queries {
            // One network that cannot be read must not hide the others.
            let usage = match query.and_then(|operation| operation.join()) {
                Ok(usage) => usage,
                Err(e) => {
                    failure = Some(e);
                    continue;
                }
            };
            answered = true;
            for app in usage {
                let id = app.AttributionId()?.to_string_lossy();
                let name = app_name(&id);
                let name = spellings
                    .entry(name.to_lowercase())
                    .or_insert_with(|| name.to_owned());
                let total = apps.entry(name.clone()).or_default();
                total.0 += app.BytesReceived()?;
                total.1 += app.BytesSent()?;
            }
        }
        if let Some(e) = &failure
            && !answered
        {
            // Not one network answered for the newest day: the rest will not either.
            return Err(e.clone());
        }
        publish(Day {
            month: date.wMonth,
            day: date.wDay,
            apps,
        });
    }
    Ok(failure.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_come_from_the_end_of_the_id() {
        assert_eq!(
            app_name(r"\device\harddiskvolume3\x\chrome.exe"),
            "chrome.exe"
        );
        assert_eq!(app_name("Microsoft.App_8wekyb"), "Microsoft.App_8wekyb");
        assert_eq!(app_name(""), "Other");
    }

    #[test]
    fn days_start_at_consecutive_midnights() {
        let today = SYSTEMTIME {
            wYear: 2026,
            wMonth: 3,
            wDay: 1,
            wHour: 15,
            ..SYSTEMTIME::default()
        };
        let (date, start) = midnight(&today, 1);
        assert_eq!((date.wMonth, date.wDay, date.wHour), (2, 28, 0));
        let (_, end) = midnight(&today, 0);
        // A day is 23 to 25 hours long when the clocks change.
        let hours = (end.UniversalTime - start.UniversalTime) / 36_000_000_000;
        assert!((23..=25).contains(&hours), "{hours}");
    }

    /// Prints the real totals to compare with Windows Settings:
    /// `cargo test reads_windows_records -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads this computer's usage records"]
    fn reads_windows_records() {
        let started = std::time::Instant::now();
        let days = std::cell::RefCell::new(Vec::new());
        load(&AtomicBool::new(false), &|day| days.borrow_mut().push(day)).unwrap();
        let days = days.into_inner();
        let mut apps: HashMap<&str, u64> = HashMap::new();
        for (name, (received, sent)) in days.iter().flat_map(|d| &d.apps) {
            *apps.entry(name).or_default() += received + sent;
        }
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.1));
        let total: u64 = apps.iter().map(|a| a.1).sum();
        println!(
            "took {:?}, {} apps, {total} bytes",
            started.elapsed(),
            apps.len()
        );
        for (name, bytes) in apps.iter().take(8) {
            println!("{name}: {bytes}");
        }
        for d in &days {
            let bytes: u64 = d.apps.values().map(|a| a.0 + a.1).sum();
            print!("{}/{}={} ", d.day, d.month, bytes / 1_000_000);
        }
        println!();
    }
}
