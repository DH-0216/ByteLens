//! Asks Windows if anything inside a folder has changed, or what.

use std::ffi::OsString;
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{
    ERROR_IO_INCOMPLETE, ERROR_NOTIFY_ENUM_DIR, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_OLD_NAME,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
    FindFirstChangeNotificationW, FindNextChangeNotification, ReadDirectoryChangesW,
};
use windows_sys::Win32::System::IO::{
    CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;

/// What can change the size of a folder.
const SIZES: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE_FILE_NAME
    | FILE_NOTIFY_CHANGE_DIR_NAME
    | FILE_NOTIFY_CHANGE_SIZE
    | FILE_NOTIFY_CHANGE_LAST_WRITE
    // A cloud file that is downloaded, or freed, changes only these.
    | FILE_NOTIFY_CHANGE_ATTRIBUTES;

pub struct Watch(HANDLE);

// SAFETY: the handle belongs to the process, not to a thread.
unsafe impl Send for Watch {}

impl Watch {
    /// None if the folder is missing, or its drive cannot tell.
    pub fn new(folder: &Path) -> Option<Self> {
        let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated.
        let handle = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, SIZES) };
        (handle != INVALID_HANDLE_VALUE).then_some(Self(handle))
    }

    /// If anything has changed since the last call that said so, or since `new`.
    pub fn changed(&self) -> bool {
        // SAFETY: the handle is open until `drop`. Waits for 0 ms.
        if unsafe { WaitForSingleObject(self.0, 0) } == WAIT_TIMEOUT {
            return false;
        }
        // Windows remembers what changes before this call, so nothing is missed.
        // SAFETY: as above.
        unsafe { FindNextChangeNotification(self.0) };
        true
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: opened by `new` and closed only here.
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

/// Whether the drive of `path` is built in. False if Windows does not say.
pub fn stays(path: &Path) -> bool {
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    /// Where the kind of connection is in the answer (STORAGE_DEVICE_DESCRIPTOR).
    const BUS: usize = 7;
    /// FireWire, USB, SD card and MMC card.
    const UNPLUGGED: [u32; 4] = [4, 7, 12, 13];

    let text = path.to_string_lossy();
    let Some(letter) = text.get(..2).filter(|l| l.ends_with(':')) else {
        return false;
    };
    // Asking for no rights at all is enough, and works without admin rights.
    let volume = File::options()
        .access_mode(0)
        .open(format!(r"\\.\{letter}"));
    let Ok(volume) = volume else { return false };
    // All zero asks for the description of the device.
    let query = [0u32; 3];
    let mut answer = [0u32; 256];
    let mut bytes = 0;
    // SAFETY: the sizes are those of the two arrays, and the handle is open.
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            query.as_ptr().cast(),
            size_of_val(&query) as u32,
            answer.as_mut_ptr().cast(),
            size_of_val(&answer) as u32,
            &mut bytes,
            std::ptr::null_mut(),
        )
    };
    ok != 0 && bytes as usize >= (BUS + 1) * 4 && !UNPLUGGED.contains(&answer[BUS])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Made, renamed to this, or moved here.
    New,
    Edited,
    /// Deleted, renamed from this, or moved away.
    Gone,
}

pub enum News {
    Quiet,
    Changed(Vec<(Change, PathBuf)>),
    /// Too much changed at once, and Windows did not keep it.
    Missed,
    /// The folder or its drive is gone.
    Ended,
}

/// Like `Watch`, but says which files changed. Use it on one thread only: Windows stops the
/// request when the thread that made it ends.
pub struct Changes {
    root: PathBuf,
    folder: File,
    /// Windows writes to these two until the request is done, so they stay in one place.
    buffer: Vec<u32>,
    request: Box<OVERLAPPED>,
    asked: bool,
}

impl Changes {
    /// None if the folder is missing, or its drive cannot tell.
    pub fn new(root: &Path) -> Option<Self> {
        let folder = File::options()
            .access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(root)
            .ok()?;
        let mut changes = Self {
            root: root.to_owned(),
            folder,
            // Room for a few thousand changes between two calls of `next`.
            buffer: vec![0; 64 * 1024],
            request: Box::default(),
            asked: false,
        };
        changes.ask();
        changes.asked.then_some(changes)
    }

    fn ask(&mut self) {
        *self.request = OVERLAPPED::default();
        // SAFETY: no request is running, and both places stay valid until it is done: `drop`
        // waits for that.
        self.asked = unsafe {
            ReadDirectoryChangesW(
                self.folder.as_raw_handle(),
                self.buffer.as_mut_ptr().cast(),
                size_of_val(&self.buffer[..]) as u32,
                1,
                SIZES,
                std::ptr::null_mut(),
                &mut *self.request,
                None,
            )
        } != 0;
    }

    /// What happened since the last call. Does not wait.
    pub fn next(&mut self) -> News {
        if !self.asked {
            return News::Ended;
        }
        let mut bytes = 0;
        // SAFETY: the handle and the request are valid.
        let ok = unsafe {
            GetOverlappedResult(self.folder.as_raw_handle(), &*self.request, &mut bytes, 0)
        };
        let news = if ok != 0 && bytes > 0 {
            // Rounded up: the last name can end in the middle of a u32.
            News::Changed(self.read(bytes.div_ceil(4) as usize))
        } else {
            // SAFETY: takes no arguments.
            match unsafe { GetLastError() } {
                _ if ok != 0 => News::Missed,
                ERROR_IO_INCOMPLETE => return News::Quiet,
                ERROR_NOTIFY_ENUM_DIR => News::Missed,
                _ => {
                    self.asked = false;
                    return News::Ended;
                }
            }
        };
        // Windows remembers what changes before this call, so nothing is missed.
        self.ask();
        news
    }

    /// Reads a list of FILE_NOTIFY_INFORMATION: the distance to the next one in bytes, what
    /// happened, the length of the name in bytes, and the name.
    fn read(&self, length: usize) -> Vec<(Change, PathBuf)> {
        let mut list = Vec::new();
        let mut rest = &self.buffer[..length.min(self.buffer.len())];
        while let [next, action, bytes, name @ ..] = rest {
            let letters = name
                .iter()
                .flat_map(|two| [*two as u16, (*two >> 16) as u16]);
            let name: Vec<u16> = letters.take(*bytes as usize / 2).collect();
            let change = match *action {
                FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME => Change::Gone,
                FILE_ACTION_MODIFIED => Change::Edited,
                _ => Change::New,
            };
            list.push((change, self.root.join(OsString::from_wide(&name))));
            if *next == 0 {
                break;
            }
            rest = rest.get(*next as usize / 4..).unwrap_or_default();
        }
        list
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if self.asked {
            let mut bytes = 0;
            // SAFETY: the handle and the request are valid. Waits until Windows is done with them.
            unsafe {
                CancelIoEx(self.folder.as_raw_handle(), &*self.request);
                GetOverlappedResult(self.folder.as_raw_handle(), &*self.request, &mut bytes, 1);
            }
        }
    }
}
