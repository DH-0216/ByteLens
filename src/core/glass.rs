//! The Windows 11 glass behind the window.

use std::ptr::{from_mut, from_ref};

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_NCACTIVATE};

use crate::core::settings::Backdrop;

/// Windows 11 22H2 is the first version with a documented way to ask for glass.
pub fn supported() -> bool {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: the struct is valid and says its own size.
    unsafe { RtlGetVersion(&mut version) };
    version.dwBuildNumber >= 22621
}

/// Whether the glass and title bar are dark now. None if Windows does not say.
pub fn is_dark(window: HWND) -> Option<bool> {
    let mut dark = 0i32;
    let attribute = DWMWA_USE_IMMERSIVE_DARK_MODE as u32;
    // SAFETY: the attribute is written to the 4 bytes of `dark`.
    let result = unsafe { DwmGetWindowAttribute(window, attribute, from_mut(&mut dark).cast(), 4) };
    (result == 0).then_some(dark != 0)
}

/// Puts the glass behind the window. The title bar takes the same look, dark or light.
pub fn apply(window: HWND, backdrop: Backdrop, dark: bool) {
    let kind = match backdrop {
        Backdrop::Solid => DWMSBT_NONE,
        Backdrop::Mica => DWMSBT_TABBEDWINDOW,
        Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    for (attribute, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark)),
        (DWMWA_SYSTEMBACKDROP_TYPE, kind),
    ] {
        // SAFETY: both attributes take a pointer to 4 bytes. An older Windows only returns an error.
        unsafe { DwmSetWindowAttribute(window, attribute as u32, from_ref(&value).cast(), 4) };
    }
    // SAFETY: called on the thread of the window, and Windows drops the hook with the window.
    unsafe {
        if backdrop == Backdrop::Solid {
            RemoveWindowSubclass(window, Some(stay_glass), 0);
        } else {
            SetWindowSubclass(window, Some(stay_glass), 0, 0);
        }
    }
}

/// Windows paints the glass of an inactive window in one flat color. This tells it the window is
/// still active, after winit has seen the real message.
unsafe extern "system" fn stay_glass(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: passes on what Windows sent.
    unsafe {
        let result = DefSubclassProc(window, message, wparam, lparam);
        if message == WM_NCACTIVATE && wparam == 0 {
            return DefWindowProcW(window, message, 1, lparam);
        }
        result
    }
}
