use std::{cmp::Ordering, fmt};

use crate::grammar::{GRAMMAR, trim};

pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

const MAX_LENGTH: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<String>,
    text: String,
}

pub(crate) fn safe_integer(digits: &str) -> Option<u64> {
    if digits.len() > 16 {
        return None;
    }
    digits
        .parse::<u64>()
        .ok()
        .filter(|value| *value <= MAX_SAFE_INTEGER)
}

fn is_numeric(identifier: &str) -> bool {
    !identifier.is_empty() && identifier.bytes().all(|byte| byte.is_ascii_digit())
}

fn numeric_value(identifier: &str) -> f64 {
    identifier.parse::<f64>().unwrap_or(f64::NAN)
}

fn compare_identifiers(left: &str, right: &str) -> Ordering {
    match (is_numeric(left), is_numeric(right)) {
        (true, true) => numeric_value(left)
            .partial_cmp(&numeric_value(right))
            .unwrap_or(Ordering::Equal),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => left.cmp(right),
    }
}

impl Version {
    pub(crate) fn parse_reference(text: &str) -> Option<Self> {
        if text.len() > MAX_LENGTH {
            return None;
        }
        let captures = GRAMMAR.full.captures(trim(text))?;
        let major = safe_integer(&captures[1])?;
        let minor = safe_integer(&captures[2])?;
        let patch = safe_integer(&captures[3])?;
        let prerelease: Vec<String> = captures.get(4).map_or_else(Vec::new, |identifiers| {
            identifiers.as_str().split('.').map(str::to_owned).collect()
        });
        let mut text = format!("{major}.{minor}.{patch}");
        if !prerelease.is_empty() {
            text.push('-');
            text.push_str(&prerelease.join("."));
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease,
            text,
        })
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.starts_with('v') || trim(text) != text {
            return None;
        }
        Self::parse_reference(text)
    }

    #[must_use]
    pub fn has_prerelease(&self) -> bool {
        !self.prerelease.is_empty()
    }

    pub(crate) fn same_release(&self, other: &Self) -> bool {
        self.major == other.major && self.minor == other.minor && self.patch == other.patch
    }

    fn compare_prerelease(&self, other: &Self) -> Ordering {
        match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
            (false, true) => return Ordering::Less,
            (true, false) => return Ordering::Greater,
            (true, true) => return Ordering::Equal,
            (false, false) => {}
        }
        let mut index = 0;
        loop {
            match (self.prerelease.get(index), other.prerelease.get(index)) {
                (None, None) => return Ordering::Equal,
                (Some(_), None) => return Ordering::Greater,
                (None, Some(_)) => return Ordering::Less,
                (Some(left), Some(right)) if left == right => index += 1,
                (Some(left), Some(right)) => return compare_identifiers(left, right),
            }
        }
    }

    #[must_use]
    pub fn precedence(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| self.compare_prerelease(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}
