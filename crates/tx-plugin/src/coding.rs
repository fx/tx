#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Coding {
    Start,
    Size(u64),
    Extension(u64),
    SizeEnd(u64),
    Data(u64),
    DataReturn,
    DataEnd,
    Line,
    Trailer,
    TrailerEnd,
    LastEnd,
    Whole,
    Broken,
}

fn longer(size: u64, digit: char) -> Coding {
    let digit = digit.to_digit(16).map(u64::from);
    digit
        .and_then(|digit| size.checked_mul(16)?.checked_add(digit))
        .map_or(Coding::Broken, Coding::Size)
}

impl Coding {
    fn after(self, byte: u8) -> Self {
        match (self, byte) {
            (Self::Size(size) | Self::Extension(size), b'\r') => Self::SizeEnd(size),
            (Self::Size(size), b';' | b' ' | b'\t') | (Self::Extension(size), _) => {
                Self::Extension(size)
            }
            (Self::Start, digit) => longer(0, char::from(digit)),
            (Self::Size(size), digit) => longer(size, char::from(digit)),
            (Self::SizeEnd(0) | Self::TrailerEnd, b'\n') => Self::Line,
            (Self::SizeEnd(size), b'\n') => Self::Data(size),
            (Self::DataReturn, b'\r') => Self::DataEnd,
            (Self::DataEnd, b'\n') => Self::Start,
            (Self::Line, b'\r') => Self::LastEnd,
            (Self::Trailer, b'\r') => Self::TrailerEnd,
            (Self::Line | Self::Trailer, _) => Self::Trailer,
            (Self::LastEnd, b'\n') => Self::Whole,
            _ => Self::Broken,
        }
    }

    pub(crate) fn pass(&mut self, bytes: &[u8]) -> usize {
        let mut at = 0;
        while *self != Self::Whole
            && let Some(byte) = bytes.get(at)
        {
            if let Self::Data(left) = *self {
                let room = bytes.len() - at;
                let length = room.min(usize::try_from(left).unwrap_or(room));
                let left = left - u64::try_from(length).unwrap_or(left);
                at += length;
                *self = if left == 0 {
                    Self::DataReturn
                } else {
                    Self::Data(left)
                };
            } else {
                *self = self.after(*byte);
                at += 1;
            }
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::Coding;

    #[test]
    fn a_chunked_body_ends_where_it_says_however_it_is_cut() {
        for body in [
            "0\r\n\r\n",
            "3\r\none\r\n0\r\n\r\n",
            "4;name=\"value\"\r\n\r\n\r\n\r\n0\r\n\r\n",
            "a \t\r\n0123456789\r\nA\r\n0123456789\r\n00\r\nname: value\r\nother: value\r\n\r\n",
        ] {
            let sent = format!("{body}GET / HTTP/1.1\r\n\r\n");
            for size in 1..=sent.len() {
                let mut coding = Coding::Start;
                let mut passed = 0;
                for piece in sent.as_bytes().chunks(size) {
                    passed += coding.pass(piece);
                }
                assert_eq!((coding, passed), (Coding::Whole, body.len()), "{body:?}");
            }
        }
    }

    #[test]
    fn everything_after_what_is_malformed_is_passed_on() {
        for body in [
            "\r\n",
            "x\r\n",
            "3g\r\n",
            "3\n",
            "3\r3",
            "1\r\nab",
            "1\r\na\rb",
            "0\r\n\rx",
            "0\r\na: b\rx",
            "10000000000000000\r\n",
        ] {
            let sent = format!("{body}0\r\n\r\n0\r\n\r\n");
            let mut coding = Coding::Start;
            assert_eq!(coding.pass(sent.as_bytes()), sent.len(), "{body:?}");
            assert_eq!(coding, Coding::Broken, "{body:?}");
        }
    }
}
