use std::cmp::Ordering;

use tx_market::{InvalidRange, Range, Version};

fn version(text: &str) -> Version {
    Version::parse(text).expect("a semantic version")
}

fn satisfies(range: &str, candidate: &str) -> bool {
    Range::parse(range)
        .expect("a valid range")
        .matches(&version(candidate))
}

#[test]
fn a_prerelease_tx_is_matched_by_the_prerelease_rule() {
    assert!(satisfies("^4.0.0-rc.0", "4.0.0-rc.1"));
    assert!(!satisfies(">=3.0.0", "4.0.0-rc.1"));
    assert!(!satisfies("^4.0.0", "4.0.0-rc.1"));
}

#[test]
fn build_metadata_does_not_affect_satisfaction() {
    assert!(satisfies("1.4.0", "1.4.0+build.7"));
    assert_eq!(
        version("1.4.0+a").precedence(&version("1.4.0+b")),
        Ordering::Equal
    );
}

#[test]
fn an_invalid_range_is_reported() {
    assert_eq!(Range::parse("^3.0.0 garbage"), Err(InvalidRange));
    assert_eq!(InvalidRange.to_string(), "not a valid version range");
}

#[test]
fn a_range_displays_in_canonical_form() {
    assert_eq!(Range::parse("").expect("a range").to_string(), "*");
    assert_eq!(
        Range::parse("^1.2 || ~2.1").expect("a range").to_string(),
        ">=1.2.0 <2.0.0-0||>=2.1.0 <2.2.0-0"
    );
}

#[test]
fn a_version_must_be_written_without_prefix_or_padding() {
    assert!(Version::parse("v1.2.3").is_none());
    assert!(Version::parse(" 1.2.3").is_none());
    assert!(Version::parse("1.2").is_none());
    assert!(Version::parse("01.2.3").is_none());
    assert!(Version::parse("1.2.3-01").is_none());
    assert!(Version::parse("1.2.3\n").is_none());
    assert_eq!(version("1.2.3-beta.4+sha").to_string(), "1.2.3-beta.4");
}

#[test]
fn versions_are_ordered_by_precedence() {
    let ordered = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
        "1.0.1",
        "1.1.0",
        "2.0.0",
    ];
    for pair in ordered.windows(2) {
        assert_eq!(
            version(pair[0]).precedence(&version(pair[1])),
            Ordering::Less,
            "{pair:?}"
        );
        assert_eq!(
            version(pair[1]).precedence(&version(pair[0])),
            Ordering::Greater,
            "{pair:?}"
        );
    }
    assert_eq!(
        version("1.0.0-1").precedence(&version("1.0.0-a")),
        Ordering::Less
    );
    assert_eq!(
        version("1.0.0-a").precedence(&version("1.0.0-1")),
        Ordering::Greater
    );
    assert_eq!(
        version("1.0.0-9007199254740993").precedence(&version("1.0.0-9007199254740992")),
        Ordering::Greater
    );
    assert_eq!(
        version("99999999999999999999.0.0").precedence(&version("99999999999999999998.0.0")),
        Ordering::Greater
    );
    assert_eq!(
        version("2.0.0").precedence(&version("10000000000000000000.0.0")),
        Ordering::Less
    );
}

#[test]
fn any_semantic_version_is_a_version() {
    let long = format!("1.2.3-{}", "a".repeat(300));
    let large = "90071992547409910.0.0";
    for text in [
        long.as_str(),
        large,
        "9007199254740992.0.0",
        "1.9007199254740992.0",
        "1.0.9007199254740992",
    ] {
        let parsed = version(text);
        assert_eq!(parsed.to_string(), text);
        for range in ["*", ">=0.0.0", "<1.0.0 || >=1.0.0-0", ""] {
            assert!(
                !Range::parse(range).expect("a range").matches(&parsed),
                "{range} {text}"
            );
        }
    }
    assert!(
        Range::parse("*")
            .expect("a range")
            .matches(&version("9007199254740991.0.0"))
    );
}

#[test]
fn ranges_compare_large_prerelease_numbers_as_npm_does() {
    let range = Range::parse("1.0.0-9007199254740992").expect("a range");
    assert!(range.matches(&version("1.0.0-9007199254740993")));
    assert!(
        !Range::parse(">1.0.0-9007199254740992")
            .expect("a range")
            .matches(&version("1.0.0-9007199254740993"))
    );
}

#[test]
fn unsafe_bounds_make_a_range_invalid() {
    assert!(Range::parse("^9007199254740991.0.0").is_err());
    assert!(Range::parse(&format!("~1.{}.0", "9".repeat(20))).is_err());
    let long = format!("1.2.3-{}.{}", "a".repeat(200), "b".repeat(100));
    assert!(Range::parse(&long).is_err());
}

#[test]
fn build_metadata_does_not_affect_precedence() {
    use std::cmp::Ordering;
    assert_eq!(
        version("1.2.3+a").precedence(&version("1.2.3+b")),
        Ordering::Equal
    );
    assert_eq!(
        version("1.2.3-x.1+a").precedence(&version("1.2.3-x.1+b")),
        Ordering::Equal
    );
}
