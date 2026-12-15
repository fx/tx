use url::Url;

use crate::capability::Origins;

pub const ADDRESS_BOUND: usize = 2048;
pub const PICTURE_BOUND: u64 = 8 * 1024 * 1024;

pub type Received = Result<Vec<u8>, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remote {
    Local,
    Allowed(String),
    Refused(String),
}

#[must_use]
pub fn remote(src: &str, images: &Origins) -> Remote {
    let Ok(parsed) = Url::parse(src) else {
        return Remote::Local;
    };
    if parsed.scheme() != "https" {
        return Remote::Local;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Remote::Refused(String::from("it carries a username or a password"));
    }
    let reached = parsed.origin().ascii_serialization();
    let serialised = String::from(parsed);
    if serialised.len() > ADDRESS_BOUND {
        return Remote::Refused(format!(
            "it is {} characters long, more than the {ADDRESS_BOUND} an address may have",
            serialised.len()
        ));
    }
    if !images.allows(&reached) {
        return Remote::Refused(format!(
            "{reached} is not an origin the plugin is approved to show pictures from"
        ));
    }
    Remote::Allowed(serialised)
}

pub fn judged(url: &str, images: &Origins) -> Result<String, String> {
    match remote(url, images) {
        Remote::Allowed(serialised) => Ok(serialised),
        Remote::Refused(reason) => Err(reason),
        Remote::Local => Err(String::from("it is not an https address")),
    }
}

pub fn requested(url: &str, images: &Origins) -> Result<String, String> {
    judged(url, images).map_err(|reason| format!("the address {url} is refused: {reason}"))
}

const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

pub fn address(text: &str) -> Result<String, String> {
    let parsed = Url::parse(text).map_err(|_| String::from("it is not an address"))?;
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
    use super::{ADDRESS_BOUND, Remote, address, remote, requested};
    use crate::capability::Origins;

    #[test]
    fn a_remote_image_is_allowed_as_its_serialisation_or_refused_with_its_reason() {
        let approved = Origins::Listed(vec![
            String::from("https://img.example.com"),
            String::from("https://[::1]:8443"),
        ]);
        let allowed = |text: &str| Remote::Allowed(text.to_owned());
        let refused = |text: &str| Remote::Refused(text.to_owned());
        let table: [(&str, &Origins, Remote); 17] = [
            (
                "https://img.example.com/cat.png",
                &approved,
                allowed("https://img.example.com/cat.png"),
            ),
            (
                "https://img.example.com:443/a b.png",
                &approved,
                allowed("https://img.example.com/a%20b.png"),
            ),
            (
                "HTTPS://IMG.Example.COM/Cat.png",
                &approved,
                allowed("https://img.example.com/Cat.png"),
            ),
            (
                "https://[0:0::1]:8443/avatar",
                &approved,
                allowed("https://[::1]:8443/avatar"),
            ),
            (
                "https://img.example.org/cat.png",
                &approved,
                refused(
                    "https://img.example.org is not an origin the plugin is approved to show pictures from",
                ),
            ),
            (
                "https://img.example.com:8443/cat.png",
                &approved,
                refused(
                    "https://img.example.com:8443 is not an origin the plugin is approved to show pictures from",
                ),
            ),
            (
                "https://img.example.com/cat.png",
                &Origins::default(),
                refused(
                    "https://img.example.com is not an origin the plugin is approved to show pictures from",
                ),
            ),
            (
                "https://user@img.example.com/cat.png",
                &approved,
                refused("it carries a username or a password"),
            ),
            (
                "https://:secret@img.example.com/cat.png",
                &approved,
                refused("it carries a username or a password"),
            ),
            (
                "https://user@img.example.com/cat.png",
                &Origins::Any,
                refused("it carries a username or a password"),
            ),
            (
                "https://img.example.org/cat.png",
                &Origins::Any,
                allowed("https://img.example.org/cat.png"),
            ),
            (
                "https://localhost:9/x.png",
                &Origins::Any,
                allowed("https://localhost:9/x.png"),
            ),
            ("http://img.example.com/cat.png", &approved, Remote::Local),
            (
                "http://img.example.com/cat.png",
                &Origins::Any,
                Remote::Local,
            ),
            ("cat.png", &Origins::Any, Remote::Local),
            ("../avatars/cat.png", &approved, Remote::Local),
            ("data:image/png;base64,AA==", &Origins::Any, Remote::Local),
        ];
        for (text, origins, wanted) in table {
            assert_eq!(remote(text, origins), wanted, "{text}");
        }
    }

    #[test]
    fn a_remote_image_s_address_is_bounded_in_its_serialisation() {
        let path = |length: usize| "a".repeat(length - "https://img.example.com/".len());
        let exact = format!("https://img.example.com/{}", path(ADDRESS_BOUND));
        let over = format!("https://img.example.com/{}", path(ADDRESS_BOUND + 1));
        let approved = Origins::Listed(vec![String::from("https://img.example.com")]);
        let allowed = |text: &str| Remote::Allowed(text.to_owned());
        let refused = |text: &str| Remote::Refused(text.to_owned());
        let any = Origins::Any;
        assert_eq!(remote(&exact, &approved), allowed(&exact));
        assert_eq!(exact.len(), ADDRESS_BOUND);
        assert_eq!(
            remote(&over, &any),
            refused(&format!(
                "it is {} characters long, more than the 2048 an address may have",
                ADDRESS_BOUND + 1
            ))
        );
        let spelled = format!("HTTPS://IMG.EXAMPLE.COM/{}", path(ADDRESS_BOUND));
        assert_eq!(remote(&spelled, &approved), allowed(&exact));
    }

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
            ("/docs", Err("it is not an address")),
            ("example.com/docs", Err("it is not an address")),
            ("", Err("it is not an address")),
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
            ("http://", Err("it is not an address")),
            ("https://exa mple.com/", Err("it is not an address")),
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

    #[test]
    fn a_first_address_is_requested_only_when_its_origin_is_approved_and_it_is_https() {
        let approved = Origins::Listed(vec![String::from("https://img.example.com")]);
        let table: [(&str, Result<String, String>); 4] = [
            (
                "https://img.example.com:443/cat.png",
                Ok(String::from("https://img.example.com/cat.png")),
            ),
            (
                "https://img.example.org/cat.png",
                Err(String::from(
                    "the address https://img.example.org/cat.png is refused: https://img.example.org is not an origin the plugin is approved to show pictures from",
                )),
            ),
            (
                "http://img.example.com/cat.png",
                Err(String::from(
                    "the address http://img.example.com/cat.png is refused: it is not an https address",
                )),
            ),
            (
                "https://user@img.example.com/cat.png",
                Err(String::from(
                    "the address https://user@img.example.com/cat.png is refused: it carries a username or a password",
                )),
            ),
        ];
        for (url, expected) in table {
            assert_eq!(requested(url, &approved), expected, "{url}");
        }
    }
}
