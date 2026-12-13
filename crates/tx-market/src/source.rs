use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Local(PathBuf),
    Git(String),
}

fn has_scheme(source: &str) -> bool {
    source.split_once("://").is_some_and(|(scheme, _)| {
        let mut bytes = scheme.bytes();
        bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'))
    })
}

fn has_scp_syntax(source: &str) -> bool {
    source
        .split_once(':')
        .is_some_and(|(host, _)| !host.contains('/'))
}

#[must_use]
pub fn has_git_syntax(source: &str) -> bool {
    has_scheme(source) || has_scp_syntax(source)
}

fn is_shorthand(source: &str) -> bool {
    let Some((owner, repository)) = source.split_once('/') else {
        return false;
    };
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-');
    owner
        .bytes()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && owner.bytes().all(allowed)
        && !repository.is_empty()
        && repository.bytes().all(allowed)
}

#[must_use]
pub fn expand_shorthand(source: &str) -> String {
    if !is_shorthand(source) {
        return source.to_owned();
    }
    if Path::new(source)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("git"))
    {
        format!("https://github.com/{source}")
    } else {
        format!("https://github.com/{source}.git")
    }
}

pub fn classify(source: &str, directory: &Path) -> Result<Source, String> {
    if source.is_empty() {
        return Err("the marketplace source must not be empty".to_owned());
    }
    if has_git_syntax(source) {
        return Ok(Source::Git(source.to_owned()));
    }
    let path = directory.join(source);
    match fs::canonicalize(&path) {
        Ok(real) if real.is_dir() => Ok(Source::Local(real)),
        Ok(_) => Err(format!(
            "the local source {source} is not a directory; a marketplace source is a directory or a Git repository"
        )),
        Err(error)
            if error.kind() == ErrorKind::NotFound && fs::symlink_metadata(&path).is_err() =>
        {
            Ok(Source::Git(expand_shorthand(source)))
        }
        Err(error) => Err(format!("cannot inspect the local source {source}: {error}")),
    }
}

fn authority_end(source: &str) -> usize {
    if has_scheme(source) {
        let start = source.find("://").map_or(0, |at| at + 3);
        return source[start..]
            .find('/')
            .map_or(source.len(), |slash| start + slash);
    }
    if has_scp_syntax(source) {
        return source.find(':').unwrap_or_default();
    }
    0
}

#[must_use]
pub fn split_ref(source: &str) -> (&str, Option<&str>) {
    let end = authority_end(source);
    match source[end..].rfind('@') {
        Some(at) => (&source[..end + at], Some(&source[end + at + 1..])),
        None => (source, None),
    }
}

pub fn classify_requested(
    typed: &str,
    directory: &Path,
) -> Result<(Source, Option<String>), String> {
    let classified = classify(typed, directory)?;
    if matches!(classified, Source::Local(_)) {
        return Ok((classified, None));
    }
    let (base, reference) = split_ref(typed);
    let Some(reference) = reference else {
        return Ok((classified, None));
    };
    if reference.is_empty() {
        return Err(format!(
            "the version suffix of {} is empty; name a tag, a branch or a commit after the @",
            credential_free(typed)
        ));
    }
    match classify(base, directory)? {
        Source::Local(_) => Err(format!(
            "the local source {base} cannot carry a version: a local marketplace is a live reference, so there is no version to pin it to"
        )),
        git @ Source::Git(_) => Ok((git, Some(reference.to_owned()))),
    }
}

struct Url<'a> {
    scheme: &'a str,
    authority_start: usize,
    authority: &'a str,
    path: &'a str,
}

fn split_url(source: &str) -> Option<Url<'_>> {
    let (scheme, rest) = source.split_once("://")?;
    let authority_start = scheme.len() + 3;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len()).max(end);
    Some(Url {
        scheme,
        authority_start,
        authority: &rest[..end],
        path: &rest[end..path_end],
    })
}

fn userinfo(source: &str) -> Option<(usize, &str)> {
    let url = split_url(source)?;
    let at = url.authority.rfind('@')?;
    Some((url.authority_start, &url.authority[..at]))
}

#[must_use]
pub fn is_http(source: &str) -> bool {
    split_url(source).is_some_and(|url| {
        url.scheme.eq_ignore_ascii_case("http") || url.scheme.eq_ignore_ascii_case("https")
    })
}

fn decode(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = path.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[must_use]
pub fn derive_ssh(source: &str) -> Option<String> {
    if !is_http(source) {
        return None;
    }
    let url = split_url(source)?;
    let host_port = url.authority.rsplit('@').next().unwrap_or_default();
    let host = if host_port.starts_with('[') {
        host_port.split_inclusive(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    let path = url.path.trim_start_matches('/');
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("git@{host}:{}", decode(path)?))
}

#[must_use]
pub fn credential_free(source: &str) -> String {
    match userinfo(source) {
        Some((start, userinfo)) => {
            format!(
                "{}{}",
                &source[..start],
                &source[start + userinfo.len() + 1..]
            )
        }
        None => source.to_owned(),
    }
}

#[must_use]
pub fn redactions(source: &str) -> Vec<String> {
    let Some((_, userinfo)) = userinfo(source) else {
        return Vec::new();
    };
    let user = userinfo.split(':').next().unwrap_or_default();
    let mut runs: Vec<String> = [userinfo, user]
        .into_iter()
        .filter(|run| !run.is_empty())
        .map(|run| format!("{run}@"))
        .collect();
    runs.dedup();
    runs
}

#[must_use]
pub fn redact(text: &str, redactions: &[String]) -> String {
    redactions
        .iter()
        .fold(text.to_owned(), |text, run| text.replace(run.as_str(), ""))
}
