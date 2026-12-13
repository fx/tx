use std::{ffi::OsString, os::unix::ffi::OsStringExt};

use tx_ui::hues_enabled;

struct Case {
    name: &'static str,
    request: Option<bool>,
    environment: &'static [(&'static str, &'static str)],
    terminal: bool,
    hues: bool,
}

const CASES: &[Case] = &[
    Case {
        name: "nothing decides on a terminal",
        request: None,
        environment: &[],
        terminal: true,
        hues: true,
    },
    Case {
        name: "redirected output drops colour",
        request: None,
        environment: &[],
        terminal: false,
        hues: false,
    },
    Case {
        name: "a request for colour beats NO_COLOR",
        request: Some(true),
        environment: &[("NO_COLOR", "1"), ("TERM", "dumb")],
        terminal: false,
        hues: true,
    },
    Case {
        name: "a request against colour beats FORCE_COLOR",
        request: Some(false),
        environment: &[("FORCE_COLOR", "1")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "NO_COLOR with any value disables",
        request: None,
        environment: &[("NO_COLOR", "1")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "an empty NO_COLOR disables and beats FORCE_COLOR",
        request: None,
        environment: &[("NO_COLOR", ""), ("FORCE_COLOR", "1")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "FORCE_COLOR enables off a terminal",
        request: None,
        environment: &[("FORCE_COLOR", "1")],
        terminal: false,
        hues: true,
    },
    Case {
        name: "FORCE_COLOR beats a dumb terminal",
        request: None,
        environment: &[("FORCE_COLOR", "1"), ("TERM", "dumb")],
        terminal: true,
        hues: true,
    },
    Case {
        name: "any other FORCE_COLOR value enables",
        request: None,
        environment: &[("FORCE_COLOR", "true")],
        terminal: false,
        hues: true,
    },
    Case {
        name: "FORCE_COLOR 0 disables on a terminal",
        request: None,
        environment: &[("FORCE_COLOR", "0")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "FORCE_COLOR false disables on a terminal",
        request: None,
        environment: &[("FORCE_COLOR", "false")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "FORCE_COLOR false is read without regard to case or surrounding space",
        request: None,
        environment: &[("FORCE_COLOR", " FALSE ")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "FORCE_COLOR 0 decides whatever TERM says",
        request: None,
        environment: &[("FORCE_COLOR", "0"), ("TERM", "xterm")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "an empty FORCE_COLOR is passed over",
        request: None,
        environment: &[("FORCE_COLOR", ""), ("TERM", "dumb")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "a blank FORCE_COLOR is passed over",
        request: None,
        environment: &[("FORCE_COLOR", " \t")],
        terminal: false,
        hues: false,
    },
    Case {
        name: "a blank FORCE_COLOR leaves a terminal its colour",
        request: None,
        environment: &[("FORCE_COLOR", "  ")],
        terminal: true,
        hues: true,
    },
    Case {
        name: "a dumb terminal disables",
        request: None,
        environment: &[("TERM", "dumb")],
        terminal: true,
        hues: false,
    },
    Case {
        name: "any other TERM leaves the decision to the stream",
        request: None,
        environment: &[("TERM", "xterm-256color")],
        terminal: true,
        hues: true,
    },
    Case {
        name: "TERM dumb is matched exactly",
        request: None,
        environment: &[("TERM", "dumb-ish")],
        terminal: true,
        hues: true,
    },
];

fn lookup(
    environment: &'static [(&'static str, &'static str)],
) -> impl Fn(&str) -> Option<OsString> {
    move |name| {
        environment
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(value))
    }
}

#[test]
fn the_first_input_that_decides_settles_the_question() {
    for case in CASES {
        assert_eq!(
            hues_enabled(case.request, lookup(case.environment), case.terminal),
            case.hues,
            "{}",
            case.name
        );
    }
}

#[test]
fn inputs_below_the_one_that_decides_are_never_read() {
    let read = std::cell::RefCell::new(Vec::new());
    let environment = |name: &str| {
        read.borrow_mut().push(name.to_owned());
        (name == "NO_COLOR").then(OsString::new)
    };
    assert!(!hues_enabled(None, environment, true));
    assert_eq!(*read.borrow(), ["NO_COLOR"]);
    read.borrow_mut().clear();
    assert!(hues_enabled(Some(true), environment, false));
    assert!(read.borrow().is_empty());
}

#[test]
fn a_force_color_that_is_not_text_still_forces_colour() {
    let environment = |name: &str| (name == "FORCE_COLOR").then(|| OsString::from_vec(vec![0xff]));
    assert!(hues_enabled(None, environment, false));
}
