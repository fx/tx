use std::{cmp::Ordering, fmt};

use regex::Captures;

use crate::{
    grammar::{GRAMMAR, split_whitespace, trim},
    version::{MAX_SAFE_INTEGER, Version, safe_integer},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Comparator {
    operator: String,
    version: Option<Version>,
    value: String,
}

const NULL_SET: &str = "<0.0.0-0";

impl Comparator {
    fn parse(text: &str) -> Option<Self> {
        let text = split_whitespace(trim(text)).join(" ");
        let captures = GRAMMAR.comparator.captures(&text)?;
        let operator = match captures.get(1).map_or("", |operator| operator.as_str()) {
            "=" => "",
            operator => operator,
        };
        let version = match captures.get(2) {
            Some(version) => Some(Version::parse_reference(version.as_str())?),
            None => None,
        };
        let value = version
            .as_ref()
            .map_or_else(String::new, |version| format!("{operator}{version}"));
        Some(Self {
            operator: operator.to_owned(),
            version,
            value,
        })
    }

    fn test(&self, candidate: &Version) -> bool {
        let Some(version) = &self.version else {
            return true;
        };
        let order = candidate.reference_precedence(version);
        match self.operator.as_str() {
            ">" => order == Ordering::Greater,
            ">=" => order != Ordering::Less,
            "<" => order == Ordering::Less,
            "<=" => order != Ordering::Greater,
            _ => order == Ordering::Equal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    set: Vec<Vec<Comparator>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidRange;

impl fmt::Display for InvalidRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("not a valid version range")
    }
}

fn is_x(identifier: Option<&str>) -> bool {
    matches!(identifier, None | Some("" | "x" | "X" | "*"))
}

fn plus_one(digits: &str) -> String {
    match safe_integer(digits) {
        Some(value) if value < MAX_SAFE_INTEGER => (value + 1).to_string(),
        _ => format!("{digits}0"),
    }
}

fn group<'a>(captures: &Captures<'a>, index: usize) -> Option<&'a str> {
    captures.get(index).map(|group| group.as_str())
}

fn text<'a>(captures: &Captures<'a>, index: usize) -> &'a str {
    group(captures, index).unwrap_or_default()
}

fn replace_hyphen(captures: &Captures<'_>) -> String {
    let from = if is_x(group(captures, 2)) {
        String::new()
    } else if is_x(group(captures, 3)) {
        format!(">={}.0.0", text(captures, 2))
    } else if is_x(group(captures, 4)) {
        format!(">={}.{}.0", text(captures, 2), text(captures, 3))
    } else {
        format!(">={}", text(captures, 1))
    };
    let to = if is_x(group(captures, 8)) {
        String::new()
    } else if is_x(group(captures, 9)) {
        format!("<{}.0.0-0", plus_one(text(captures, 8)))
    } else if is_x(group(captures, 10)) {
        format!("<{}.{}.0-0", text(captures, 8), plus_one(text(captures, 9)))
    } else if let Some(prerelease) = group(captures, 11) {
        format!(
            "<={}.{}.{}-{prerelease}",
            text(captures, 8),
            text(captures, 9),
            text(captures, 10)
        )
    } else {
        format!("<={}", text(captures, 7))
    };
    trim(&format!("{from} {to}")).to_owned()
}

fn lower_bound(major: &str, minor: &str, patch: &str, prerelease: Option<&str>) -> String {
    match prerelease {
        Some(prerelease) => format!(">={major}.{minor}.{patch}-{prerelease}"),
        None => format!(">={major}.{minor}.{patch}"),
    }
}

fn replace_tilde(captures: &Captures<'_>) -> String {
    let (major, minor, patch) = (group(captures, 1), group(captures, 2), group(captures, 3));
    let major_text = major.unwrap_or_default();
    let minor_text = minor.unwrap_or_default();
    if is_x(major) {
        String::new()
    } else if is_x(minor) {
        format!(">={major_text}.0.0 <{}.0.0-0", plus_one(major_text))
    } else if is_x(patch) {
        format!(
            ">={major_text}.{minor_text}.0 <{major_text}.{}.0-0",
            plus_one(minor_text)
        )
    } else {
        format!(
            "{} <{major_text}.{}.0-0",
            lower_bound(
                major_text,
                minor_text,
                patch.unwrap_or_default(),
                group(captures, 4)
            ),
            plus_one(minor_text)
        )
    }
}

fn replace_caret(captures: &Captures<'_>) -> String {
    let (major, minor, patch) = (group(captures, 1), group(captures, 2), group(captures, 3));
    let major_text = major.unwrap_or_default();
    let minor_text = minor.unwrap_or_default();
    let patch_text = patch.unwrap_or_default();
    if is_x(major) {
        String::new()
    } else if is_x(minor) {
        format!(">={major_text}.0.0 <{}.0.0-0", plus_one(major_text))
    } else if is_x(patch) {
        if major_text == "0" {
            format!(
                ">={major_text}.{minor_text}.0 <{major_text}.{}.0-0",
                plus_one(minor_text)
            )
        } else {
            format!(
                ">={major_text}.{minor_text}.0 <{}.0.0-0",
                plus_one(major_text)
            )
        }
    } else {
        let lower = lower_bound(major_text, minor_text, patch_text, group(captures, 4));
        let upper = if major_text != "0" {
            format!("{}.0.0-0", plus_one(major_text))
        } else if minor_text != "0" {
            format!("{major_text}.{}.0-0", plus_one(minor_text))
        } else {
            format!("{major_text}.{minor_text}.{}-0", plus_one(patch_text))
        };
        format!("{lower} <{upper}")
    }
}

fn replace_xrange(whole: &str, captures: &Captures<'_>) -> String {
    let (major, minor, patch) = (group(captures, 2), group(captures, 3), group(captures, 4));
    if (is_x(major) && !is_x(minor))
        || (is_x(minor) && !text(captures, 4).is_empty() && !is_x(patch))
    {
        return whole.to_owned();
    }
    let x_major = is_x(major);
    let x_minor = x_major || is_x(minor);
    let x_patch = x_minor || is_x(patch);
    let mut gtlt = text(captures, 1);
    if gtlt == "=" && x_patch {
        gtlt = "";
    }
    let major_text = major.unwrap_or_default();
    let minor_text = minor.unwrap_or_default();
    if x_major {
        if gtlt == ">" || gtlt == "<" {
            NULL_SET.to_owned()
        } else {
            "*".to_owned()
        }
    } else if !gtlt.is_empty() && x_patch {
        let mut major = major_text.to_owned();
        let mut minor = if x_minor { "0" } else { minor_text }.to_owned();
        if gtlt == ">" {
            gtlt = ">=";
            if x_minor {
                major = plus_one(major_text);
            } else {
                minor = plus_one(minor_text);
            }
        } else if gtlt == "<=" {
            gtlt = "<";
            if x_minor {
                major = plus_one(major_text);
            } else {
                minor = plus_one(minor_text);
            }
        }
        let prerelease = if gtlt == "<" { "-0" } else { "" };
        format!("{gtlt}{major}.{minor}.0{prerelease}")
    } else if x_minor {
        format!(">={major_text}.0.0 <{}.0.0-0", plus_one(major_text))
    } else if x_patch {
        format!(
            ">={major_text}.{minor_text}.0 <{major_text}.{}.0-0",
            plus_one(minor_text)
        )
    } else {
        whole.to_owned()
    }
}

fn each_word(text: &str, replace: impl Fn(&str) -> String) -> String {
    split_whitespace(text)
        .into_iter()
        .map(replace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_comparator(comparator: &str) -> String {
    let comparator = GRAMMAR.build.replace(comparator, "");
    let comparator = each_word(trim(&comparator), |word| {
        GRAMMAR.caret.replace(word, replace_caret).into_owned()
    });
    let comparator = each_word(trim(&comparator), |word| {
        GRAMMAR.tilde.replace(word, replace_tilde).into_owned()
    });
    let comparator = each_word(&comparator, |word| {
        let word = trim(word);
        GRAMMAR
            .xrange
            .replace(word, |captures: &Captures<'_>| {
                replace_xrange(word, captures)
            })
            .into_owned()
    });
    GRAMMAR.star.replace(trim(&comparator), "").into_owned()
}

fn parse_conjunction(range: &str) -> Option<Vec<Comparator>> {
    let range = GRAMMAR.build_strip.replace_all(range, "");
    let range = GRAMMAR.hyphen.replace(&range, replace_hyphen);
    let range = GRAMMAR.comparator_trim.replace_all(&range, "$1$2$3");
    let range = GRAMMAR.tilde_trim.replace_all(&range, "$1~");
    let range = GRAMMAR.caret_trim.replace_all(&range, "$1^");
    let expanded = range
        .split(' ')
        .map(parse_comparator)
        .collect::<Vec<_>>()
        .join(" ");
    let parsed = split_whitespace(&expanded)
        .into_iter()
        .map(|word| Comparator::parse(&GRAMMAR.greater_or_equal_zero.replace(trim(word), "")))
        .collect::<Option<Vec<_>>>()?;
    let mut comparators: Vec<Comparator> = Vec::new();
    for comparator in parsed {
        if comparator.value == NULL_SET {
            return Some(vec![comparator]);
        }
        if !comparators
            .iter()
            .any(|existing| existing.value == comparator.value)
        {
            comparators.push(comparator);
        }
    }
    if comparators.len() > 1 {
        comparators.retain(|comparator| !comparator.value.is_empty());
    }
    Some(comparators)
}

impl Range {
    pub fn parse(text: &str) -> Result<Self, InvalidRange> {
        let raw = split_whitespace(trim(text)).join(" ");
        let mut set = Vec::new();
        for part in raw.split("||") {
            set.push(parse_conjunction(trim(part)).ok_or(InvalidRange)?);
        }
        if set.len() > 1 {
            let first = set[0].clone();
            set.retain(|conjunction| conjunction[0].value != NULL_SET);
            if set.is_empty() {
                set = vec![first];
            } else if let Some(any) = set
                .iter()
                .find(|conjunction| conjunction.len() == 1 && conjunction[0].value.is_empty())
            {
                set = vec![any.clone()];
            }
        }
        Ok(Self { set })
    }

    #[must_use]
    pub fn matches(&self, version: &Version) -> bool {
        version.is_representable()
            && self.set.iter().any(|conjunction| {
                conjunction
                    .iter()
                    .all(|comparator| comparator.test(version))
                    && (!version.has_prerelease()
                        || conjunction.iter().any(|comparator| {
                            comparator.version.as_ref().is_some_and(|allowed| {
                                allowed.has_prerelease() && allowed.same_release(version)
                            })
                        }))
            })
    }
}

impl fmt::Display for Range {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self
            .set
            .iter()
            .map(|conjunction| {
                conjunction
                    .iter()
                    .map(|comparator| comparator.value.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("||");
        if text.is_empty() {
            formatter.write_str("*")
        } else {
            formatter.write_str(&text)
        }
    }
}
