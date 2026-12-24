//! What Windows knows about the disk behind each drive letter: health, temperature, wear.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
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
    pub details: Option<Details>,
}

/// What only the disk's own log tells. A SATA disk may leave some of it out.
#[derive(Debug, Default, PartialEq)]
pub struct Details {
    /// Percent of the spare blocks left, which replace worn ones. NVMe only.
    pub spare: Option<u8>,
    /// Bytes over the life of the disk.
    pub read: Option<u64>,
    pub written: Option<u64>,
    pub power_cycles: Option<u64>,
    /// Times the power went away without warning.
    pub unsafe_shutdowns: Option<u64>,
    /// Times data could not be read back correctly.
    pub errors: Option<u64>,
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
                    } else if health.kind.starts_with("USB") || health.kind.starts_with("SATA") {
                        health.read_smart(number);
                    }
                    (letter, health)
                })
                .collect()
        },
    )
}

/// One block of a disk's own log.
type Log = [u8; 512];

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
fn nvme_log(disk: u32) -> Option<Log> {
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

/// Reads one block from a SATA disk, also behind a USB adapter that passes ATA commands on.
/// None if the adapter or the disk refuses.
fn ata_read(device: &File, command: u8, feature: u8, lba: [u8; 3]) -> Option<Log> {
    const IOCTL_SCSI_PASS_THROUGH: u32 = 0x0004_D004;
    // SCSI_PASS_THROUGH on 64-bit Windows, then 32 bytes for error details, then the block.
    const HEADER: usize = 56;
    const START: usize = HEADER + 32;

    let mut buffer = [0_u8; START + 512];
    buffer[0] = HEADER as u8;
    buffer[6] = 16; // Command length.
    buffer[7] = 32; // Error details length.
    buffer[8] = 1; // Read from the disk.
    buffer[12..16].copy_from_slice(&512_u32.to_le_bytes());
    buffer[16..20].copy_from_slice(&10_u32.to_le_bytes()); // Seconds to wait.
    buffer[24..32].copy_from_slice(&(START as u64).to_le_bytes());
    buffer[32..36].copy_from_slice(&(HEADER as u32).to_le_bytes());
    // ATA PASS-THROUGH (16): read one block. Bit 0 of the second byte marks a 48-bit command.
    let protocol = if command == READ_LOG_EXT { 9 } else { 8 };
    let [low, mid, high] = lba;
    buffer[36..52].copy_from_slice(&[
        0x85, protocol, 0x0E, 0, feature, 0, 1, 0, low, 0, mid, 0, high, 0, command, 0,
    ]);
    let size = buffer.len() as u32;
    let data = buffer.as_mut_ptr();
    let mut returned = 0;
    // SAFETY: the handle is open, and the buffer outlives the call and has the size given.
    // Windows copies the input before it writes the output, so both can be the same buffer.
    let ok = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            IOCTL_SCSI_PASS_THROUGH,
            data.cast(),
            size,
            data,
            size,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    // The third byte is the disk's own answer: 0 if it accepted the command.
    if ok == 0 || returned != size || buffer[2] != 0 {
        return None;
    }
    buffer[START..].try_into().ok()
}

const SMART: u8 = 0xB0;
const READ_LOG_EXT: u8 = 0x2F;

/// The raw value of a SMART attribute.
fn attribute(smart: &Log, id: u8) -> Option<u64> {
    let entry = smart[2..362]
        .as_chunks::<12>()
        .0
        .iter()
        .find(|e| e[0] == id)?;
    let mut raw = [0; 8];
    raw[..6].copy_from_slice(&entry[5..11]);
    Some(u64::from_le_bytes(raw))
}

/// A value from a page of the Device Statistics log, if the disk marks it as supported and valid.
fn statistic(page: &Log, at: usize) -> Option<u64> {
    let value = u64::from_le_bytes(*page[at..].first_chunk()?);
    (value >> 62 == 3).then_some(value & 0x00FF_FFFF_FFFF_FFFF)
}

/// Some disks cut this count to 32 bits, which is 2.2 TB. Their SMART attribute has the same
/// count in steps of 65,536 sectors, so where the two agree it gives the missing part back.
fn sectors(count: u64, attribute: Option<u64>) -> u64 {
    match attribute {
        Some(steps) if count >> 32 == 0 && steps & 0xFFFF == count >> 16 => {
            (steps << 16) | (count & 0xFFFF)
        }
        _ => count,
    }
}

impl Health {
    fn read_smart(&mut self, disk: u32) {
        // Windows wants write access for this, but only read commands are sent.
        let device = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\PhysicalDrive{disk}"));
        let Ok(device) = device else { return };
        let Some(smart) = ata_read(&device, SMART, 0xD0, [0, 0x4F, 0xC2]) else {
            return;
        };
        // An adapter can answer with nonsense. Real data starts with a version and adds up to 0.
        if smart[..2] == [0, 0] || smart.iter().fold(0_u8, |sum, b| sum.wrapping_add(*b)) != 0 {
            return;
        }
        // Log 4 is Device Statistics. Each page has its own number in the third byte.
        let page = |number| {
            ata_read(&device, READ_LOG_EXT, 0, [4, number, 0]).filter(|page| page[2] == number)
        };
        self.use_smart(&smart, page(1).as_ref(), page(7).as_ref());
    }

    /// `general` and `ssd` are pages 1 and 7 of the Device Statistics log. Unlike most SMART
    /// attributes, they mean the same on every disk.
    fn use_smart(&mut self, smart: &Log, general: Option<&Log>, ssd: Option<&Log>) {
        // Windows reports 0 wear both for a new disk and for one that does not say.
        if let Some(used) = ssd.and_then(|page| statistic(page, 8)) {
            self.life = Some(100_u32.saturating_sub(used as u8 as u32));
        }
        let data = |at, id| {
            let count = statistic(general?, at)?;
            Some(sectors(count, attribute(smart, id)).saturating_mul(512))
        };
        self.details = Some(Details {
            spare: None,
            read: data(40, 242),
            written: data(24, 241),
            power_cycles: attribute(smart, 12),
            // On a hard disk this one counts every time the heads were parked in a hurry.
            unsafe_shutdowns: attribute(smart, 192).filter(|_| self.kind.ends_with("SSD")),
            errors: attribute(smart, 187).or_else(|| attribute(smart, 198)),
        });
    }

    /// Windows' own counters can say 0 wear for an NVMe disk that is worn, so its log wins.
    fn use_nvme_log(&mut self, log: &Log) {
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
        self.details = Some(Details {
            spare: Some(log[3]),
            read: Some(data(32)),
            written: Some(data(48)),
            power_cycles: Some(counter(112)),
            unsafe_shutdowns: Some(counter(144)),
            errors: Some(counter(160)),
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
        details: None,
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
        assert_eq!(disk.details.as_ref().unwrap().written, Some(1_024_000));

        log[5] = 120;
        disk.use_nvme_log(&log);
        assert_eq!(disk.life, Some(0));
    }

    /// The numbers are from a KLEVV N500 behind an ASMedia USB adapter.
    #[test]
    fn smart_fills_in_a_usb_ssd() {
        let mut smart = [0; 512];
        let attributes = [
            (12, 1359_u64),
            (192, 273),
            (198, 0),
            (241, 0x1_D63B),
            (242, 0x2_054A),
        ];
        for (i, (id, raw)) in attributes.into_iter().enumerate() {
            let at = 2 + i * 12;
            smart[at] = id;
            smart[at + 5..at + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        }
        let mut general = [0; 512];
        general[24..32].copy_from_slice(&0xC000_0000_D63B_D082_u64.to_le_bytes());
        general[40..48].copy_from_slice(&0xC000_0000_054A_6A8A_u64.to_le_bytes());
        let mut ssd = [0; 512];
        ssd[8..16].copy_from_slice(&0xC000_0000_0000_0002_u64.to_le_bytes());

        let line = "E\t1\tYZWY_TECH\t7\t4\t0\t49\t0\t6205";
        let (_, _, mut disk) = parse(line).unwrap();
        disk.use_smart(&smart, Some(&general), Some(&ssd));
        assert_eq!(disk.life, Some(98));
        let expected = Details {
            spare: None,
            read: Some(0x2_054A_6A8A * 512),
            written: Some(0x1_D63B_D082 * 512),
            power_cycles: Some(1359),
            unsafe_shutdowns: Some(273),
            errors: Some(0),
        };
        assert_eq!(disk.details, Some(expected));

        // A disk without the statistics log, or with its values marked as not valid.
        let (_, _, mut disk) = parse(line).unwrap();
        disk.use_smart(&smart, None, Some(&[0; 512]));
        assert_eq!(disk.life, None);
        let details = disk.details.unwrap();
        assert_eq!((details.read, details.written), (None, None));
        assert_eq!(details.power_cycles, Some(1359));
    }

    #[test]
    fn only_a_cut_count_is_repaired() {
        assert_eq!(sectors(0xD63B_D082, Some(0x1_D63B)), 0x1_D63B_D082);
        // The attribute counts something else, or is missing.
        assert_eq!(sectors(0xD63B_D082, Some(0xD63B_D082)), 0xD63B_D082);
        assert_eq!(sectors(0xD63B_D082, None), 0xD63B_D082);
        assert_eq!(sectors(0x1_D63B_D082, Some(0x1_D63B)), 0x1_D63B_D082);
    }

    #[test]
    #[ignore = "asks the real disks"]
    fn reads_the_real_disks() {
        let disks = read();
        for (letter, disk) in &disks {
            println!(
                "{letter} {} | {} | {:?}",
                disk.model, disk.kind, disk.status
            );
            println!("{:?} {:?} {:?}", disk.temperature, disk.life, disk.hours);
            println!("{:?}", disk.details);
        }
        assert!(!disks[&'C'].model.is_empty());
    }
}
