//! Phase A: totals per adapter.

use std::io;

use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;

use super::model::Adapter;
use super::names::{guid_number, network_names};

fn wide_to_string(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// Physical adapters only: virtual and filter interfaces would count the same traffic twice.
pub fn adapters() -> io::Result<Vec<Adapter>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: on success Windows allocates the table, which is freed below.
    let status = unsafe { GetIfTable2(&mut table) };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // SAFETY: the table holds NumEntries rows starting at Table.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let names = network_names();
    let adapters = rows
        .iter()
        // Bit 0 of the flags is HardwareInterface.
        .filter(|row| row.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
        .map(|row| Adapter {
            // SAFETY: every bit pattern is a valid u64.
            id: unsafe { row.InterfaceLuid.Value },
            name: wide_to_string(&row.Alias),
            description: wide_to_string(&row.Description),
            connected: row.OperStatus == IfOperStatusUp,
            network: names
                .iter()
                .find(|(id, _)| *id == guid_number(&row.InterfaceGuid))
                .map(|(_, name)| name.clone()),
            received: row.InOctets,
            sent: row.OutOctets,
        })
        .collect();
    // SAFETY: allocated by GetIfTable2 and not used after this.
    unsafe { FreeMibTable(table.cast()) };
    Ok(adapters)
}

/// Bytes per second (down, up) between two readings `seconds` apart.
pub fn speed(before: &[Adapter], now: &[Adapter], seconds: f64) -> (f64, f64) {
    let (mut down, mut up) = (0, 0);
    for adapter in now {
        // A new adapter has no earlier reading; a reset counter goes backwards.
        if let Some(old) = before.iter().find(|a| a.id == adapter.id) {
            down += adapter.received.saturating_sub(old.received);
            up += adapter.sent.saturating_sub(old.sent);
        }
    }
    let seconds = seconds.max(0.001);
    (down as f64 / seconds, up as f64 / seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(id: u64, received: u64, sent: u64) -> Adapter {
        Adapter {
            id,
            name: String::new(),
            description: String::new(),
            connected: true,
            network: None,
            received,
            sent,
        }
    }

    #[test]
    fn speed_ignores_new_adapters_and_reset_counters() {
        let before = [adapter(1, 1000, 500), adapter(2, 9000, 9000)];
        let now = [
            adapter(1, 3000, 600),
            adapter(2, 0, 0),
            adapter(3, 700, 700),
        ];
        assert_eq!(speed(&before, &now, 2.0), (1000.0, 50.0));
    }

    #[test]
    fn reads_the_adapter_table() {
        let found = adapters().unwrap();
        assert!(found.iter().all(|a| !a.name.is_empty()));
        // Printed with `cargo test -- --nocapture`, to check names against Windows.
        for a in found.iter().filter(|a| a.connected) {
            println!("{}: {:?}", a.name, a.network);
        }
    }
}
