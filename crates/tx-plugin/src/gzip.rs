use flate2::{Compress, Compression, Crc, FlushCompress};
use hyper::header::{ACCEPT_ENCODING, CONTENT_ENCODING, HeaderMap, HeaderName, HeaderValue, VARY};

use crate::{chunk::CHUNK_BOUND, exchange::SEPARATORS};

pub(crate) const PRESSED_BOUND: usize = CHUNK_BOUND + CHUNK_BOUND / 4;
const HEADER: [u8; 10] = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];

fn members(headers: &HeaderMap, name: HeaderName) -> impl Iterator<Item = &str> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
}

fn weighed(member: &str) -> (&str, bool) {
    let mut parts = member.split(';').map(str::trim);
    let coding = parts.next().unwrap_or_default();
    let wanted = parts
        .filter_map(|part| part.split_once('='))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("q"))
        .map(|(_, weight)| weight.trim().parse().unwrap_or(0.0))
        .all(|weight: f32| weight > 0.0 && weight <= 1.0);
    (coding, wanted)
}

pub(crate) fn accepted(headers: &HeaderMap) -> bool {
    let mut others = false;
    let mut named = None;
    for (coding, wanted) in members(headers, ACCEPT_ENCODING).map(weighed) {
        if coding == "*" {
            others = wanted;
        } else if ["gzip", "x-gzip"]
            .iter()
            .any(|name| coding.eq_ignore_ascii_case(name))
        {
            named = Some(wanted || named == Some(true));
        }
    }
    named.unwrap_or(others)
}

pub(crate) fn encoded(headers: &mut HeaderMap, size: &mut usize, fitting: bool) -> bool {
    if headers.contains_key(CONTENT_ENCODING) {
        return false;
    }
    let varied =
        members(headers, VARY).any(|name| name.eq_ignore_ascii_case(ACCEPT_ENCODING.as_str()));
    let added = [
        (!varied).then(|| (VARY, HeaderValue::from_name(ACCEPT_ENCODING))),
        fitting.then(|| (CONTENT_ENCODING, HeaderValue::from_static("gzip"))),
    ];
    for (name, value) in added.into_iter().flatten() {
        *size += name.as_str().len() + value.len() + SEPARATORS;
        headers.append(name, value);
    }
    fitting
}

pub(crate) struct Gzip {
    deflate: Compress,
    sum: Crc,
    made: Vec<u8>,
}

impl Gzip {
    pub(crate) fn new() -> Self {
        Self {
            deflate: Compress::new(Compression::default(), false),
            sum: Crc::new(),
            made: HEADER.to_vec(),
        }
    }

    pub(crate) fn press(&mut self, bytes: &[u8], last: bool) -> Option<Vec<u8>> {
        let flush = if last {
            FlushCompress::Finish
        } else {
            FlushCompress::Sync
        };
        self.made.reserve(PRESSED_BOUND);
        self.sum.update(bytes);
        let told = self.deflate.compress_vec(bytes, &mut self.made, flush);
        let whole = told.is_ok() && self.made.len() < self.made.capacity();
        if last {
            self.made.extend(self.sum.sum().to_le_bytes());
            self.made.extend(self.sum.amount().to_le_bytes());
        }
        let pressed = whole.then(|| self.made.clone());
        self.made.clear();
        pressed
    }
}

#[cfg(test)]
pub(crate) fn noise(length: usize) -> Vec<u8> {
    let mut state: u32 = 1;
    let mut step = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state.to_le_bytes()[1]
    };
    (0..length).map(|_| step()).collect()
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use flate2::{read::GzDecoder, write::GzDecoder as Decoding};
    use hyper::header::{ACCEPT_ENCODING, HeaderMap, HeaderName, HeaderValue, VARY};

    use super::{Gzip, PRESSED_BOUND, accepted, encoded, noise};
    use crate::chunk::CHUNK_BOUND;

    fn headers(name: &HeaderName, values: &[&[u8]]) -> HeaderMap {
        values
            .iter()
            .map(|value| {
                let value = HeaderValue::from_bytes(value).expect("a header's value");
                (name.clone(), value)
            })
            .collect()
    }

    #[test]
    fn a_client_accepts_gzip_by_its_name_or_any_unless_the_weight_is_zero() {
        for (expected, values) in [
            (false, &[] as &[&[u8]]),
            (false, &[b""]),
            (false, &[b"br, deflate"]),
            (false, &[b"identity"]),
            (false, &[b"gzipped"]),
            (true, &[b"gzip"]),
            (true, &[b"GZip"]),
            (true, &[b"x-gzip"]),
            (true, &[b"deflate, gzip;q=1.0, *;q=0.5"]),
            (true, &[b"br", b"gzip"]),
            (true, &[b"gzip ; Q = 0.001"]),
            (true, &[b"identity, gzip;q=0.1"]),
            (true, &[b"gzip;level=1"]),
            (false, &[b"gzip;q=0"]),
            (false, &[b"gzip;q=0.000"]),
            (false, &[b"gzip;q=0, *"]),
            (false, &[b"*, gzip;q=0"]),
            (true, &[b"*;q=0, gzip"]),
            (true, &[b"gzip, gzip;q=0"]),
            (true, &[b"*"]),
            (true, &[b"br, *;q=0.2"]),
            (false, &[b"*;q=0"]),
            (false, &[b"gzip;q="]),
            (false, &[b"gzip;q=high"]),
            (false, &[b"gzip;q=NaN"]),
            (false, &[b"gzip;q=2"]),
            (false, &[b"gzip;q=-1"]),
            (false, &[b"gzip\xff"]),
            (true, &[b"\xff", b"gzip"]),
        ] {
            let accepting = accepted(&headers(&ACCEPT_ENCODING, values));
            assert_eq!(accepting, expected, "{values:?}");
        }
    }

    #[test]
    fn what_an_answer_varies_by_names_the_accepted_encodings_once() {
        for (before, after) in [
            (&[] as &[&[u8]], &["accept-encoding"] as &[&str]),
            (&[b"origin"], &["origin", "accept-encoding"]),
            (&[b"origin, Accept-Encoding"], &["origin, Accept-Encoding"]),
            (
                &[b"accept-encoding-x"],
                &["accept-encoding-x", "accept-encoding"],
            ),
            (&[b"*"], &["*", "accept-encoding"]),
        ] {
            let mut headers = headers(&VARY, before);
            let mut size = 0;
            assert!(!encoded(&mut headers, &mut size, false));
            let added = before.len() < after.len();
            assert_eq!(size, usize::from(added) * "vary: accept-encoding\r\n".len());
            let varied: Vec<_> = headers.get_all(VARY).iter().collect();
            assert_eq!(varied, after);
            assert_eq!(headers.len(), varied.len());
        }
        let (mut headers, mut size) = (HeaderMap::new(), 5);
        assert!(encoded(&mut headers, &mut size, true));
        let added = "vary: accept-encoding\r\ncontent-encoding: gzip\r\n";
        assert_eq!(size, 5 + added.len());
    }

    fn mixed(seed: u32, kinds: u32, length: usize) -> Vec<u8> {
        let mut state = seed;
        let mut bytes = Vec::new();
        while bytes.len() < length {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let drawn = state >> 8;
            let back = usize::try_from(drawn % 4096).expect("a distance") + 4;
            if drawn % 61 < 6 && back <= bytes.len() {
                let start = bytes.len() - back;
                bytes.extend_from_within(start..start + 4);
            } else {
                bytes.push(u8::try_from(drawn % kinds).expect("a byte"));
            }
        }
        bytes.truncate(length);
        bytes
    }

    #[test]
    fn everything_given_can_be_decoded_after_each_piece() {
        for (seed, kinds, length) in [
            (21, 40, 65536),
            (167, 40, 65536),
            (282, 129, 64000),
            (306, 129, 64000),
            (16, 129, 64000),
        ] {
            let mut gzip = Gzip::new();
            let mut decoder = Decoding::new(Vec::new());
            let piece = mixed(seed, kinds, length);
            for (bytes, last) in [
                (&piece[..], false),
                (b"more", false),
                (&piece[..], false),
                (b"", true),
            ] {
                let pressed = gzip.press(bytes, last).expect("it is compressed");
                decoder.write_all(&pressed).expect("it decodes");
                decoder.flush().expect("all of it is given");
                let given = std::mem::take(decoder.get_mut());
                assert!(given == bytes, "{} of {}", given.len(), bytes.len());
            }
            decoder.try_finish().expect("the stream is complete");
        }
    }

    #[test]
    fn a_piece_grows_by_less_than_what_is_kept_free_for_it() {
        let noise = noise(4 * CHUNK_BOUND);
        let sparse: Vec<u8> = noise
            .chunks(61)
            .flat_map(|run| [run, &noise[..3]].concat())
            .collect();
        for bytes in [&noise, &sparse, &vec![0; 4 * CHUNK_BOUND]] {
            let mut gzip = Gzip::new();
            let mut whole = Vec::new();
            let mut pieces = bytes.chunks(CHUNK_BOUND).peekable();
            while let Some(piece) = pieces.next() {
                let last = pieces.peek().is_none();
                let pressed = gzip.press(piece, last).expect("it is compressed");
                assert!(pressed.len() <= PRESSED_BOUND, "{}", pressed.len());
                whole.extend(pressed);
            }
            let mut read = Vec::new();
            GzDecoder::new(&whole[..])
                .read_to_end(&mut read)
                .expect("it decodes");
            assert!(read == *bytes);
        }
    }
}
