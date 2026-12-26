//! Asks Windows if anything inside a folder has changed.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
    FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;

pub struct Watch(HANDLE);

// SAFETY: the handle belongs to the process, not to a thread.
unsafe impl Send for Watch {}

impl Watch {
    /// None if the folder is missing, or its drive cannot tell.
    pub fn new(folder: &Path) -> Option<Self> {
        let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let changes = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            // A cloud file that is downloaded, or freed, changes only these.
            | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        // SAFETY: `wide` is NUL-terminated.
        let handle = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, changes) };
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
