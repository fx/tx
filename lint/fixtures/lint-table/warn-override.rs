#[warn(warnings)]
#[warn(clippy::unwrap_used)]
#[must_use]
pub fn first() -> u8 {
    Some(1).map(|value| value + 1).unwrap()
}
