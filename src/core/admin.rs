//! "Am I running as admin?" and restarting elevated.

use std::ffi::OsStr;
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

/// Makes the elevated copy open on the Network page.
pub const NETWORK_ARGUMENT: &str = "--network";

/// Quotes one argument. A trailing backslash, as in `C:\`, would otherwise escape the quote.
fn quote(argument: &str) -> String {
    let argument = argument.replace('"', "");
    let slashes = argument.len() - argument.trim_end_matches('\\').len();
    format!("\"{argument}{}\"", "\\".repeat(slashes))
}

/// Starts an elevated copy with one argument. Returns false if the user declined the Windows prompt.
pub fn restart_as_admin(argument: &OsStr) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("runas".as_ref()), wide(exe.as_os_str()));
    let parameters = wide(quote(&argument.to_string_lossy()).as_ref());
    let null = std::ptr::null();
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            0,
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            null,
            1,
        )
    };
    result > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_arguments_keep_their_backslashes() {
        assert_eq!(quote(r"C:\a b"), r#""C:\a b""#);
        assert_eq!(quote(r"C:\"), r#""C:\\""#);
    }
}
