//! Whether a server answers: its dispatch port accepts a connection.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use launcher_core::Address;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    /// Not checked yet.
    #[default]
    Unknown,
    Up,
    Down,
}

/// Connects to the server's dispatch port, trying each address its name resolves to.
pub fn probe(address: &Address, timeout: Duration) -> Status {
    let Ok(resolved) = (address.host(), address.port()).to_socket_addrs() else {
        return Status::Down;
    };
    for socket in resolved {
        if TcpStream::connect_timeout(&socket, timeout).is_ok() {
            return Status::Up;
        }
    }
    Status::Down
}
