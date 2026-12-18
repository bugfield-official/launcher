use std::net::TcpListener;
use std::time::{Duration, Instant};

use launcher_core::Address;
use launcher_model::status::{Status, probe};

const TIMEOUT: Duration = Duration::from_secs(2);

#[test]
fn a_listening_port_is_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(
        probe(&Address::new("127.0.0.1", port).unwrap(), TIMEOUT),
        Status::Up
    );
    assert_eq!(
        probe(&Address::new("localhost", port).unwrap(), TIMEOUT),
        Status::Up
    );
}

#[test]
fn a_closed_port_is_down() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    assert_eq!(
        probe(&Address::new("127.0.0.1", port).unwrap(), TIMEOUT),
        Status::Down
    );
}

#[test]
fn a_name_that_does_not_resolve_is_down() {
    // .invalid never resolves (RFC 6761).
    let started = Instant::now();
    assert_eq!(
        probe(&"bugfield.invalid".parse().unwrap(), TIMEOUT),
        Status::Down
    );
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn nothing_is_known_before_a_check() {
    assert_eq!(Status::default(), Status::Unknown);
}
