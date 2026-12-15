use tx_plugin::ADDRESS_BOUND;

const LISTED: [&str; 22] = [
    "https://example.com/docs",
    "http://example.org",
    "mailto:someone@example.com?subject=Hi",
    "HTTPS://Example.COM/a b",
    "https://b\u{fc}cher.example/",
    "  https://example.com:8080/x  ",
    "/docs",
    "example.com/docs",
    "",
    "javascript:alert(1)",
    "file:///etc/passwd",
    "data:text/html,hi",
    "https://user@example.com/",
    "https://:secret@example.com/",
    "http://",
    "https://exa mple.com/",
    "https://exa%20mple.com/",
    "https://a%b.example/",
    "https://a<b.example/",
    "https://a>b.example/",
    "https://a^b.example/",
    "https://a|b.example/",
];

const ORIGIN: &str = "https://example.com/";

#[must_use]
pub fn addresses() -> Vec<String> {
    let mut listed: Vec<String> = LISTED.iter().map(|text| (*text).to_owned()).collect();
    listed.push(format!(
        "{ORIGIN}{}",
        "a".repeat(ADDRESS_BOUND + 1 - ORIGIN.len())
    ));
    listed
}
