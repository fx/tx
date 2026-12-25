use serde_json::json;

use crate::capability::Delivery;

pub const CHUNK_BOUND: usize = 64 * 1024;
pub const HELD_BOUND: u64 = 4 * 1024 * 1024;
pub const HELD_CHUNKS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub bytes: Vec<u8>,
    pub text: String,
}

impl Piece {
    fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
            text: String::from_utf8_lossy(bytes).into_owned(),
        }
    }

    #[must_use]
    pub fn delivery(self) -> Delivery {
        Delivery {
            value: json!({ "text": self.text }),
            bytes: Some(self.bytes),
        }
    }
}

#[derive(Debug, Default)]
pub struct Splitter {
    pending: Vec<u8>,
}

fn complete(bytes: &[u8]) -> usize {
    let mut start = 0;
    loop {
        let rest = bytes.get(start..).unwrap_or_default();
        match std::str::from_utf8(rest) {
            Ok(_) => return bytes.len(),
            Err(error) => match error.error_len() {
                None => return start + error.valid_up_to(),
                Some(invalid) => start += error.valid_up_to() + invalid,
            },
        }
    }
}

fn continuing(byte: Option<&u8>) -> bool {
    byte.is_some_and(|byte| byte & 0xC0 == 0x80)
}

fn cut(region: &[u8]) -> usize {
    if region.len() <= CHUNK_BOUND {
        return region.len();
    }
    let mut at = CHUNK_BOUND;
    while at > CHUNK_BOUND - 3 && continuing(region.get(at)) {
        at -= 1;
    }
    at
}

impl Splitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Piece> {
        self.pending.extend_from_slice(bytes);
        let end = complete(&self.pending);
        let mut pieces = Vec::new();
        let mut region = self.pending.get(..end).unwrap_or_default();
        while !region.is_empty() {
            let (piece, rest) = region.split_at(cut(region));
            pieces.push(Piece::of(piece));
            region = rest;
        }
        self.pending.drain(..end);
        pieces
    }

    pub fn finish(&mut self) -> Option<Piece> {
        let rest = std::mem::take(&mut self.pending);
        (!rest.is_empty()).then(|| Piece::of(&rest))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CHUNK_BOUND, Piece, Splitter};

    fn texts(pieces: &[Piece]) -> Vec<&str> {
        pieces.iter().map(|piece| piece.text.as_str()).collect()
    }

    fn joined(pieces: &[Piece]) -> Vec<u8> {
        pieces
            .iter()
            .flat_map(|piece| piece.bytes.clone())
            .collect()
    }

    #[test]
    fn a_character_split_between_reads_waits_for_its_rest() {
        let body = "café".as_bytes();
        let mut splitter = Splitter::default();
        let first = splitter.push(&body[..4]);
        assert_eq!(texts(&first), ["caf"]);
        assert_eq!(first[0].bytes, b"caf");
        let second = splitter.push(&body[4..]);
        assert_eq!(texts(&second), ["é"]);
        assert_eq!(splitter.finish(), None);
        assert_eq!(joined(&[first, second].concat()), body);
    }

    #[test]
    fn a_four_byte_character_split_three_ways_arrives_whole() {
        let body = "a😀b".as_bytes();
        let mut splitter = Splitter::default();
        let mut pieces = splitter.push(&body[..2]);
        assert_eq!(texts(&pieces), ["a"]);
        assert_eq!(splitter.push(&body[2..3]), [] as [Piece; 0]);
        assert_eq!(splitter.push(&body[3..4]), [] as [Piece; 0]);
        pieces.extend(splitter.push(&body[4..]));
        assert_eq!(texts(&pieces), ["a", "😀b"]);
        assert_eq!(splitter.finish(), None);
        assert_eq!(joined(&pieces), body);
    }

    #[test]
    fn a_chunk_holds_no_more_than_the_bound_and_ends_on_a_character() {
        let mut splitter = Splitter::default();
        let exact = splitter.push(&vec![b'a'; CHUNK_BOUND]);
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].bytes.len(), CHUNK_BOUND);
        let mut over = vec![b'b'; CHUNK_BOUND - 1];
        over.extend_from_slice("é".as_bytes());
        over.extend_from_slice(&vec![b'c'; CHUNK_BOUND + 1]);
        let pieces = splitter.push(&over);
        let lengths: Vec<usize> = pieces.iter().map(|piece| piece.bytes.len()).collect();
        assert_eq!(lengths, [CHUNK_BOUND - 1, CHUNK_BOUND, 3]);
        assert!(pieces[1].text.starts_with('é'));
        assert!(pieces.iter().all(|piece| !piece.text.contains('\u{fffd}')));
        assert_eq!(joined(&pieces), over);
        let garbage = vec![0x80; CHUNK_BOUND + 4];
        let pieces = splitter.push(&garbage);
        assert!(pieces.iter().all(|piece| piece.bytes.len() <= CHUNK_BOUND));
        assert_eq!(joined(&pieces), garbage);
    }

    #[test]
    fn an_empty_body_yields_no_chunk() {
        let mut splitter = Splitter::default();
        assert_eq!(splitter.push(b""), [] as [Piece; 0]);
        assert_eq!(splitter.finish(), None);
    }

    #[test]
    fn invalid_and_unfinished_sequences_decode_as_replacement_characters() {
        let mut splitter = Splitter::default();
        let pieces = splitter.push(b"a\xffb\xe2\x82");
        assert_eq!(texts(&pieces), ["a\u{fffd}b"]);
        let last = splitter.finish().expect("the unfinished character");
        assert_eq!(last.bytes, b"\xe2\x82");
        assert_eq!(last.text, "\u{fffd}");
        assert_eq!(splitter.finish(), None);
    }

    #[test]
    fn a_piece_is_delivered_as_its_text_with_its_bytes() {
        let delivery = Piece::of(b"hi").delivery();
        assert_eq!(delivery.value, json!({ "text": "hi" }));
        assert_eq!(delivery.bytes, Some(b"hi".to_vec()));
    }
}
