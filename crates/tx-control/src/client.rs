use std::{
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

use rustix::net::sockopt::socket_peercred;

use crate::{
    protocol::{line, most},
    socket::admitted,
};

pub const PATIENCE: Duration = Duration::from_secs(10);

fn left(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
}

fn received(mut stream: &UnixStream, deadline: Instant) -> Option<Vec<u8>> {
    let mut reply = Vec::new();
    let mut chunk = [0; 8192];
    while let Some(left) = left(deadline) {
        drop(stream.set_read_timeout(Some(left)));
        match stream.read(&mut chunk) {
            Ok(0) => return Some(reply),
            Ok(count) => reply.extend_from_slice(&chunk[..count]),
            Err(error) if error.kind() == ErrorKind::ConnectionReset => return Some(reply),
            Err(_) => return None,
        }
    }
    None
}

fn busy(arguments: &[String]) -> &'static str {
    if arguments.first().is_some_and(|verb| verb == "wait") {
        "the screen did not settle in time"
    } else {
        "the application has not shown a frame yet"
    }
}

pub fn send(
    path: &Path,
    arguments: &[String],
    user: u32,
    patience: Duration,
    out: &mut dyn Write,
) -> Result<(), String> {
    let shown = path.display();
    let mut stream = UnixStream::connect(path)
        .map_err(|error| format!("nothing answers at {shown}: {error}"))?;
    let peer = socket_peercred(&stream).map(|credentials| credentials.uid.as_raw());
    if !peer.is_ok_and(|peer| admitted(peer, user)) {
        return Err(format!(
            "the socket at {shown} is served by another user; nothing was sent"
        ));
    }
    let sending = Instant::now() + patience;
    drop(stream.set_write_timeout(left(sending)));
    stream
        .write_all(line(arguments).as_bytes())
        .map_err(|error| format!("cannot send to {shown}: {error}"))?;
    let deadline = Instant::now() + patience + most(arguments);
    let ended = format!("the connection to {shown} ended without a whole reply");
    let reply = received(&stream, deadline).ok_or(ended.clone())?;
    let whole = reply.ends_with(b"\n");
    let (status, rest) = reply
        .iter()
        .position(|byte| *byte == b'\n')
        .filter(|_| whole)
        .map(|end| reply.split_at(end + 1))
        .ok_or(ended)?;
    let status = String::from_utf8_lossy(&status[..status.len() - 1]).into_owned();
    match status.as_str() {
        "ok" | "busy" => drop(out.write_all(rest).and_then(|()| out.flush())),
        _ => {}
    }
    match status.split_once(' ') {
        _ if status == "ok" => Ok(()),
        _ if status == "busy" => Err(String::from(busy(arguments))),
        Some(("error", message)) => Err(message.to_owned()),
        _ => Err(format!(
            "{shown} answered with something that is not a reply"
        )),
    }
}
