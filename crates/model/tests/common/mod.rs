//! Shared by the model tests: scratch folders, fake game folders, a one-shot HTTP server and
//! an HTTPS account service.

#![allow(dead_code)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use launcher_core::testing::{bundle_of, official, write_game};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::Value;

/// A fresh, empty folder for one test under Cargo's temporary folder for tests.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("model")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A game folder whose client ships the game's own config.
pub fn game(name: &str) -> PathBuf {
    let root = scratch(name);
    write_game(&root, &bundle_of(&official())).unwrap();
    root
}

/// What a plain HTTP test server received in one request.
#[derive(Debug, Default)]
pub struct Request {
    pub line: String,
    pub headers: Vec<String>,
    pub body: String,
}

/// Answers one request on a local port with `status` and `body`, and hands back what it got.
/// With `delay`, it waits that long before answering.
pub fn serve_once(
    status: u16,
    body: Vec<u8>,
    delay: Option<Duration>,
) -> (u16, JoinHandle<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let request = read_plain(&stream);
        if let Some(delay) = delay {
            thread::sleep(delay);
        }
        answer_plain(stream, status, &body);
        request
    });
    (port, handle)
}

/// A plain HTTP server on a local port (a dispatch, or a host of update files): each of
/// `count` requests is answered by the first route not used yet whose path end its request
/// line names (path end, status, body), others with 404; so the same path listed twice is
/// answered by each in turn. Hands back what it received, once all `count` came.
pub fn dispatch<P: Into<String>>(
    routes: Vec<(P, u16, Vec<u8>)>,
    count: usize,
) -> (u16, JoinHandle<Vec<Request>>) {
    let mut routes: Vec<_> = routes
        .into_iter()
        .map(|(end, status, body)| (end.into(), status, body, false))
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut received = Vec::new();
        for _ in 0..count {
            let (stream, _) = listener.accept().unwrap();
            let request = read_plain(&stream);
            let path = request.line.split(' ').nth(1).unwrap_or_default();
            let path = path.split('?').next().unwrap_or_default();
            match routes
                .iter_mut()
                .find(|(end, _, _, used)| !*used && path.ends_with(end.as_str()))
            {
                Some((_, status, body, used)) => {
                    *used = true;
                    answer_plain(stream, *status, body)
                }
                None => answer_plain(stream, 404, b""),
            }
            received.push(request);
        }
        received
    });
    (port, handle)
}

/// A dispatch's answer to the game's update request, naming `current_version` (the game's
/// own dispatch writes `<build>_<content version>`).
pub fn hot_update(current_version: &str) -> Vec<u8> {
    serde_json::json!({"status": true, "message": "success", "currentVersion": current_version})
        .to_string()
        .into_bytes()
}

fn read_plain(stream: &TcpStream) -> Request {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request = Request::default();
    reader.read_line(&mut request.line).unwrap();
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let header = header.trim_end().to_owned();
        if header.is_empty() {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        request.headers.push(header);
    }
    let mut received = vec![0; length];
    reader.read_exact(&mut received).unwrap();
    request.body = String::from_utf8(received).unwrap();
    request
}

fn answer_plain(mut stream: TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    // The client may have given up (timeout tests); that is not this server's failure.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// `text` in English, as the player reads it.
pub fn english(text: &launcher_model::i18n::Text) -> String {
    launcher_model::i18n::Catalog::english().format(text)
}

pub const SDK_LOGIN: &[u8] = launcher_core::testing::SDK_LOGIN;
/// Where the test servers' dispatches say their update files are: another host.
pub const UPDATES: &str = "https://updates.example/Resources";

/// A dispatch's `/bugfield/launcher` answer: the account service on `port`, update files at
/// [`UPDATES`].
pub fn launcher_info(port: u16) -> Vec<u8> {
    serde_json::json!({"account_port": port, "updates": UPDATES})
        .to_string()
        .into_bytes()
}

/// What the test service received in one request.
#[derive(Debug)]
pub struct Received {
    pub method: String,
    pub path: String,
    pub body: Value,
    pub group: Option<rustls::NamedGroup>,
}

/// An HTTPS account service on loopback, under a fresh certificate for 127.0.0.1, answering
/// `answers` in turn (a 3xx one points to `/account/elsewhere` on itself). Its certificate
/// (PEM), port, and what it received.
pub fn service(answers: Vec<(u16, String)>) -> (String, u16, JoinHandle<Vec<Received>>) {
    let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let cert_pem = made.cert.pem();
    let chain = vec![CertificateDer::from_pem_slice(cert_pem.as_bytes()).unwrap()];
    let key = PrivateKeyDer::from_pem_slice(made.signing_key.serialize_pem().as_bytes()).unwrap();
    let config =
        rustls::ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut received = Vec::new();
        for (status, body) in answers {
            let (tcp, _) = listener.accept().unwrap();
            let conn = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            let Some(request) = read_request(&mut tls) else {
                // The client gave up (say, on the certificate): nothing was sent.
                continue;
            };
            let group = tls.conn.negotiated_key_exchange_group().map(|g| g.name());
            let location = if (300..400).contains(&status) {
                "Location: /account/elsewhere\r\n"
            } else {
                ""
            };
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 {location}Connection: close\r\n\r\n",
                body.len()
            );
            let _ = tls.write_all(head.as_bytes());
            let _ = tls.write_all(body.as_bytes());
            let _ = tls.flush();
            tls.conn.send_close_notify();
            let _ = tls.flush();
            received.push(Received { group, ..request });
        }
        received
    });
    (cert_pem, port, handle)
}

fn read_request(stream: &mut impl Read) -> Option<Received> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split(' ');
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(v) = header.strip_prefix("content-length:") {
            length = v.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Received {
        method,
        path,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        group: None,
    })
}
