//! What Windows calls the network behind each adapter (the Wi-Fi or hotspot name).
//! Read through the Network List Manager, which needs no location permission.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{SysFreeString, SysStringLen};
use windows_sys::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::core::{BSTR, GUID, HRESULT};

const CLSID_NETWORK_LIST_MANAGER: GUID = GUID::from_u128(0xDCB00C01_570F_4A9B_8D69_199FDBA5723B);
const IID_NETWORK_LIST_MANAGER: GUID = GUID::from_u128(0xDCB00000_570F_4A9B_8D69_199FDBA5723B);

// Method positions from netlistmgr.h. windows-sys has no COM interfaces, so they are called by slot.
const RELEASE: usize = 2;
const GET_NETWORK_CONNECTIONS: usize = 9; // INetworkListManager
const NEXT: usize = 8; // IEnumNetworkConnections
const GET_NETWORK: usize = 7; // INetworkConnection
const GET_ADAPTER_ID: usize = 12; // INetworkConnection
const GET_NAME: usize = 7; // INetwork

/// An owned COM pointer, released on drop.
struct Com(*mut c_void);

impl Com {
    /// # Safety
    /// `F` must be the signature of the method in `slot` of this interface.
    unsafe fn method<F: Copy>(&self, slot: usize) -> F {
        // SAFETY: a COM object starts with a pointer to its table of methods.
        unsafe {
            let table = *self.0.cast::<*const *const c_void>();
            std::mem::transmute_copy(&*table.add(slot))
        }
    }

    /// Calls a method whose only result is another interface.
    fn child(&self, slot: usize) -> Option<Com> {
        let mut out = null_mut();
        // SAFETY: only used with slots of this shape.
        let status = unsafe {
            let call: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                self.method(slot);
            call(self.0, &mut out)
        };
        (status >= 0 && !out.is_null()).then(|| Com(out))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: slot 2 of every COM interface is Release.
        unsafe {
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = self.method(RELEASE);
            release(self.0);
        }
    }
}

/// (adapter id, network name) for every current connection. Empty if Windows will not say.
pub fn network_names() -> Vec<(u128, String)> {
    // SAFETY: balanced by CoUninitialize below when it succeeds.
    let started = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
    let names = read();
    if started >= 0 {
        // SAFETY: every COM object from `read` has been released.
        unsafe { CoUninitialize() };
    }
    names
}

fn read() -> Vec<(u128, String)> {
    let mut names = Vec::new();
    let mut manager = null_mut();
    // SAFETY: the ids are the documented ones and `manager` receives the interface.
    let status = unsafe {
        CoCreateInstance(
            &CLSID_NETWORK_LIST_MANAGER,
            null_mut(),
            CLSCTX_ALL,
            &IID_NETWORK_LIST_MANAGER,
            &mut manager,
        )
    };
    if status < 0 {
        return names;
    }
    let Some(connections) = Com(manager).child(GET_NETWORK_CONNECTIONS) else {
        return names;
    };
    loop {
        let (mut item, mut fetched) = (null_mut(), 0u32);
        // SAFETY: asks for one item; the signature is IEnumNetworkConnections::Next.
        let status = unsafe {
            let next: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *mut *mut c_void,
                *mut u32,
            ) -> HRESULT = connections.method(NEXT);
            next(connections.0, 1, &mut item, &mut fetched)
        };
        if status != 0 || fetched == 0 {
            return names;
        }
        let connection = Com(item);
        let mut id = GUID::from_u128(0);
        // SAFETY: the signature is INetworkConnection::GetAdapterId.
        let status = unsafe {
            let get: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT =
                connection.method(GET_ADAPTER_ID);
            get(connection.0, &mut id)
        };
        if status >= 0
            && let Some(name) = connection.child(GET_NETWORK).and_then(|n| name_of(&n))
        {
            names.push((guid_number(&id), name));
        }
    }
}

fn name_of(network: &Com) -> Option<String> {
    let mut text: BSTR = std::ptr::null();
    // SAFETY: the signature is INetwork::GetName; the string is ours to free.
    unsafe {
        let get: unsafe extern "system" fn(*mut c_void, *mut BSTR) -> HRESULT =
            network.method(GET_NAME);
        if get(network.0, &mut text) < 0 || text.is_null() {
            return None;
        }
        let wide = std::slice::from_raw_parts(text, SysStringLen(text) as usize);
        let name = String::from_utf16_lossy(wide);
        SysFreeString(text);
        Some(name)
    }
}

pub fn guid_number(id: &GUID) -> u128 {
    u128::from(id.data1) << 96
        | u128::from(id.data2) << 80
        | u128::from(id.data3) << 64
        | u128::from(u64::from_be_bytes(id.data4))
}
