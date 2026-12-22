//! Handing things to the Windows shell.

use std::process::Command;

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
