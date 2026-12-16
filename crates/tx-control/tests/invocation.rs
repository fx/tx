use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

use tx_control::{Invocation, USAGE, invocation};

fn given(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

#[test]
fn serve_takes_a_socket_and_whatever_tx_would_be_given() {
    assert_eq!(
        invocation(&given(&["serve", "tx.sock"])),
        Invocation::Serve {
            socket: PathBuf::from("tx.sock"),
            rest: Vec::new(),
        }
    );
    assert_eq!(
        invocation(&given(&["serve", "tx.sock", "notes", "--help", "-V"])),
        Invocation::Serve {
            socket: PathBuf::from("tx.sock"),
            rest: given(&["notes", "--help", "-V"]),
        }
    );
}

#[test]
fn send_takes_a_socket_and_a_command_of_text() {
    assert_eq!(
        invocation(&given(&["send", "tx.sock", "type", "a b"])),
        Invocation::Send {
            socket: PathBuf::from("tx.sock"),
            command: vec![String::from("type"), String::from("a b")],
        }
    );
    let unreadable = vec![
        OsString::from("send"),
        OsString::from("tx.sock"),
        OsString::from_vec(vec![0xff]),
    ];
    assert_eq!(invocation(&unreadable), Invocation::Unreadable);
}

#[test]
fn help_and_every_malformed_invocation_are_told_apart() {
    for help in ["--help", "-h", "help"] {
        assert_eq!(invocation(&given(&[help])), Invocation::Help);
    }
    for malformed in [
        &[][..],
        &["serve"][..],
        &["send", "tx.sock"][..],
        &["send"][..],
        &["start", "tx.sock"][..],
        &["help", "serve"][..],
    ] {
        assert_eq!(
            invocation(&given(malformed)),
            Invocation::Usage,
            "{malformed:?}"
        );
    }
    assert_eq!(
        invocation(&[OsString::from_vec(vec![0xff])]),
        Invocation::Usage
    );
    assert!(USAGE.starts_with("usage: tx drive serve <socket> [<plugin> [arguments...]]\n"));
}
