//! Starting ByteLens when the user signs in to Windows.

use std::io;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::core::{PCWSTR, w};

/// Passed when Windows starts ByteLens, so it can open in the tray.
pub const FLAG: &str = "--startup";

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("ByteLens");

pub fn requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| a == FLAG)
}

/// The registry text that starts this copy of ByteLens, ending in NUL.
fn command() -> io::Result<Vec<u16>> {
    let exe = std::env::current_exe()?;
    let text = format!("\"{}\" {FLAG}\0", exe.display());
    Ok(text.encode_utf16().collect())
}

/// False when the entry points at another copy, such as one that has been moved since.
pub fn is_on() -> bool {
    let mut value = [0u16; 1024];
    let mut bytes = size_of_val(&value) as u32;
    // SAFETY: the strings end in NUL and `bytes` is the size of `value`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    result == ERROR_SUCCESS && command().is_ok_and(|c| value[..bytes as usize / 2] == c)
}

pub fn set(on: bool) -> io::Result<()> {
    let result = if on {
        let command = command()?;
        let bytes = size_of_val(&command[..]) as u32;
        // SAFETY: the strings end in NUL and `bytes` is the size of `command`.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                KEY,
                NAME,
                REG_SZ,
                command.as_ptr().cast(),
                bytes,
            )
        }
    } else {
        // SAFETY: the strings end in NUL.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) }
    };
    match result {
        ERROR_SUCCESS => Ok(()),
        ERROR_FILE_NOT_FOUND if !on => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes the real sign-in entry of the test program's name for a moment.
    /// Run with: cargo test startup -- --ignored
    #[test]
    #[ignore = "writes to the registry of this user"]
    fn turns_on_and_off() {
        set(true).unwrap();
        assert!(is_on());
        set(false).unwrap();
        assert!(!is_on());
        set(false).unwrap();
    }
}
