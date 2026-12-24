//! The Windows 11 glass behind the window.

use std::ptr::from_ref;

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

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
}
