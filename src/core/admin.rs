//! "Am I running as admin?" and restarting elevated.

use std::os::windows::ffi::OsStrExt;

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(
        window: isize,
        verb: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}

pub fn is_admin() -> bool {
    // SAFETY: takes no arguments.
    unsafe { IsUserAnAdmin() != 0 }
}

/// Starts an elevated copy. Returns false if the user declined the Windows prompt.
pub fn restart_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("runas".as_ref()), wide(exe.as_os_str()));
    let null = std::ptr::null();
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), null, null, 1) };
    result > 32
}
