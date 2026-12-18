//! Server addresses as players type them.

use launcher_core::{Address, AddressError, DEFAULT_PORT, LONGEST_ADDRESS};

#[test]
fn accepted_addresses_and_how_they_read() {
    for (typed, host, port) in [
        ("play.example.net:18881", "play.example.net", 18881),
        ("play.example.net", "play.example.net", DEFAULT_PORT),
        ("10.0.0.5", "10.0.0.5", DEFAULT_PORT),
        ("10.0.0.5:1", "10.0.0.5", 1),
        ("  LocalHost:65535  ", "localhost", 65535),
        ("a-b.example:00080", "a-b.example", 80),
        ("x", "x", DEFAULT_PORT),
        ("9", "9", DEFAULT_PORT),
    ] {
        let a: Address = typed.parse().unwrap_or_else(|e| panic!("{typed:?}: {e}"));
        assert_eq!((a.host(), a.port()), (host, port), "{typed:?}");
        assert_eq!(a.to_string(), format!("{host}:{port}"));
        assert_eq!(a.login_server(), format!("http://{host}:{port}"));
    }
}

#[test]
fn nothing_typed() {
    for typed in ["", "   ", "\t\n"] {
        assert_eq!(
            typed.parse::<Address>(),
            Err(AddressError::Empty),
            "{typed:?}"
        );
    }
}

#[test]
fn hosts_that_are_refused() {
    for (typed, host) in [
        ("not an address", "not an address"),
        ("a..b", "a..b"),
        (".a", ".a"),
        ("a.", "a."),
        ("-a.com", "-a.com"),
        ("a-.com", "a-.com"),
        ("a_b.com", "a_b.com"),
        ("hôst.com", "hôst.com"),
        ("host/path", "host/path"),
        (":18881", ""),
        ("[::1]:80", "["),
    ] {
        assert_eq!(
            typed.parse::<Address>(),
            Err(AddressError::BadHost(host.into())),
            "{typed:?}"
        );
    }
}

#[test]
fn host_length_limits() {
    let label = "a".repeat(63);
    assert!(label.parse::<Address>().is_ok(), "a 63-letter label");
    assert!(
        format!("{label}a").parse::<Address>().is_err(),
        "a 64-letter label"
    );
    let host = [label.as_str(); 4].join(".");
    assert_eq!(host.len(), 255);
    assert!(host.parse::<Address>().is_err(), "255 letters");
    let host = format!("{}.{}", [label.as_str(); 3].join("."), "a".repeat(61));
    assert_eq!(host.len(), 253);
    assert!(host.parse::<Address>().is_ok(), "253 letters");
}

#[test]
fn ports_that_are_refused() {
    for (typed, port) in [
        ("host:", ""),
        ("host:0", "0"),
        ("host:65536", "65536"),
        ("host:123456", "123456"),
        ("host:12ab", "12ab"),
        ("host:-1", "-1"),
        ("host:+80", "+80"),
        ("host: 80", " 80"),
        ("a:1:2", "1:2"),
        ("http://host", "//host"),
    ] {
        assert_eq!(
            typed.parse::<Address>(),
            Err(AddressError::BadPort(port.into())),
            "{typed:?}"
        );
    }
}

#[test]
fn new_checks_the_same_way() {
    assert_eq!(
        Address::new("Play.Example", 7).unwrap().to_string(),
        "play.example:7"
    );
    assert!(Address::new("bad host", 7).is_err());
    assert!(Address::new("host", 0).is_err());
}

#[test]
fn errors_read_as_sentences() {
    assert_eq!(AddressError::Empty.to_string(), "enter a server address");
    assert_eq!(
        AddressError::BadPort("0".into()).to_string(),
        "\"0\" is not a port (1 to 65535)"
    );
    assert_eq!(
        AddressError::TooLong(33).to_string(),
        "longer than 33 characters, port included"
    );
}

#[test]
fn the_length_check_counts_the_port_the_address_gets() {
    let fits = |text: &str| text.parse::<Address>().unwrap().check_length();
    for port in ["1", "18881", "65535"] {
        let longest = format!("{}:{port}", "a".repeat(LONGEST_ADDRESS - 1 - port.len()));
        assert_eq!(fits(&longest), Ok(()), "{longest}");
        let over = format!("b{longest}");
        assert_eq!(fits(&over), Err(AddressError::TooLong(LONGEST_ADDRESS)));
    }
    // No port typed: the default one counts.
    let host = "c".repeat(LONGEST_ADDRESS - 1 - DEFAULT_PORT.to_string().len());
    assert_eq!(fits(&host), Ok(()));
    assert!(fits(&format!("d{host}")).is_err());
}
