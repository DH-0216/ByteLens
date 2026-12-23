//! Downloads over HTTPS with WinINet, which uses the proxy and certificates of Windows.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinInet::{
    HTTP_QUERY_FLAG_NUMBER, HTTP_QUERY_STATUS_CODE, HttpQueryInfoW, INTERNET_FLAG_NO_CACHE_WRITE,
    INTERNET_FLAG_NO_COOKIES, INTERNET_FLAG_NO_UI, INTERNET_FLAG_RELOAD, INTERNET_FLAG_SECURE,
    INTERNET_OPEN_TYPE_PRECONFIG, InternetCloseHandle, InternetOpenUrlW, InternetOpenW,
    InternetReadFile,
};
use windows_sys::core::w;

const OFFLINE: &str = "Could not reach GitHub. Check your internet connection and try again.";

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() {
            return Err(OFFLINE.into());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and closed only here.
        unsafe { InternetCloseHandle(self.0) };
    }
}

/// `progress` gets the bytes read so far, and stops the download by returning false.
pub fn get(url: &str, progress: impl Fn(u64) -> bool) -> Result<Vec<u8>, String> {
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let flags = INTERNET_FLAG_SECURE
        | INTERNET_FLAG_RELOAD
        | INTERNET_FLAG_NO_CACHE_WRITE
        | INTERNET_FLAG_NO_COOKIES
        | INTERNET_FLAG_NO_UI;
    // SAFETY: the strings end in NUL; null means no proxy override and no extra headers.
    let (_session, request) = unsafe {
        let session = Handle::new(InternetOpenW(
            w!("ByteLens"), // GitHub refuses requests without a user agent.
            INTERNET_OPEN_TYPE_PRECONFIG,
            null(),
            null(),
            0,
        ))?;
        let request = InternetOpenUrlW(session.0, url.as_ptr(), null(), 0, flags, 0);
        (session, Handle::new(request)?)
    };

    let mut status = 0u32;
    let mut size = size_of_val(&status) as u32;
    // SAFETY: the flag makes the answer a u32, and `size` is the size of `status`.
    let known = unsafe {
        HttpQueryInfoW(
            request.0,
            HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER,
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        )
    };
    if known == 0 || status != 200 {
        return Err(format!(
            "GitHub could not answer (status {status}). Try again later."
        ));
    }

    let mut body = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        let mut read = 0;
        // SAFETY: `chunk` is as long as the size passed in.
        let ok = unsafe {
            InternetReadFile(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            return Err(OFFLINE.into());
        }
        if read == 0 {
            return Ok(body);
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if !progress(body.len() as u64) {
            return Err("The download was cancelled.".into());
        }
    }
}
