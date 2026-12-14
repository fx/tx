use url::{ParseError, Url};

pub const ADDRESS_BOUND: usize = 2048;

const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

pub fn address(text: &str) -> Result<String, String> {
    let parsed = Url::parse(text).map_err(|error| match error {
        ParseError::RelativeUrlWithoutBase => String::from("it is not an absolute address"),
        other => format!("it is not an address: {other}"),
    })?;
    if !SCHEMES.contains(&parsed.scheme()) {
        return Err(format!(
            "its scheme {} is not http, https or mailto",
            parsed.scheme()
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(String::from("it carries a username or a password"));
    }
    let serialised = String::from(parsed);
    if serialised.len() > ADDRESS_BOUND {
        return Err(format!(
            "it is {} characters long, more than the {ADDRESS_BOUND} an address may have",
            serialised.len()
        ));
    }
    Ok(serialised)
}

#[cfg(test)]
mod tests {
    use super::{ADDRESS_BOUND, address};

    #[test]
    fn every_address_is_accepted_as_its_serialisation_or_refused_with_its_reason() {
        let path = |length: usize| "a".repeat(length - "https://example.com/".len());
        let exact = format!("https://example.com/{}", path(ADDRESS_BOUND));
        let over = format!("https://example.com/{}", path(ADDRESS_BOUND + 1));
        let table: [(&str, Result<&str, &str>); 22] = [
            ("https://example.com/docs", Ok("https://example.com/docs")),
            ("http://example.org", Ok("http://example.org/")),
            (
                "mailto:someone@example.com?subject=Hi",
                Ok("mailto:someone@example.com?subject=Hi"),
            ),
            ("HTTPS://Example.COM/a b", Ok("https://example.com/a%20b")),
            (
                "MAILTO:Someone@Example.com",
                Ok("mailto:Someone@Example.com"),
            ),
            (
                "https://example.com/caf\u{e9}?q=\u{fc}#\u{f6}",
                Ok("https://example.com/caf%C3%A9?q=%C3%BC#%C3%B6"),
            ),
            (
                "https://b\u{fc}cher.example/",
                Ok("https://xn--bcher-kva.example/"),
            ),
            (
                "  https://example.com:8080/x  ",
                Ok("https://example.com:8080/x"),
            ),
            ("https://example.com:443/", Ok("https://example.com/")),
            ("/docs", Err("it is not an absolute address")),
            ("example.com/docs", Err("it is not an absolute address")),
            ("", Err("it is not an absolute address")),
            (
                "javascript:alert(1)",
                Err("its scheme javascript is not http, https or mailto"),
            ),
            (
                "file:///etc/passwd",
                Err("its scheme file is not http, https or mailto"),
            ),
            (
                "data:text/html,hi",
                Err("its scheme data is not http, https or mailto"),
            ),
            (
                "tel:+15555550100",
                Err("its scheme tel is not http, https or mailto"),
            ),
            (
                "tx-custom://open",
                Err("its scheme tx-custom is not http, https or mailto"),
            ),
            (
                "https://user@example.com/",
                Err("it carries a username or a password"),
            ),
            (
                "https://:secret@example.com/",
                Err("it carries a username or a password"),
            ),
            (
                "https://user:secret@example.com/",
                Err("it carries a username or a password"),
            ),
            ("http://", Err("it is not an address: empty host")),
            (
                "https://exa mple.com/",
                Err("it is not an address: invalid international domain name"),
            ),
        ];
        for (text, wanted) in table {
            assert_eq!(
                address(text),
                wanted.map(str::to_owned).map_err(str::to_owned),
                "{text}"
            );
        }
        assert_eq!(address(&exact), Ok(exact.clone()));
        assert_eq!(exact.len(), ADDRESS_BOUND);
        assert_eq!(
            address(&over),
            Err(format!(
                "it is {} characters long, more than the 2048 an address may have",
                ADDRESS_BOUND + 1
            ))
        );
        let spelled = format!("HTTPS://EXAMPLE.COM/{}", path(ADDRESS_BOUND));
        assert_eq!(address(&spelled), Ok(exact));
        let encoded = format!("https://example.com/{} ", "\u{e9}".repeat(300));
        assert!(address(&encoded).is_ok_and(|serialised| serialised.len() == 20 + 300 * 6));
    }
}
