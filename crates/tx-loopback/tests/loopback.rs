use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::Arc,
    thread,
    time::Duration,
};

use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{CertificateDer, ServerName},
};
use tx_loopback::{Answer, Loopback, Pace};

const PATIENCE: Duration = Duration::from_secs(20);

type Client = StreamOwned<ClientConnection, TcpStream>;

fn started() -> Loopback {
    Loopback::start().expect("the loopback server starts")
}

fn address(loopback: &Loopback, which: usize) -> String {
    loopback
        .origin(which)
        .trim_start_matches("https://")
        .to_owned()
}

fn connect(loopback: &Loopback, which: usize) -> Client {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(loopback.certificate().to_vec()))
        .expect("the certificate is trusted");
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("the protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from("127.0.0.1").expect("a server name");
    let connection = ClientConnection::new(Arc::new(config), name).expect("a TLS connection");
    let socket = TcpStream::connect(address(loopback, which)).expect("the server accepts");
    StreamOwned::new(connection, socket)
}

fn read(client: &mut Client) -> String {
    let mut bytes = Vec::new();
    drop(client.read_to_end(&mut bytes));
    String::from_utf8_lossy(&bytes).into_owned()
}

fn get(loopback: &Loopback, which: usize, path: &str) -> String {
    let mut client = connect(loopback, which);
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: image/*\r\n\r\n");
    client
        .write_all(request.as_bytes())
        .expect("the request is sent");
    read(&mut client)
}

#[test]
fn an_answer_is_served_with_its_head_and_body_and_its_request_is_recorded() {
    let loopback = started();
    assert_ne!(loopback.certificate(), b"");
    assert_eq!(loopback.fingerprint().len(), 44);
    assert_eq!(loopback.origin(2), "");
    assert_eq!(
        loopback.url(1, "/a.png"),
        format!("{}/a.png", loopback.origin(1))
    );
    loopback.answer(
        "/a.png",
        Answer::body(b"picture".to_vec()).header("x-kind", "drawing"),
    );
    let response = get(&loopback, 1, "/a.png");
    assert!(
        response.starts_with("HTTP/1.1 200 Status\r\n"),
        "{response}"
    );
    assert!(response.contains("\r\ncontent-length: 7\r\n"));
    assert!(response.contains("\r\naccess-control-allow-origin: *\r\n"));
    assert!(response.contains("\r\nx-kind: drawing\r\n"));
    assert!(response.ends_with("\r\n\r\npicture"));
    let received = loopback.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].origin, 1);
    assert_eq!(received[0].method, "GET");
    assert_eq!(received[0].path, "/a.png");
    assert_eq!(received[0].header("ACCEPT"), Some("image/*"));
    assert_eq!(received[0].header("cookie"), None);
    assert_eq!(loopback.count("/a.png"), 1);
    assert_eq!(loopback.paths(), ["/a.png"]);
    assert!(loopback.until(PATIENCE, |server| server.finished("/a.png") == 1));
    assert_eq!(loopback.closed("/a.png"), 0);
}

#[test]
fn an_unknown_path_is_not_found_and_each_variant_changes_the_head() {
    let loopback = started();
    assert!(get(&loopback, 0, "/nowhere.png").starts_with("HTTP/1.1 404 Status\r\n"));
    loopback.answer("/moved.png", Answer::redirect("/a.png"));
    let moved = get(&loopback, 0, "/moved.png");
    assert!(moved.starts_with("HTTP/1.1 302 Status\r\n"));
    assert!(moved.contains("\r\nlocation: /a.png\r\n"));
    loopback.answer("/hidden.png", Answer::body(vec![1; 5]).undeclared());
    assert!(!get(&loopback, 0, "/hidden.png").contains("content-length"));
    loopback.answer("/private.png", Answer::body(vec![1; 5]).private());
    assert!(!get(&loopback, 0, "/private.png").contains("access-control"));
    loopback.answer("/cut.png", Answer::body(vec![b'x'; 5]).cut());
    let cut = get(&loopback, 0, "/cut.png");
    assert!(cut.contains("\r\ncontent-length: 6\r\n"));
    assert!(cut.ends_with("\r\n\r\nxxxxx"));
}

#[test]
fn a_held_answer_waits_until_it_is_released() {
    let loopback = Arc::new(started());
    loopback.answer(
        "/held.png",
        Answer::body(b"late".to_vec()).paced(Pace::Held),
    );
    let asking = Arc::clone(&loopback);
    let request = thread::spawn(move || get(&asking, 0, "/held.png"));
    assert!(loopback.until(PATIENCE, |server| server.count("/held.png") == 1));
    assert_eq!(loopback.finished("/held.png"), 0);
    loopback.release("/held.png");
    let response = request.join().expect("the request ends");
    assert!(response.ends_with("\r\n\r\nlate"));
}

#[test]
fn a_reset_lets_a_held_answer_go_and_forgets_what_was_received() {
    let loopback = Arc::new(started());
    loopback.answer(
        "/held.png",
        Answer::body(b"late".to_vec()).paced(Pace::Held),
    );
    let asking = Arc::clone(&loopback);
    let request = thread::spawn(move || get(&asking, 0, "/held.png"));
    assert!(loopback.until(PATIENCE, |server| server.count("/held.png") == 1));
    loopback.reset();
    assert_eq!(loopback.received(), []);
    let response = request.join().expect("the request ends");
    assert!(response.ends_with("\r\n\r\nlate"));
    assert!(get(&loopback, 0, "/held.png").starts_with("HTTP/1.1 404 Status\r\n"));
}

#[test]
fn a_slow_answer_the_client_stops_reading_is_recorded_as_closed() {
    let loopback = started();
    loopback.answer(
        "/slow.png",
        Answer::body(vec![7; 1024 * 1024]).paced(Pace::Slow),
    );
    let mut client = connect(&loopback, 0);
    client
        .write_all(b"GET /slow.png HTTP/1.1\r\n\r\n")
        .expect("the request is sent");
    let mut start = [0; 16];
    client.read_exact(&mut start).expect("the answer starts");
    assert_eq!(&start, b"HTTP/1.1 200 Sta");
    client
        .sock
        .shutdown(Shutdown::Both)
        .expect("the client closes");
    drop(client);
    assert!(loopback.until(PATIENCE, |server| server.closed("/slow.png") == 1));
    assert_eq!(loopback.finished("/slow.png"), 0);
}

#[test]
fn a_head_the_client_cuts_short_is_still_answered() {
    let loopback = started();
    let mut client = connect(&loopback, 0);
    client
        .write_all(b"GET /partial.png HTTP/1.1\r\n")
        .expect("the request is sent");
    client.conn.send_close_notify();
    client.flush().expect("the close is sent");
    assert!(read(&mut client).starts_with("HTTP/1.1 404 Status\r\n"));
    assert_eq!(loopback.paths(), ["/partial.png"]);
}

#[test]
fn a_client_that_does_not_speak_tls_is_not_recorded() {
    let loopback = started();
    let mut plain = TcpStream::connect(address(&loopback, 0)).expect("the server accepts");
    plain
        .write_all(b"GET /plain.png HTTP/1.1\r\n\r\n")
        .expect("the request is sent");
    let mut answer = Vec::new();
    drop(plain.read_to_end(&mut answer));
    assert!(!String::from_utf8_lossy(&answer).contains("HTTP/1.1"));
    assert_eq!(loopback.received(), []);
}

#[test]
fn waiting_gives_up_after_its_patience() {
    let loopback = started();
    assert!(!loopback.until(Duration::from_millis(30), |_| false));
}
