//! One copy at a time: opening ByteLens again shows the window that is already running.

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::core::w;

/// Opens the event the copies share, and says whether another copy had already made it.
fn event() -> (HANDLE, bool) {
    // SAFETY: the name ends in NUL; null means default security.
    unsafe {
        let event = CreateEventW(std::ptr::null(), 0, 0, w!("Local\\ByteLens show window"));
        (event, GetLastError() == ERROR_ALREADY_EXISTS)
    }
}

/// Asks a copy that is already running to show its window. Returns false if there is none.
pub fn show_running() -> bool {
    // The handle stays open until exit on purpose: it is what tells the next copy about this one.
    let (event, exists) = event();
    // SAFETY: `event` is a valid handle when `exists` is true.
    exists && unsafe { SetEvent(event) } != 0
}

/// Calls `show` each time another copy is opened.
pub fn listen(show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let (event, _) = event();
        // SAFETY: the handle is never closed. A null one makes the wait fail, which ends the loop.
        while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
            show();
        }
    });
}
