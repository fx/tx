use std::future::Future;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Within(Vec<u8>),
    Over,
}

pub trait Chunks {
    fn declared(&self) -> Option<u64>;
    fn next(&mut self) -> impl Future<Output = Result<Option<Vec<u8>>, String>>;
    fn cancel(&mut self);
}

pub async fn bounded<C: Chunks>(mut chunks: C, limit: u64) -> Result<Body, String> {
    if chunks.declared().is_some_and(|length| length > limit) {
        chunks.cancel();
        return Ok(Body::Over);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = chunks.next().await? {
        let length = u64::try_from(bytes.len() + chunk.len()).unwrap_or(u64::MAX);
        if length > limit {
            chunks.cancel();
            return Ok(Body::Over);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Body::Within(bytes))
}
