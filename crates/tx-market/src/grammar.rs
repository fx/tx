use std::sync::LazyLock;

use regex::Regex;

const WHITESPACE: [char; 25] = [
    '\t', '\n', '\u{b}', '\u{c}', '\r', ' ', '\u{a0}', '\u{1680}', '\u{2000}', '\u{2001}',
    '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}',
    '\u{200a}', '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}',
];

const WHITESPACE_CLASS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

const LETTER_DASH_NUMBER: &str = "[a-zA-Z0-9-]";

const MAX_LENGTH: usize = 256;

const MAX_SAFE_BUILD_LENGTH: usize = MAX_LENGTH - 6;

pub fn is_whitespace(character: char) -> bool {
    WHITESPACE.contains(&character)
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_whitespace)
}

pub fn split_whitespace(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if is_whitespace(character) {
            pieces.push(&text[start..index]);
            let mut end = index + character.len_utf8();
            while let Some(&(next, following)) = characters.peek() {
                if !is_whitespace(following) {
                    break;
                }
                end = next + following.len_utf8();
                characters.next();
            }
            start = end;
        }
    }
    pieces.push(&text[start..]);
    pieces
}

fn safe(source: &str) -> String {
    let replacements = [
        (r"\s", 1),
        (r"\d", MAX_LENGTH),
        (LETTER_DASH_NUMBER, MAX_SAFE_BUILD_LENGTH),
    ];
    let mut value = source.to_owned();
    for (token, max) in replacements {
        value = value
            .replace(&format!("{token}*"), &format!("{token}{{0,{max}}}"))
            .replace(&format!("{token}+"), &format!("{token}{{1,{max}}}"));
    }
    value
}

fn compile(source: &str) -> Regex {
    let translated = source
        .replace(r"\s", WHITESPACE_CLASS)
        .replace(r"\d", "[0-9]");
    Regex::new(&translated).expect("the range grammar compiles")
}

pub struct Grammar {
    pub semver: Regex,
    pub full: Regex,
    pub comparator: Regex,
    pub comparator_trim: Regex,
    pub tilde_trim: Regex,
    pub caret_trim: Regex,
    pub tilde: Regex,
    pub caret: Regex,
    pub xrange: Regex,
    pub hyphen: Regex,
    pub star: Regex,
    pub greater_or_equal_zero: Regex,
    pub build: Regex,
    pub build_strip: Regex,
}

impl Grammar {
    fn new() -> Self {
        let numeric = r"0|[1-9]\d*";
        let numeric_loose = r"\d+";
        let non_numeric = format!(r"\d*[a-zA-Z-]{LETTER_DASH_NUMBER}*");
        let main = format!(r"({numeric})\.({numeric})\.({numeric})");
        let main_loose = format!(r"({numeric_loose})\.({numeric_loose})\.({numeric_loose})");
        let prerelease_identifier = format!("(?:{non_numeric}|{numeric})");
        let prerelease_identifier_loose = format!("(?:{non_numeric}|{numeric_loose})");
        let prerelease = format!(r"(?:-({prerelease_identifier}(?:\.{prerelease_identifier})*))");
        let prerelease_loose =
            format!(r"(?:-?({prerelease_identifier_loose}(?:\.{prerelease_identifier_loose})*))");
        let build_identifier = format!("{LETTER_DASH_NUMBER}+");
        let build = format!(r"(?:\+({build_identifier}(?:\.{build_identifier})*))");
        let full_plain = format!("v?{main}{prerelease}?{build}?");
        let loose_plain = format!(r"[v=\s]*{main_loose}{prerelease_loose}?{build}?");
        let gtlt = "((?:<|>)?=?)";
        let xrange_identifier = format!(r"{numeric}|x|X|\*");
        let xrange_plain = format!(
            r"[v=\s]*({xrange_identifier})(?:\.({xrange_identifier})(?:\.({xrange_identifier})(?:{prerelease})?{build}?)?)?"
        );
        let lone_tilde = "(?:~>?)";
        let lone_caret = r"(?:\^)";
        let grammar = |source: &str| compile(&safe(source));
        Self {
            semver: compile(&format!("^{main}{prerelease}?{build}?$")),
            full: grammar(&format!("^{full_plain}$")),
            comparator: grammar(&format!(r"^{gtlt}\s*({full_plain})$|^$")),
            comparator_trim: grammar(&format!(r"(\s*){gtlt}\s*({loose_plain}|{xrange_plain})")),
            tilde_trim: grammar(&format!(r"(\s*){lone_tilde}\s+")),
            caret_trim: grammar(&format!(r"(\s*){lone_caret}\s+")),
            tilde: grammar(&format!("^{lone_tilde}{xrange_plain}$")),
            caret: grammar(&format!("^{lone_caret}{xrange_plain}$")),
            xrange: grammar(&format!(r"^{gtlt}\s*{xrange_plain}$")),
            hyphen: grammar(&format!(r"^\s*({xrange_plain})\s+-\s+({xrange_plain})\s*$")),
            star: grammar(r"(<|>)?=?\s*\*"),
            greater_or_equal_zero: grammar(r"^\s*>=\s*0\.0\.0\s*$"),
            build: grammar(&build),
            build_strip: compile(&build),
        }
    }
}

pub static GRAMMAR: LazyLock<Grammar> = LazyLock::new(Grammar::new);
