//! What Windows knows about the disk behind each drive letter: health, temperature, wear.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

pub struct Health {
    pub model: String,
    /// "NVMe SSD", "USB HDD"
    pub kind: String,
    pub status: Status,
    /// Celsius. Not every disk reports this and the rest, and only NVMe does without admin rights.
    pub temperature: Option<u32>,
    /// Percent of the rated life left.
    pub life: Option<u32>,
    pub hours: Option<u64>,
    pub nvme: Option<Nvme>,
}

/// What only an NVMe disk's own log tells.
pub struct Nvme {
    /// Percent of the spare blocks left, which replace worn ones.
    pub spare: u8,
    /// Bytes over the life of the disk.
    pub read: u64,
    pub written: u64,
    pub power_cycles: u64,
    /// Times the power went away without warning.
    pub unsafe_shutdowns: u64,
    /// Times data could not be read back correctly.
    pub errors: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Healthy,
    Warning,
    Failing,
    Unknown,
}

/// One tab-separated line per drive letter. Raw numbers, as the names could be translated.
// shortcut: a drive spanning several disks (Storage Spaces, RAID) is left out, add if asked for.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$disks = Get-PhysicalDisk
foreach ($part in Get-Partition | Where-Object DriveLetter) {
    $disk = $disks | Where-Object DeviceId -eq $part.DiskNumber
    if (-not $disk) { continue }
    $raw = $disk.CimInstanceProperties
    $c = $disk | Get-StorageReliabilityCounter
    ($part.DriveLetter, $part.DiskNumber, $disk.FriendlyName, $raw['BusType'].Value, $raw['MediaType'].Value,
        $raw['HealthStatus'].Value, $c.Temperature, $c.Wear, $c.PowerOnHours) -join "`t"
}
"#;

/// Takes a second or two, so call it off the UI thread. Empty if Windows does not answer.
// shortcut: PowerShell covers NVMe, SATA and USB in one call; use WMI directly if it is too slow.
pub fn read() -> HashMap<char, Health> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let home = Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0");
    let output = Command::new(home.join("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        // ByteLens runs as administrator, so never load modules from the user's own folders.
        .env("PSModulePath", home.join("Modules"))
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    output.map_or_else(
        |_| HashMap::new(),
        |o| {
            let text = String::from_utf8_lossy(&o.stdout);
            let disks = text.lines().filter_map(parse);
            disks
                .map(|(letter, number, mut health)| {
                    if let Some(log) = nvme_log(number) {
                        health.use_nvme_log(&log);
                    }
                    (letter, health)
                })
                .collect()
        },
    )
}

type NvmeLog = [u8; 512];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(
        device: *mut std::ffi::c_void,
        code: u32,
        input: *const u32,
        input_size: u32,
        output: *mut u8,
        output_size: u32,
        returned: *mut u32,
        overlapped: *mut std::ffi::c_void,
    ) -> i32;
}

/// The SMART / Health log straight from an NVMe disk. None for every other kind.
fn nvme_log(disk: u32) -> Option<NvmeLog> {
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    // STORAGE_PROTOCOL_SPECIFIC_DATA, with the log placed right behind it.
    const HEADER: u32 = 40;
    // STORAGE_PROPERTY_QUERY: device protocol property, standard query, then: NVMe, log page,
    // page 2, all of it, where the log goes, its length, and four unused fields.
    const QUERY: [u32; 12] = [50, 0, 3, 2, 2, 0, HEADER, 512, 0, 0, 0, 0];
    // The answer starts with a version and a size, 4 bytes each.
    const START: usize = 8 + HEADER as usize;

    // Asking for no access is enough for a query, and opens nothing on the disk.
    let device = OpenOptions::new()
        .access_mode(0)
        .open(format!(r"\\.\PhysicalDrive{disk}"))
        .ok()?;
    let mut answer = [0_u8; START + 512];
    let mut returned = 0;
    // SAFETY: the handle is open, and both buffers outlive the call and have the sizes given.
    let ok = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            QUERY.as_ptr(),
            size_of_val(&QUERY) as u32,
            answer.as_mut_ptr(),
            answer.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || (returned as usize) < answer.len() {
        return None;
    }
    answer[START..].try_into().ok()
}

impl Health {
    /// Windows' own counters can say 0 wear for an NVMe disk that is worn, so its log wins.
    fn use_nvme_log(&mut self, log: &NvmeLog) {
        let kelvin = u32::from(u16::from_le_bytes([log[1], log[2]]));
        self.temperature = kelvin.checked_sub(273).filter(|&t| t > 0);
        // Passes 100 on a disk that outlives its rating.
        self.life = Some(100_u32.saturating_sub(log[5].into()));
        // The counters have 16 bytes, of which 8 are more than any disk will fill.
        let counter = |at: usize| {
            let bytes = log[at..].first_chunk().copied().unwrap_or_default();
            u64::from_le_bytes(bytes)
        };
        // Data is counted in thousands of 512 bytes.
        let data = |at| counter(at).saturating_mul(512_000);
        self.hours = Some(counter(128));
        self.nvme = Some(Nvme {
            spare: log[3],
            read: data(32),
            written: data(48),
            power_cycles: counter(112),
            unsafe_shutdowns: counter(144),
            errors: counter(160),
        });
    }
}

fn parse(line: &str) -> Option<(char, u32, Health)> {
    let fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
    let [
        letter,
        number,
        model,
        bus,
        media,
        status,
        temperature,
        wear,
        hours,
    ] = fields[..]
    else {
        return None;
    };
    let bus = match bus {
        "7" => "USB",
        "11" => "SATA",
        "17" => "NVMe",
        _ => "",
    };
    let media = match media {
        "3" => "HDD",
        "4" => "SSD",
        _ => "",
    };
    let health = Health {
        model: model.trim().to_owned(),
        kind: format!("{bus} {media}").trim().to_owned(),
        status: match status {
            "0" => Status::Healthy,
            "1" => Status::Warning,
            "2" => Status::Failing,
            _ => Status::Unknown,
        },
        // Windows reports 0 when a disk does not say.
        temperature: temperature.parse().ok().filter(|&t| t > 0),
        life: wear
            .parse()
            .ok()
            .filter(|&w| w > 0)
            .map(|w| 100_u32.saturating_sub(w)),
        hours: hours.parse().ok().filter(|&h| h > 0),
        nvme: None,
    };
    Some((letter.chars().next()?, number.parse().ok()?, health))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_readings_are_not_shown_as_zero() {
        let (letter, number, disk) = parse("D\t1\tSome SSD\t11\t4\t0\t41\t3\t5120").unwrap();
        assert_eq!((letter, number, disk.kind.as_str()), ('D', 1, "SATA SSD"));
        assert_eq!(disk.status, Status::Healthy);
        let readings = (disk.temperature, disk.life, disk.hours);
        assert_eq!(readings, (Some(41), Some(97), Some(5120)));

        let (_, _, disk) = parse("C\t0\tWDC SN530\t17\t4\t1\t0\t0\t").unwrap();
        assert_eq!(disk.status, Status::Warning);
        assert_eq!(
            (disk.temperature, disk.life, disk.hours),
            (None, None, None)
        );

        assert!(parse("").is_none());
    }

    #[test]
    fn the_nvme_log_replaces_the_windows_counters() {
        let (_, _, mut disk) = parse("C\t0\tWDC SN530\t17\t4\t0\t0\t0\t").unwrap();
        let mut log = [0; 512];
        log[1..3].copy_from_slice(&316_u16.to_le_bytes());
        log[5] = 16;
        log[48..56].copy_from_slice(&2_u64.to_le_bytes());
        log[128..136].copy_from_slice(&5120_u64.to_le_bytes());
        disk.use_nvme_log(&log);
        let readings = (disk.temperature, disk.life, disk.hours);
        assert_eq!(readings, (Some(43), Some(84), Some(5120)));
        assert_eq!(disk.nvme.as_ref().unwrap().written, 1_024_000);

        log[5] = 120;
        disk.use_nvme_log(&log);
        assert_eq!(disk.life, Some(0));
    }

    #[test]
    #[ignore = "asks the real disks"]
    fn reads_the_system_disk() {
        let disks = read();
        let disk = &disks[&'C'];
        println!("{} | {} | {:?}", disk.model, disk.kind, disk.status);
        println!("{:?} {:?} {:?}", disk.temperature, disk.life, disk.hours);
        if let Some(n) = &disk.nvme {
            println!("spare {} read {} written {}", n.spare, n.read, n.written);
            println!(
                "cycles {} unsafe {} errors {}",
                n.power_cycles, n.unsafe_shutdowns, n.errors
            );
        }
        assert!(!disk.model.is_empty());
    }
}
