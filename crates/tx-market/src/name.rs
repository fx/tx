use std::path::Path;

pub const RESERVED: [&str; 3] = ["marketplace", "update", "drive"];

#[must_use]
pub fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn named(candidate: &str) -> Option<String> {
    is_name(candidate).then(|| candidate.to_owned())
}

#[must_use]
pub fn derive_git_name(source: &str) -> Option<String> {
    let path = match source.split_once("://") {
        Some((_, rest)) => {
            let rest = rest.split(['?', '#']).next().unwrap_or_default();
            rest.split_once('/').map_or("", |(_, path)| path)
        }
        None => source.split_once(':').map_or(source, |(_, path)| path),
    };
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    named(last.strip_suffix(".git").unwrap_or(last))
}

#[must_use]
pub fn derive_local_name(path: &Path) -> Option<String> {
    named(path.file_name()?.to_str()?)
}
