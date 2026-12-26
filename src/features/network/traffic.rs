//! Bytes sent and received per process and connection, from Windows event tracing.
//! Needs admin rights.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_CONTROL_CODE_ENABLE_PROVIDER,
    EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD,
    PROCESS_TRACE_MODE_REAL_TIME, PROCESSTRACE_HANDLE, ProcessTrace, StartTraceW,
    WNODE_FLAG_TRACED_GUID,
};
use windows_sys::core::GUID;

/// Microsoft-Windows-Kernel-Network.
const PROVIDER: GUID = GUID::from_u128(0x7DD42A49_5329_4832_8DFD_43D979153A88);
/// Fixed, so a session left behind by a crash can be found and stopped.
const SESSION: &str = "ByteLens-Network";

/// A process and the two ends of its traffic, lower address first. Events and the connection
/// table may disagree on which end is "source", so the order carries no meaning.
pub type Key = (u32, SocketAddr, SocketAddr);

/// Bytes since the counters were last emptied, as (received, sent).
pub type Totals = HashMap<Key, (u64, u64)>;

pub fn key(pid: u32, a: SocketAddr, b: SocketAddr) -> Key {
    (pid, a.min(b), a.max(b))
}

/// (key, size, is_receive) from one event. None for other events and for loopback traffic.
fn decode(id: u16, data: &[u8]) -> Option<(Key, u64, bool)> {
    // TCP send/receive over IPv4 and IPv6, then the same for UDP.
    let (v6, receive) = match id {
        10 | 42 => (false, false),
        11 | 43 => (false, true),
        26 | 58 => (true, false),
        27 | 59 => (true, true),
        _ => return None,
    };
    // PID, size, destination, source, destination port, source port.
    let width = if v6 { 16 } else { 4 };
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let ip = |at: usize| -> Option<IpAddr> {
        let bytes = data.get(at..at + width)?;
        Some(if v6 {
            IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?)).to_canonical()
        } else {
            IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?))
        })
    };
    let port = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));

    let (to, from) = (ip(8)?, ip(8 + width)?);
    if to.is_loopback() && from.is_loopback() {
        return None;
    }
    let ports = 8 + 2 * width;
    let to = SocketAddr::new(to, port(ports)?);
    let from = SocketAddr::new(from, port(ports + 2)?);
    Some((key(number(0)?, to, from), u64::from(number(4)?), receive))
}

fn add(totals: &Mutex<Totals>, (key, size, receive): (Key, u64, bool)) {
    let mut totals = totals.lock().unwrap_or_else(|e| e.into_inner());
    let entry = totals.entry(key).or_default();
    if receive {
        entry.0 += size;
    } else {
        entry.1 += size;
    }
}

/// # Safety
/// Windows calls this with a valid record whose context is the `Mutex<Totals>` given to
/// `OpenTraceW`.
unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // SAFETY: see above.
    let record = unsafe { &*record };
    let provider = &record.EventHeader.ProviderId;
    if (provider.data1, provider.data4) != (PROVIDER.data1, PROVIDER.data4)
        || record.UserData.is_null()
    {
        return;
    }
    // SAFETY: the record holds UserDataLength bytes at UserData.
    let data = unsafe {
        std::slice::from_raw_parts(record.UserData.cast::<u8>(), record.UserDataLength.into())
    };
    if let Some(found) = decode(record.EventHeader.EventDescriptor.Id, data) {
        // SAFETY: the consumer thread keeps this alive while events arrive.
        add(
            unsafe { &*record.UserContext.cast::<Mutex<Totals>>() },
            found,
        );
    }
}

/// EVENT_TRACE_PROPERTIES must be followed by room for the session name.
#[repr(C)]
struct Properties {
    trace: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

impl Properties {
    fn new() -> Self {
        // SAFETY: plain data for which all zeroes is valid.
        let mut p: Self = unsafe { std::mem::zeroed() };
        p.trace.Wnode.BufferSize = size_of::<Self>() as u32;
        p.trace.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.trace.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        // Deliver buffered events at least once a second.
        p.trace.FlushTimer = 1;
        p.trace.LoggerNameOffset = std::mem::offset_of!(Self, name) as u32;
        p
    }
}

fn session_name() -> Vec<u16> {
    SESSION.encode_utf16().chain([0]).collect()
}

fn stop_session() {
    let mut properties = Properties::new();
    // SAFETY: the name is NUL-terminated and the properties have room for Windows to write.
    unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            session_name().as_ptr(),
            &mut properties.trace,
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

fn check(status: u32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

/// A running trace session. Dropping it stops the session, which outlives the process otherwise.
pub struct Trace {
    totals: Arc<Mutex<Totals>>,
    /// Set when the session ends while this is still alive.
    lost: Arc<AtomicBool>,
}

impl Trace {
    pub fn start() -> io::Result<Self> {
        stop_session();
        let mut name = session_name();
        let mut properties = Properties::new();
        let mut session = CONTROLTRACE_HANDLE { Value: 0 };
        // SAFETY: valid name, properties and output handle.
        check(unsafe { StartTraceW(&mut session, name.as_ptr(), &mut properties.trace) })?;
        // From here on, an early return drops `trace` and so stops the session.
        let trace = Self {
            totals: Arc::default(),
            lost: Arc::default(),
        };
        // SAFETY: the session is running and the provider id is valid. Level 4 is
        // "information", and a keyword of 0 means every event.
        check(unsafe {
            EnableTraceEx2(
                session,
                &PROVIDER,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                4,
                0,
                0,
                0,
                std::ptr::null(),
            )
        })?;

        // SAFETY: plain data for which all zeroes is valid.
        let mut log: EVENT_TRACE_LOGFILEW = unsafe { std::mem::zeroed() };
        log.LoggerName = name.as_mut_ptr();
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        log.Context = Arc::as_ptr(&trace.totals).cast_mut().cast::<c_void>();
        // SAFETY: `log` and the name are valid for the duration of the call.
        let consumer = unsafe { OpenTraceW(&mut log) };
        if consumer.Value == u64::MAX {
            return Err(io::Error::last_os_error());
        }
        let (totals, lost) = (trace.totals.clone(), trace.lost.clone());
        std::thread::spawn(move || {
            let consumer: PROCESSTRACE_HANDLE = consumer;
            // SAFETY: blocks until the session stops. `totals` outlives every callback.
            unsafe {
                ProcessTrace(&consumer, 1, std::ptr::null(), std::ptr::null());
                CloseTrace(consumer);
            }
            lost.store(true, Ordering::Relaxed);
            drop(totals);
        });
        Ok(trace)
    }

    /// True once something else has stopped the session, such as a second ByteLens window
    /// taking over its name.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// The counters, emptied by whoever reads them.
    pub fn totals(&self) -> Arc<Mutex<Totals>> {
        self.totals.clone()
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        // A lost session's name may now belong to another window.
        if !self.lost() {
            stop_session();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(pid: u32, size: u32, to: &[u8], from: &[u8], ports: (u16, u16)) -> Vec<u8> {
        let mut data = [pid.to_le_bytes(), size.to_le_bytes()].concat();
        data.extend_from_slice(to);
        data.extend_from_slice(from);
        data.extend(ports.0.to_be_bytes());
        data.extend(ports.1.to_be_bytes());
        data
    }

    fn at(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    #[test]
    fn decodes_both_families_and_directions() {
        let data = event(7, 1500, &[1, 2, 3, 4], &[10, 0, 0, 2], (443, 50000));
        let expected = key(7, at("10.0.0.2:50000"), at("1.2.3.4:443"));
        assert_eq!(decode(10, &data), Some((expected, 1500, false)));
        assert_eq!(decode(43, &data), Some((expected, 1500, true)));

        let (to, from) = (Ipv6Addr::from(1u128 << 120), Ipv6Addr::from(2u128 << 120));
        let data = event(8, 9, &to.octets(), &from.octets(), (443, 60000));
        let expected = key(8, (from, 60000).into(), (to, 443).into());
        assert_eq!(decode(27, &data), Some((expected, 9, true)));
    }

    #[test]
    fn ignores_loopback_other_events_and_short_data() {
        let loopback = event(7, 10, &[127, 0, 0, 1], &[127, 0, 0, 1], (1, 2));
        assert_eq!(decode(10, &loopback), None);
        let data = event(7, 10, &[1, 2, 3, 4], &[10, 0, 0, 2], (1, 2));
        assert_eq!(decode(12, &data), None);
        assert_eq!(decode(10, &data[..15]), None);
    }

    #[test]
    fn sums_received_and_sent_apart() {
        let totals = Mutex::new(Totals::new());
        let k = key(1, at("1.1.1.1:1"), at("2.2.2.2:2"));
        add(&totals, (k, 10, true));
        add(&totals, (k, 5, true));
        add(&totals, (k, 3, false));
        assert_eq!(totals.lock().unwrap()[&k], (15, 3));
    }

    /// Run from an administrator terminal: `cargo test counts_real_traffic -- --ignored`.
    #[test]
    #[ignore = "needs admin rights and internet access"]
    fn counts_real_traffic() {
        use std::io::{Read, Write};

        let trace = Trace::start().unwrap();
        let mut stream = std::net::TcpStream::connect("example.com:80").unwrap();
        let request = b"GET / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n";
        stream.write_all(request).unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));

        let ours = key(
            std::process::id(),
            stream.local_addr().unwrap(),
            stream.peer_addr().unwrap(),
        );
        let totals = trace.totals();
        let totals = totals.lock().unwrap();
        let &(received, sent) = totals.get(&ours).expect("no events for our connection");
        assert_eq!(sent, request.len() as u64);
        assert_eq!(received, reply.len() as u64);
    }
}
