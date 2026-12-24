//! Network data types.

use std::net::SocketAddr;

#[derive(Default, Clone)]
pub struct Adapter {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub connected: bool,
    /// The network's name in Windows, when connected to one.
    pub network: Option<String>,
    /// Bytes since the adapter last connected: its counter restarts then, not only with Windows.
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone)]
pub struct Connection {
    pub pid: u32,
    pub app: String,
    pub local: SocketAddr,
    pub remote: SocketAddr,
    pub state: &'static str,
}
