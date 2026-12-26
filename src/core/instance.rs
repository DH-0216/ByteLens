//! One copy at a time: opening ByteLens again shows the window that is already running.

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LocalFree, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::core::{PCWSTR, w};

const NAME: PCWSTR = w!("Local\\ByteLens show window");

/// Lets the signed-in user and administrators use the event, also from a program without admin
/// rights ("ME", medium). By default Windows keeps those away from what an elevated copy makes.
/// All they can do with it is show the window.
const ACCESS: PCWSTR = w!("D:(A;;GA;;;IU)(A;;GA;;;BA)S:(ML;;NW;;;ME)");

/// Opens the event the copies share, and says whether another copy had already made it.
fn event(name: PCWSTR) -> (HANDLE, bool) {
    let mut security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    // SAFETY: the strings end in NUL, and the descriptor is freed after its last use. If it cannot
    // be made it stays null, which means default security.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            ACCESS,
            SDDL_REVISION_1,
            &mut security.lpSecurityDescriptor,
            std::ptr::null_mut(),
        );
        let event = CreateEventW(&security, 0, 0, name);
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        LocalFree(security.lpSecurityDescriptor);
        (event, exists)
    }
}

/// Asks a copy that is already running to show its window. Returns false if there is none.
pub fn show_running() -> bool {
    signal(NAME)
}

/// Only opens the event. Making it here would look like a running copy to the elevated one.
fn signal(name: PCWSTR) -> bool {
    // SAFETY: the name ends in NUL, and a handle that is not null is valid until closed.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name);
        if event.is_null() {
            return false;
        }
        let shown = SetEvent(event) != 0;
        CloseHandle(event);
        shown
    }
}

/// Makes this the running copy. Returns false if there is one already, and shows that one.
pub fn claim() -> bool {
    // The handle stays open until exit on purpose: it is what tells the next copy about this one.
    let (event, exists) = event(NAME);
    // SAFETY: `event` is a valid handle when `exists` is true.
    !(exists && unsafe { SetEvent(event) } != 0)
}

/// Calls `show` each time another copy is opened.
pub fn listen(show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let (event, _) = event(NAME);
        // SAFETY: the handle is never closed. A null one makes the wait fail, which ends the loop.
        while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
            show();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_running_copy_is_signaled() {
        let name = w!("Local\\ByteLens test");
        assert!(!signal(name));
        // Asking must not make the event.
        let (first, exists) = event(name);
        assert!(!first.is_null() && !exists);
        assert!(signal(name));
        // SAFETY: a valid handle, not waited on for longer than 0 ms.
        assert_eq!(unsafe { WaitForSingleObject(first, 0) }, WAIT_OBJECT_0);
        assert!(event(name).1);
    }
}
