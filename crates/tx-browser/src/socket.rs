use std::{
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
    time::Duration,
};

const KEY: &str = "dHgtYnJvd3Nlci1oYXJuZXNz";
const MASK: [u8; 4] = [0x74, 0x78, 0x62, 0x72];
const FINAL: u8 = 0x80;
const TEXT: u8 = 0x1;
const CLOSE: u8 = 0x8;
const PING: u8 = 0x9;
const PONG: u8 = 0xA;
const OPCODE: u8 = 0x0F;
const LENGTH: u8 = 0x7F;
const MASKED: u8 = 0x80;
const MEDIUM: u8 = 126;
const LONG: u8 = 127;
const TIMEOUT: Duration = Duration::from_mins(2);

pub struct Socket {
    stream: TcpStream,
}

fn broken(reason: &str) -> io::Error {
    io::Error::other(reason.to_owned())
}

fn unanswered(error: io::Error) -> io::Error {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => broken(&format!(
            "the browser did not answer within {} s",
            TIMEOUT.as_secs()
        )),
        _ => error,
    }
}

impl Socket {
    pub fn connect(port: u16, path: &str) -> io::Result<Self> {
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).map_err(unanswered)?;
            head.push(byte[0]);
        }
        if !head.starts_with(b"HTTP/1.1 101") {
            return Err(broken("the browser refused the debugging connection"));
        }
        Ok(Self { stream })
    }

    fn frame(&mut self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut frame = vec![FINAL | opcode];
        let length = payload.len();
        if let Ok(short) = u8::try_from(length)
            && short < MEDIUM
        {
            frame.push(MASKED | short);
        } else if let Ok(medium) = u16::try_from(length) {
            frame.push(MASKED | MEDIUM);
            frame.extend(medium.to_be_bytes());
        } else {
            frame.push(MASKED | LONG);
            frame.extend(u64::try_from(length).unwrap_or(u64::MAX).to_be_bytes());
        }
        frame.extend(MASK);
        frame.extend(
            payload
                .iter()
                .zip(MASK.iter().cycle())
                .map(|(byte, mask)| byte ^ mask),
        );
        self.stream.write_all(&frame)
    }

    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.frame(TEXT, text.as_bytes())
    }

    fn exact(&mut self, count: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; count];
        self.stream.read_exact(&mut bytes).map_err(unanswered)?;
        Ok(bytes)
    }

    pub fn receive(&mut self) -> io::Result<String> {
        let mut message = Vec::new();
        loop {
            let head = self.exact(2)?;
            let opcode = head[0] & OPCODE;
            let length = match head[1] & LENGTH {
                MEDIUM => {
                    let bytes = self.exact(2)?;
                    u64::from(u16::from_be_bytes([bytes[0], bytes[1]]))
                }
                LONG => {
                    let bytes = self.exact(8)?;
                    u64::from_be_bytes(bytes.try_into().map_err(|_| broken("a frame length"))?)
                }
                short => u64::from(short),
            };
            let mask = if head[1] & MASKED == 0 {
                None
            } else {
                Some(self.exact(4)?)
            };
            let length = usize::try_from(length).map_err(|_| broken("a frame too long"))?;
            let mut payload = self.exact(length)?;
            if let Some(mask) = mask {
                for (byte, key) in payload.iter_mut().zip(mask.iter().cycle()) {
                    *byte ^= key;
                }
            }
            match opcode {
                PING => self.frame(PONG, &payload)?,
                CLOSE => return Err(broken("the browser closed the debugging connection")),
                _ => {
                    message.extend(payload);
                    if head[0] & FINAL != 0 {
                        return String::from_utf8(message)
                            .map_err(|_| broken("a message that is not text"));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::unanswered;

    #[test]
    fn a_read_that_times_out_says_the_browser_did_not_answer() {
        for kind in [ErrorKind::WouldBlock, ErrorKind::TimedOut] {
            assert_eq!(
                unanswered(kind.into()).to_string(),
                "the browser did not answer within 120 s"
            );
        }
    }

    #[test]
    fn a_read_that_fails_otherwise_keeps_its_error() {
        assert_eq!(
            unanswered(ErrorKind::ConnectionReset.into()).kind(),
            ErrorKind::ConnectionReset
        );
    }
}
