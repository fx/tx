use std::{cmp::Ordering, fmt};

use regex::Captures;

use crate::grammar::{GRAMMAR, trim};

pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

const MAX_LENGTH: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    major: String,
    minor: String,
    patch: String,
    prerelease: Vec<String>,
    text: String,
    representable: bool,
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

fn compare_numbers(left: &str, right: &str) -> Ordering {
    (left.len(), left).cmp(&(right.len(), right))
}

fn compare_as_floats(left: &str, right: &str) -> Ordering {
    left.parse::<f64>()
        .ok()
        .partial_cmp(&right.parse::<f64>().ok())
        .unwrap_or(Ordering::Equal)
}

type Numbers = fn(&str, &str) -> Ordering;

fn compare_identifiers(left: &str, right: &str, numbers: Numbers) -> Ordering {
    match (is_numeric(left), is_numeric(right)) {
        (true, true) => numbers(left, right),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => left.cmp(right),
    }
}

impl Version {
    fn build(captures: &Captures<'_>, length: usize) -> Self {
        let (major, minor, patch) = (&captures[1], &captures[2], &captures[3]);
        let prerelease: Vec<String> = captures.get(4).map_or_else(Vec::new, |identifiers| {
            identifiers.as_str().split('.').map(str::to_owned).collect()
        });
        let mut text = format!("{major}.{minor}.{patch}");
        if !prerelease.is_empty() {
            text.push('-');
            text.push_str(&prerelease.join("."));
        }
        let representable = length <= MAX_LENGTH
            && [major, minor, patch]
                .iter()
                .all(|digits| safe_integer(digits).is_some());
        Self {
            major: major.to_owned(),
            minor: minor.to_owned(),
            patch: patch.to_owned(),
            prerelease,
            text,
            representable,
        }
    }

    pub(crate) fn parse_reference(text: &str) -> Option<Self> {
        if text.len() > MAX_LENGTH {
            return None;
        }
        let captures = GRAMMAR.full.captures(trim(text))?;
        Some(Self::build(&captures, text.len())).filter(|version| version.representable)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let captures = GRAMMAR.semver.captures(text)?;
        Some(Self::build(&captures, text.len()))
    }

    pub(crate) fn is_representable(&self) -> bool {
        self.representable
    }

    #[must_use]
    pub fn has_prerelease(&self) -> bool {
        !self.prerelease.is_empty()
    }

    pub(crate) fn same_release(&self, other: &Self) -> bool {
        self.major == other.major && self.minor == other.minor && self.patch == other.patch
    }

    fn compare_prerelease(&self, other: &Self, numbers: Numbers) -> Ordering {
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
                (Some(left), Some(right)) => return compare_identifiers(left, right, numbers),
            }
        }
    }

    fn compare(&self, other: &Self, numbers: Numbers) -> Ordering {
        compare_numbers(&self.major, &other.major)
            .then(compare_numbers(&self.minor, &other.minor))
            .then(compare_numbers(&self.patch, &other.patch))
            .then_with(|| self.compare_prerelease(other, numbers))
    }

    #[must_use]
    pub fn precedence(&self, other: &Self) -> Ordering {
        self.compare(other, compare_numbers)
    }

    pub(crate) fn reference_precedence(&self, other: &Self) -> Ordering {
        self.compare(other, compare_as_floats)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}
