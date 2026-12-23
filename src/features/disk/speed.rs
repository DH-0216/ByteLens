//! Read and write speed test, on a temporary file that Windows deletes when it is closed.

use std::fs::OpenOptions;
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Bytes per second.
pub struct Speed {
    pub read: u64,
    pub write: u64,
}

/// The most the test writes.
pub const FILE_SIZE: u64 = 1 << 30;
const BLOCK: usize = 8 << 20;
/// Slow disks stop here, for each direction.
const TIME_LIMIT: Duration = Duration::from_secs(5);

/// One large block after another. Skips the Windows file cache, so it measures the disk.
pub fn test(folder: &Path, cancel: &AtomicBool) -> io::Result<Speed> {
    const NO_BUFFERING: u32 = 0x2000_0000;
    const WRITE_THROUGH: u32 = 0x8000_0000;
    // Removes the file even if ByteLens is closed or crashes during the test.
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    // Unbuffered files need memory aligned to the disk's sector size.
    const ALIGN: usize = 4096;

    let name = format!("bytelens-speed-test-{}.tmp", std::process::id());
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(NO_BUFFERING | WRITE_THROUGH | DELETE_ON_CLOSE)
        .open(folder.join(name))?;

    // Noise, because some disks compress and would look faster on zeros.
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut memory: Vec<u8> = (0..(BLOCK + ALIGN) / 8)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed.to_le_bytes()
        })
        .collect();
    let start = memory.as_ptr().align_offset(ALIGN);
    let block = &mut memory[start..start + BLOCK];

    let (written, write) = measure(FILE_SIZE, cancel, || file.write_all(block))?;
    file.rewind()?;
    let (_, read) = measure(written, cancel, || file.read_exact(block))?;
    Ok(Speed { read, write })
}

/// Repeats `step`, which moves one block. Returns the bytes moved and the bytes per second.
fn measure(
    limit: u64,
    cancel: &AtomicBool,
    mut step: impl FnMut() -> io::Result<()>,
) -> io::Result<(u64, u64)> {
    let started = Instant::now();
    let mut bytes = 0;
    while bytes < limit && started.elapsed() < TIME_LIMIT {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        step()?;
        bytes += BLOCK as u64;
    }
    Ok((
        bytes,
        (bytes as f64 / started.elapsed().as_secs_f64()) as u64,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("bytelens-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_cancelled_test_leaves_no_file() {
        let folder = folder("speed-cancel");
        assert!(test(&folder, &AtomicBool::new(true)).is_err());
        // Fails if anything is left inside.
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    #[ignore = "writes 1 GB"]
    fn measures_a_real_disk_and_leaves_no_file() {
        let folder = folder("speed");
        let speed = test(&folder, &AtomicBool::new(false)).unwrap();
        println!("read {} write {} MB/s", speed.read >> 20, speed.write >> 20);
        assert!(speed.read > 0 && speed.write > 0);
        std::fs::remove_dir(&folder).unwrap();
    }
}
