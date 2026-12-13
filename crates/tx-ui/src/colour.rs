use std::ffi::OsString;

const NO_COLOR: &str = "NO_COLOR";
const FORCE_COLOR: &str = "FORCE_COLOR";
const TERM: &str = "TERM";

fn forced(value: &OsString) -> Option<bool> {
    let text = value.to_string_lossy();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(text != "0" && !text.eq_ignore_ascii_case("false"))
}

#[must_use]
pub fn hues_enabled(
    request: Option<bool>,
    environment: impl Fn(&str) -> Option<OsString>,
    terminal: bool,
) -> bool {
    if let Some(requested) = request {
        return requested;
    }
    if environment(NO_COLOR).is_some() {
        return false;
    }
    if let Some(forced) = environment(FORCE_COLOR).as_ref().and_then(forced) {
        return forced;
    }
    if environment(TERM).is_some_and(|term| term == "dumb") {
        return false;
    }
    terminal
}
