//! "Am I running as admin?" and starting again elevated.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::w;

pub fn is_admin() -> bool {
    // SAFETY: takes no arguments.
    unsafe { IsUserAnAdmin() != 0 }
}

/// Quotes one argument. A trailing backslash, as in `C:\`, would otherwise escape the quote.
fn quote(argument: &str) -> String {
    let argument = argument.replace('"', "");
    let slashes = argument.len() - argument.trim_end_matches('\\').len();
    format!("\"{argument}{}\"", "\\".repeat(slashes))
}

/// Starts an elevated copy, passing the argument on. Returns false if the user declined the Windows prompt.
pub fn restart_as_admin(argument: Option<&OsStr>) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let parameters = argument.map(|a| quote(&a.to_string_lossy()));
    run_as_admin(exe.as_os_str(), &parameters.unwrap_or_default())
}

/// Starts a program elevated. Windows asks first, unless ByteLens is elevated itself.
pub fn run_as_admin(program: &OsStr, parameters: &str) -> bool {
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (file, parameters) = (wide(program), wide(parameters.as_ref()));
    // SAFETY: the strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w!("runas"),
            file.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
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
