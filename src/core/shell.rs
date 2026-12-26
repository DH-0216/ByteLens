//! Handing things to the Windows shell.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
use windows_sys::core::GUID;

/// Explorer. It passes work to the desktop shell, so what it opens does not run as
/// administrator even though ByteLens does.
pub fn explorer() -> Command {
    // Full path: a bare name would run an explorer.exe placed next to ByteLens first.
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Command::new(std::path::Path::new(&windows).join("explorer.exe"))
}

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    let _ = explorer().arg(url).spawn();
}

/// Where a folder such as Downloads really is; OneDrive and the user can move it.
/// None if it does not exist.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut path = std::ptr::null_mut();
    // SAFETY: on success Windows points `path` at a string ending in 0. It must be freed either way.
    unsafe {
        let result = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path);
        let folder = (result == 0).then(|| {
            let length = (0..).take_while(|&i| *path.add(i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(path, length)).into()
        });
        CoTaskMemFree(path.cast());
        folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_windows_folder() {
        let id = windows_sys::Win32::UI::Shell::FOLDERID_Windows;
        let expected = std::env::var("SystemRoot").unwrap().to_lowercase();
        let found = known_folder(&id).unwrap();
        assert_eq!(found.to_string_lossy().to_lowercase(), expected);
    }
}
