//! Read and write speed test, on a temporary file that Windows deletes when it is closed.
//! Runs the four default tests of CrystalDiskMark in the same way, so results can be compared.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, GetLastError};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{
    CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
};
use windows_sys::Win32::System::Threading::INFINITE;

pub struct Test {
    pub name: &'static str,
    /// What CrystalDiskMark calls it.
    pub code: &'static str,
    block: usize,
    /// Requests kept waiting at the disk at once.
    queue: usize,
    random: bool,
}

pub const TESTS: [Test; 4] = [
    test("Large files, 8 at once", "SEQ1M Q8T1", 1 << 20, 8, false),
    test("Large files, one by one", "SEQ1M Q1T1", 1 << 20, 1, false),
    test("Small files, 32 at once", "RND4K Q32T1", 4 << 10, 32, true),
    test("Small files, one by one", "RND4K Q1T1", 4 << 10, 1, true),
];

const fn test(
    name: &'static str,
    code: &'static str,
    block: usize,
    queue: usize,
    random: bool,
) -> Test {
    Test {
        name,
        code,
        block,
        queue,
        random,
    }
}

/// Bytes per second of each test in `TESTS`, read then write. None until it has run.
pub type Speeds = [[Option<u64>; 2]; TESTS.len()];

pub const FILE_SIZE: u64 = 1 << 30;
/// For each test, in each direction.
const TIME: Duration = Duration::from_secs(5);
/// A fast disk stops writing here, before the time is up, to spare an SSD the wear.
const WRITE_LIMIT: u64 = 2 << 30;
/// Unbuffered files need memory aligned to the disk's sector size.
const ALIGN: usize = 4096;

/// Reports the speeds so far after every test.
pub fn run(folder: &Path, cancel: &AtomicBool, report: &dyn Fn(Speeds)) -> io::Result<()> {
    run_with(folder, FILE_SIZE, TIME, cancel, report)
}

fn run_with(
    folder: &Path,
    size: u64,
    time: Duration,
    cancel: &AtomicBool,
    report: &dyn Fn(Speeds),
) -> io::Result<()> {
    let mut disk = Disk::create(folder)?;
    // Reads need something to read. A slow disk gets a smaller file.
    let fill = &TESTS[1];
    let (size, _) = disk.measure(fill, true, size, size, time * 3, cancel)?;

    let mut speeds = Speeds::default();
    for write in [false, true] {
        let limit = if write { WRITE_LIMIT } else { u64::MAX };
        for (i, test) in TESTS.iter().enumerate() {
            let (_, rate) = disk.measure(test, write, size, limit, time, cancel)?;
            speeds[i][usize::from(write)] = Some(rate);
            report(speeds);
        }
    }
    Ok(())
}

struct Disk {
    file: File,
    /// Where Windows announces finished requests.
    port: OwnedHandle,
    memory: Vec<u8>,
    seed: u64,
}

fn random(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

impl Disk {
    fn create(folder: &Path) -> io::Result<Self> {
        let name = format!("bytelens-speed-test-{}.tmp", std::process::id());
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(0)
            // Skips the Windows file cache, so this measures the disk. Deleting on close removes
            // the file even if ByteLens is closed or crashes during the test.
            .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE)
            .open(folder.join(name))?;
        // SAFETY: the file handle is open, and a new port is asked for.
        let port =
            unsafe { CreateIoCompletionPort(file.as_raw_handle(), std::ptr::null_mut(), 0, 0) };
        if port.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the port was just created and nothing else owns it.
        let port = unsafe { OwnedHandle::from_raw_handle(port) };

        // Noise, because some disks compress and would look faster on zeros.
        let mut seed = 0x9E37_79B9_7F4A_7C15;
        let room = TESTS.iter().map(|t| t.block * t.queue).max().unwrap_or(0) + ALIGN;
        let memory = (0..room / 8)
            .flat_map(|_| random(&mut seed).to_le_bytes())
            .collect();
        Ok(Self {
            file,
            port,
            memory,
            seed,
        })
    }

    /// Keeps `test.queue` requests going within the first `size` bytes until the time or the byte
    /// limit is reached. Returns the bytes moved and the bytes per second.
    fn measure(
        &mut self,
        test: &Test,
        write: bool,
        size: u64,
        limit: u64,
        time: Duration,
        cancel: &AtomicBool,
    ) -> io::Result<(u64, u64)> {
        let block = test.block as u64;
        let blocks = (size / block).max(1);
        let start = self.memory.as_ptr().align_offset(ALIGN);
        // Raw pointers from here on: Windows uses both blocks of memory while requests are running.
        let memory = self.memory[start..].as_mut_ptr();
        let mut requests = vec![OVERLAPPED::default(); test.queue];
        let requests = requests.as_mut_ptr();

        let mut idle: Vec<usize> = (0..test.queue).collect();
        let (mut sent, mut moved) = (0_u64, 0_u64);
        let mut error = None;
        let started = Instant::now();
        // Never leaves before every request has finished: the memory must outlive them.
        loop {
            while sent * block < limit
                && error.is_none()
                && started.elapsed() < time
                && !cancel.load(Ordering::Relaxed)
                && let Some(slot) = idle.pop()
            {
                let next = if test.random {
                    random(&mut self.seed)
                } else {
                    sent
                };
                let offset = next % blocks * block;
                // SAFETY: the slot is idle, so its request and its part of the memory are free,
                // and both stay in place until the request has finished.
                let ok = unsafe {
                    let request = requests.add(slot);
                    *request = OVERLAPPED::default();
                    (*request).Anonymous.Anonymous.Offset = offset as u32;
                    (*request).Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
                    let data = memory.add(slot * test.block);
                    let (file, length) = (self.file.as_raw_handle(), test.block as u32);
                    let none = std::ptr::null_mut();
                    if write {
                        WriteFile(file, data, length, none, request)
                    } else {
                        ReadFile(file, data, length, none, request)
                    }
                };
                // SAFETY: only reads this thread's last error.
                if ok == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
                    error = Some(io::Error::last_os_error());
                    idle.push(slot);
                } else {
                    sent += 1;
                }
            }
            if idle.len() == test.queue {
                break;
            }

            let (mut bytes, mut key, mut done) = (0, 0, std::ptr::null_mut());
            // SAFETY: the port is open and the out pointers are valid.
            let ok = unsafe {
                let port = self.port.as_raw_handle();
                GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut done, INFINITE)
            };
            if done.is_null() {
                continue;
            }
            if ok == 0 {
                error = Some(io::Error::last_os_error());
            }
            moved += u64::from(bytes);
            // SAFETY: every request sent to this port is one of `requests`.
            idle.push(unsafe { done.offset_from(requests) } as usize);
        }

        if let Some(error) = error {
            return Err(error);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let rate = moved as f64 / started.elapsed().as_secs_f64();
        Ok((moved, rate as u64))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("bytelens-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn every_test_reports_a_speed_and_the_file_is_gone() {
        let folder = folder("speed-small");
        let last = Cell::new(Speeds::default());
        let time = Duration::from_millis(20);
        let go = AtomicBool::new(false);
        run_with(&folder, 16 << 20, time, &go, &|s| last.set(s)).unwrap();
        assert!(
            last.get()
                .iter()
                .flatten()
                .all(|s| s.is_some_and(|s| s > 0))
        );
        // Fails if anything is left inside.
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_cancelled_test_leaves_no_file() {
        let folder = folder("speed-cancel");
        assert!(run(&folder, &AtomicBool::new(true), &|_| {}).is_err());
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    #[ignore = "writes up to 9 GB"]
    fn measures_a_real_disk() {
        let folder = folder("speed");
        let last = Cell::new(Speeds::default());
        run(&folder, &AtomicBool::new(false), &|s| last.set(s)).unwrap();
        for (test, speed) in TESTS.iter().zip(last.get()) {
            println!(
                "{:12} {:?}",
                test.code,
                speed.map(|s| s.unwrap() / 1_000_000)
            );
        }
        std::fs::remove_dir(&folder).unwrap();
    }
}
