//! Data used per app on past days, from the records Windows keeps. Needs no admin rights,
//! and includes time when ByteLens was closed.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Foundation::DateTime;
use windows::Networking::Connectivity::{NetworkInformation, NetworkUsageStates, TriStates};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime,
};

pub const DAYS: usize = 30;
/// 100-nanosecond ticks, the unit of a Windows file time.
const DAY: u64 = 24 * 60 * 60 * 10_000_000;

/// (received, sent) per app name.
type Apps = HashMap<String, (u64, u64)>;

pub struct Day {
    pub month: u16,
    pub day: u16,
    /// What each app used, per network name.
    pub networks: HashMap<String, Apps>,
}

pub enum Part {
    /// From the PC's last power-on until ByteLens started, under today's date.
    BeforeStart(Day),
    Day(Day),
    /// The 24 hours up to now, under today's date.
    Last24Hours(Day),
}

fn ticks(time: &SYSTEMTIME) -> u64 {
    let mut out = FILETIME::default();
    // SAFETY: both pointers are valid; an impossible date leaves zero.
    unsafe { SystemTimeToFileTime(time, &mut out) };
    u64::from(out.dwHighDateTime) << 32 | u64::from(out.dwLowDateTime)
}

/// The current time in UTC.
pub fn now() -> i64 {
    let mut now = SYSTEMTIME::default();
    // SAFETY: writes the current time.
    unsafe { GetSystemTime(&mut now) };
    ticks(&now) as i64
}

/// The current local time.
fn today() -> SYSTEMTIME {
    let mut today = SYSTEMTIME::default();
    // SAFETY: writes the current time.
    unsafe { GetLocalTime(&mut today) };
    today
}

impl Day {
    pub fn is_today(&self) -> bool {
        let today = today();
        (self.month, self.day) == (today.wMonth, today.wDay)
    }

    /// (app, (received, sent)) on one network or on all. An app comes once for each network.
    pub fn apps(&self, network: Option<&str>) -> impl Iterator<Item = (&str, (u64, u64))> {
        self.networks
            .iter()
            .filter(move |(name, _)| network.is_none_or(|n| n == *name))
            .flat_map(|(_, apps)| apps)
            .map(|(app, &bytes)| (app.as_str(), bytes))
    }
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

/// When the PC was last powered on. Windows' own uptime will not do: with Fast Startup, a shut
/// down PC wakes a saved Windows, and the uptime carries on. The event log has every power-on.
fn turned_on() -> Option<DateTime> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let query = "*[System[Provider[@Name='Microsoft-Windows-Kernel-Boot'] and EventID=27]]";
    // The full path: this can run as admin, so it must not pick up another wevtutil.
    let tool = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\wevtutil.exe");
    let output = Command::new(tool)
        .args(["qe", "System", "/c:1", "/rd:true", "/f:xml"])
        .arg(format!("/q:{query}"))
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    event_time(&String::from_utf8_lossy(&output.stdout))
}

/// The UTC time of an event, from `SystemTime='2026-12-23T08:12:14.5Z'` in its XML.
fn event_time(xml: &str) -> Option<DateTime> {
    let (_, time) = xml.split_once("SystemTime=")?;
    let mut numbers = time
        .get(1..20)?
        .split(['-', 'T', ':'])
        .map(|n| n.parse::<u16>().ok());
    let mut next = || numbers.next().flatten();
    let time = ticks(&SYSTEMTIME {
        wYear: next()?,
        wMonth: next()?,
        wDay: next()?,
        wHour: next()?,
        wMinute: next()?,
        wSecond: next()?,
        ..SYSTEMTIME::default()
    });
    (time != 0).then_some(DateTime {
        UniversalTime: time as i64,
    })
}

/// The file name of a path, or the id itself. Windows gives no id for some traffic.
fn app_name(id: &str) -> &str {
    match id.rsplit('\\').next() {
        Some(name) if !name.is_empty() => name,
        _ => "Other",
    }
}

/// Hands the last [`DAYS`] days to `publish`, newest first, split by saved network.
/// The time from power-on until `started`, when ByteLens began to count by itself, comes first
/// and the last 24 hours follow today. Both need a query
/// of their own: they can span several dates.
/// A full load can take half a minute, so each part is shown as soon as it is read.
/// Returns true if some network could not be read, so the totals may be low.
/// Without `all`, only today and the last 24 hours are read.
pub fn load(
    started: i64,
    all: bool,
    cancel: &AtomicBool,
    publish: &dyn Fn(Part),
) -> windows::core::Result<bool> {
    let profiles: Vec<_> = NetworkInformation::GetConnectionProfiles()?
        .into_iter()
        .map(|profile| {
            let mut name = profile.ProfileName().unwrap_or_default().to_string_lossy();
            if name.is_empty() {
                name = "Unnamed network".to_owned();
            }
            (name, profile)
        })
        .collect();
    let states = NetworkUsageStates {
        Roaming: TriStates::DoNotCare,
        Shared: TriStates::DoNotCare,
    };
    let today = today();
    let now = now();
    let at = |time| DateTime {
        UniversalTime: time,
    };
    let mut parts: Vec<_> = (0..if all { DAYS as i64 } else { 1 })
        .map(|back| {
            let (date, start) = midnight(&today, back);
            let (_, end) = midnight(&today, back - 1);
            (Part::Day as fn(Day) -> Part, date, start, end)
        })
        .collect();
    let last_24_hours = (Part::Last24Hours as _, today, at(now - DAY as i64), at(now));
    parts.insert(1, last_24_hours);
    // Waking from hibernation can count as a later power-on. The first answer still holds then.
    if all && let Some(start) = turned_on().filter(|on| on.UniversalTime < started) {
        parts.insert(0, (Part::BeforeStart as _, today, start, at(started)));
    }

    // The same program can be recorded with different capitals; the first spelling wins.
    let mut spellings: HashMap<String, String> = HashMap::new();
    let mut failure = None;
    let mut answered = false;
    for (part, date, start, end) in parts {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut networks: HashMap<String, Apps> = HashMap::new();
        // Start every network's query before waiting: they take about 50 ms each.
        let queries: Vec<_> = profiles
            .iter()
            .map(|(_, p)| p.GetAttributedNetworkUsageAsync(start, end, states))
            .collect();
        for ((network, _), query) in profiles.iter().zip(queries) {
            // One network that cannot be read must not hide the others.
            let usage = match query.and_then(|operation| operation.join()) {
                Ok(usage) => usage,
                Err(e) => {
                    failure = Some(e);
                    continue;
                }
            };
            answered = true;
            // Networks saved under the same name count as one.
            let apps = networks.entry(network.clone()).or_default();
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
            // Not one network answered the first query: the rest will not either.
            return Err(e.clone());
        }
        publish(part(Day {
            month: date.wMonth,
            day: date.wDay,
            networks,
        }));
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
    fn event_times_are_read_from_xml() {
        let time = |xml| event_time(xml).map(|t| t.UniversalTime);
        let day = 24 * 60 * 60 * 10_000_000;
        // 1601 is where Windows file times start.
        let xml = "<TimeCreated SystemTime='1601-01-02T00:00:01.5000000Z'/>";
        assert_eq!(time(xml), Some(day + 10_000_000));
        assert_eq!(
            time("<TimeCreated SystemTime='2026-13-45T00:00:00Z'/>"),
            None
        );
        assert_eq!(time("SystemTime='2026"), None);
        assert_eq!(time(""), None);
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
        load(now(), true, &AtomicBool::new(false), &|part| match part {
            Part::Day(day) => days.borrow_mut().push(day),
            Part::BeforeStart(day) | Part::Last24Hours(day) => {
                let bytes: u64 = day.apps(None).map(|(_, a)| a.0 + a.1).sum();
                println!("since power-on, then last 24 hours: {bytes} bytes");
            }
        })
        .unwrap();
        let days = days.into_inner();
        let mut apps: HashMap<&str, u64> = HashMap::new();
        for (name, (received, sent)) in days.iter().flat_map(|d| d.apps(None)) {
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
            let bytes: u64 = d.apps(None).map(|(_, a)| a.0 + a.1).sum();
            print!("{}/{}={} ", d.day, d.month, bytes / 1_000_000);
        }
        println!();
    }
}
