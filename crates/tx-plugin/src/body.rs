use std::future::Future;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Within(Vec<u8>),
    Over,
}

pub trait Chunks {
    fn declared(&self) -> Option<u64>;
    fn next(&mut self, most: usize) -> impl Future<Output = Result<Option<Vec<u8>>, String>>;
    fn cancel(&mut self);
}

pub async fn bounded<C: Chunks>(mut chunks: C, limit: u64) -> Result<Body, String> {
    if chunks.declared().is_some_and(|length| length > limit) {
        chunks.cancel();
        return Ok(Body::Over);
    }
    let mut bytes = Vec::new();
    loop {
        let read = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let remaining = usize::try_from(limit.saturating_sub(read)).unwrap_or(usize::MAX);
        let Some(chunk) = chunks.next(remaining.saturating_add(1)).await? else {
            return Ok(Body::Within(bytes));
        };
        if chunk.len() > remaining {
            chunks.cancel();
            return Ok(Body::Over);
        }
        bytes.extend_from_slice(&chunk);
    }
}
