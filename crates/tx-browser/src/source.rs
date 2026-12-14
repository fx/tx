use std::{
    io::{BufRead, BufReader, Write},
    mem,
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

pub const PORT: u16 = 7357;
const PIECE: usize = 6;
const BETWEEN_PIECES: Duration = Duration::from_millis(40);
const BETWEEN_LINES: Duration = Duration::from_millis(900);
const LINES: [&str; 8] = [
    "tx streams this answer a piece at a time,",
    "and each piece is drawn before the next arrives.",
    "Characters split between writes arrive whole:",
    "  café, über, 漢字 and 🎉",
    "never as a replacement character.",
    "The source pauses after every line;",
    "press c while it waits and close() drops the connection at once.",
    "That is the whole answer.",
];
const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
const PREFLIGHT: &str = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET\r\nAccess-Control-Allow-Headers: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

fn pieces(line: &str) -> Vec<Vec<u8>> {
    let mut pieces = Vec::new();
    let mut piece = Vec::new();
    for character in line.chars() {
        let mut buffer = [0; 4];
        let encoded = character.encode_utf8(&mut buffer).as_bytes();
        let (first, rest) = encoded.split_at(1);
        piece.extend_from_slice(first);
        if !rest.is_empty() {
            pieces.push(mem::take(&mut piece));
            piece.extend_from_slice(rest);
        }
        if piece.len() >= PIECE {
            pieces.push(mem::take(&mut piece));
        }
    }
    piece.push(b'\n');
    pieces.push(piece);
    pieces
}

fn chunk(bytes: &[u8]) -> Vec<u8> {
    let mut framed = format!("{:x}\r\n", bytes.len()).into_bytes();
    framed.extend_from_slice(bytes);
    framed.extend_from_slice(b"\r\n");
    framed
}

pub fn total() -> u64 {
    LINES.iter().map(|line| line.len() as u64 + 1).sum()
}

pub fn speak(stream: &mut TcpStream, sent: &dyn Fn(u64)) -> bool {
    if stream.write_all(HEAD.as_bytes()).is_err() {
        return false;
    }
    for line in LINES {
        for piece in pieces(line) {
            thread::sleep(BETWEEN_PIECES);
            if stream.write_all(&chunk(&piece)).is_err() {
                return false;
            }
            sent(piece.len() as u64);
        }
        thread::sleep(BETWEEN_LINES);
    }
    stream.write_all(b"0\r\n\r\n").is_ok()
}

fn answer(mut stream: TcpStream) {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
        header.clear();
    }
    if line.starts_with("OPTIONS ") {
        drop(stream.write_all(PREFLIGHT.as_bytes()));
        return;
    }
    speak(&mut stream, &|_| {});
}

pub fn listen(port: u16) -> Result<String, String> {
    let address = format!("http://127.0.0.1:{port}/");
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|error| {
        format!("the demonstration stream source cannot listen on {address}: {error}")
    })?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer(stream));
        }
    });
    Ok(address)
}
