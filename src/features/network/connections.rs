//! Phase B: connection to app mapping. TCP only: Windows keeps no remote address for UDP.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use super::model::Connection;

/// Every process name by id. Unlike opening each process, this needs no admin rights.
pub fn process_names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    // SAFETY: the snapshot handle is checked, used with a correctly sized entry, then closed.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let name = &entry.szExeFile;
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            names.insert(entry.th32ProcessID, String::from_utf16_lossy(&name[..end]));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    names
}

/// The raw table for one address family: a u32 row count followed by the rows.
fn tcp_table(family: u16) -> io::Result<Vec<u32>> {
    let mut size = 0u32;
    let mut buffer: Vec<u32> = Vec::new();
    // The table can grow between asking for its size and reading it.
    for _ in 0..5 {
        let pointer = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast()
        };
        // SAFETY: `size` never exceeds the buffer's length in bytes.
        let status = unsafe {
            GetExtendedTcpTable(
                pointer,
                &mut size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        match status {
            0 if !buffer.is_empty() => return Ok(buffer),
            0 | ERROR_INSUFFICIENT_BUFFER => buffer = vec![0; (size as usize).div_ceil(4).max(1)],
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
    Err(io::Error::other("the connection table kept changing"))
}

fn rows<T>(table: &[u32]) -> &[T] {
    let count = table.first().map_or(0, |&n| n as usize);
    let fits = table.len().saturating_sub(1) * 4 / size_of::<T>();
    // SAFETY: both row types are made of u32s and bytes, so alignment 4 is enough, and the
    // count is capped to what the buffer holds.
    unsafe { std::slice::from_raw_parts(table.as_ptr().add(1).cast(), count.min(fits)) }
}

fn state_name(state: u32) -> &'static str {
    match state {
        3 => "Connecting",
        4 => "Accepting",
        5 => "Established",
        6 | 7 | 10 => "Closing",
        8 => "Waiting for app to close",
        9 | 11 => "Closing",
        12 => "Closed",
        _ => "Other",
    }
}

/// The port is in network byte order in the low 16 bits.
fn address(ip: IpAddr, port: u32) -> SocketAddr {
    SocketAddr::new(ip.to_canonical(), u16::from_be(port as u16))
}

/// `names` are the running processes, from [`process_names`].
pub fn connections(names: &HashMap<u32, String>) -> io::Result<Vec<Connection>> {
    let connection = |pid: u32, state: u32, local, remote| Connection {
        pid,
        app: names
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| format!("Process {pid}")),
        local,
        remote,
        state: state_name(state),
    };

    let mut found = Vec::new();
    let table = tcp_table(AF_INET)?;
    for row in rows::<MIB_TCPROW_OWNER_PID>(&table) {
        let ip = |raw: u32| IpAddr::V4(Ipv4Addr::from(raw.to_ne_bytes()));
        found.push(connection(
            row.dwOwningPid,
            row.dwState,
            address(ip(row.dwLocalAddr), row.dwLocalPort),
            address(ip(row.dwRemoteAddr), row.dwRemotePort),
        ));
    }
    let table = tcp_table(AF_INET6)?;
    for row in rows::<MIB_TCP6ROW_OWNER_PID>(&table) {
        let ip = |raw: [u8; 16]| IpAddr::V6(Ipv6Addr::from(raw));
        found.push(connection(
            row.dwOwningPid,
            row.dwState,
            address(ip(row.ucLocalAddr), row.dwLocalPort),
            address(ip(row.ucRemoteAddr), row.dwRemotePort),
        ));
    }
    // Id 0 holds the leftovers of closed connections: no app has them open.
    found.retain(|c| c.pid != 0);
    // Live connections to other machines first.
    found.sort_by_cached_key(|c| {
        let idle = c.state != "Established";
        let local = c.remote.ip().is_loopback();
        (idle, local, c.app.to_lowercase(), c.remote)
    });
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_our_own_connection_for_both_address_families() {
        for host in ["127.0.0.1:0", "[::1]:0"] {
            let listener = std::net::TcpListener::bind(host).unwrap();
            let server = listener.local_addr().unwrap();
            let client = std::net::TcpStream::connect(server).unwrap();
            let _accepted = listener.accept().unwrap();

            let found = connections(&process_names()).unwrap();
            let ours = found
                .iter()
                .find(|c| c.local == client.local_addr().unwrap())
                .expect("connection not listed");
            assert_eq!(ours.remote, server);
            assert_eq!(ours.pid, std::process::id());
            assert_eq!(ours.state, "Established");
            assert!(ours.app.contains("bytelens"), "{}", ours.app);
        }
    }
}
