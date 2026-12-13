use std::{cell::Cell, future, rc::Rc};

use tx_plugin::{Body, Chunks, block_on, bounded};

const LIMIT: u64 = 10_000;
const CHUNK: usize = 1_000;

struct Stream {
    declared: Option<u64>,
    chunks: Vec<Vec<u8>>,
    endless: bool,
    failing: bool,
    reads: Rc<Cell<usize>>,
    copied: Rc<Cell<usize>>,
    cancelled: Rc<Cell<bool>>,
}

impl Stream {
    fn of(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            declared: None,
            chunks,
            endless: false,
            failing: false,
            reads: Rc::default(),
            copied: Rc::default(),
            cancelled: Rc::default(),
        }
    }

    fn endless() -> Self {
        Self {
            endless: true,
            ..Self::of(Vec::new())
        }
    }
}

impl Chunks for Stream {
    fn declared(&self) -> Option<u64> {
        self.declared
    }

    fn next(&mut self, most: usize) -> impl Future<Output = Result<Option<Vec<u8>>, String>> {
        self.reads.set(self.reads.get() + 1);
        let next = if self.failing {
            Err(String::from("the connection was reset"))
        } else if self.endless {
            Ok(Some(vec![b'a'; CHUNK.min(most)]))
        } else if self.chunks.is_empty() {
            Ok(None)
        } else {
            let mut chunk = self.chunks.remove(0);
            chunk.truncate(most);
            Ok(Some(chunk))
        };
        if let Ok(Some(chunk)) = &next {
            self.copied.set(self.copied.get() + chunk.len());
        }
        future::ready(next)
    }

    fn cancel(&mut self) {
        self.cancelled.set(true);
    }
}

fn read(stream: Stream) -> (Result<Body, String>, usize, bool) {
    let (reads, cancelled) = (Rc::clone(&stream.reads), Rc::clone(&stream.cancelled));
    let body = block_on(bounded(stream, LIMIT));
    (body, reads.get(), cancelled.get())
}

#[test]
fn a_chunk_larger_than_the_limit_is_never_copied_whole() {
    let stream = Stream::of(vec![vec![b'a'; 4_000], vec![b'b'; 50_000], vec![b'c'; 10]]);
    let copied = Rc::clone(&stream.copied);
    let (body, reads, cancelled) = read(stream);
    assert_eq!(body, Ok(Body::Over));
    assert_eq!(reads, 2);
    assert!(cancelled);
    assert_eq!(copied.get(), 10_001);
}

#[test]
fn an_endless_body_is_refused_as_soon_as_it_passes_the_limit() {
    let (body, reads, cancelled) = read(Stream::endless());
    assert_eq!(body, Ok(Body::Over));
    assert_eq!(reads, 11);
    assert!(cancelled);
}

#[test]
fn a_body_of_exactly_the_limit_is_read_whole() {
    let chunks = vec![vec![b'a'; 4_000], vec![b'b'; 6_000]];
    let (body, reads, cancelled) = read(Stream::of(chunks));
    let Ok(Body::Within(bytes)) = body else {
        panic!("the body is read, not {body:?}");
    };
    assert_eq!(bytes.len(), 10_000);
    assert_eq!(&bytes[3_999..4_001], b"ab");
    assert_eq!(reads, 3);
    assert!(!cancelled);
}

#[test]
fn one_byte_over_the_limit_is_refused() {
    let chunks = vec![vec![b'a'; 10_000], vec![b'b']];
    let (body, _, cancelled) = read(Stream::of(chunks));
    assert_eq!(body, Ok(Body::Over));
    assert!(cancelled);
}

#[test]
fn a_declared_length_over_the_limit_is_refused_before_anything_is_read() {
    let stream = Stream {
        declared: Some(LIMIT + 1),
        ..Stream::endless()
    };
    let (body, reads, cancelled) = read(stream);
    assert_eq!(body, Ok(Body::Over));
    assert_eq!(reads, 0);
    assert!(cancelled);
}

#[test]
fn a_declared_length_within_the_limit_is_not_trusted() {
    let stream = Stream {
        declared: Some(1),
        ..Stream::endless()
    };
    let (body, reads, _) = read(stream);
    assert_eq!(body, Ok(Body::Over));
    assert_eq!(reads, 11);
}

#[test]
fn an_empty_body_is_read_and_a_broken_one_fails() {
    assert_eq!(read(Stream::of(Vec::new())).0, Ok(Body::Within(Vec::new())));
    let broken = Stream {
        failing: true,
        ..Stream::of(Vec::new())
    };
    assert_eq!(
        read(broken).0,
        Err(String::from("the connection was reset"))
    );
}
