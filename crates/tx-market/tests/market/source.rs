use std::{fs, os::unix::fs::symlink, path::Path};

use tx_market::{
    name::{derive_git_name, derive_local_name, is_name},
    source::{
        Source, classify, classify_requested, credential_free, derive_ssh, expand_shorthand,
        has_git_syntax, is_http, redact, redactions, split_ref,
    },
};

use crate::support::Sandbox;

#[test]
fn names_are_one_safe_component() {
    assert!(is_name("tools"));
    assert!(is_name("a.b_c-9"));
    assert!(!is_name(""));
    assert!(!is_name(".hidden"));
    assert!(!is_name("a/b"));
    assert!(!is_name("tools@2"));
}

#[test]
fn git_names_come_from_the_last_component_without_git() {
    let cases = [
        ("https://github.com/owner/tools.git", Some("tools")),
        ("https://example.com/tools/?query#fragment", Some("tools")),
        ("git@github.com:owner/tools.git", Some("tools")),
        ("ssh://git@host:22/srv/tools", Some("tools")),
        ("file:///srv/repositories/tools.git/", Some("tools")),
        ("relative/tools.git", Some("tools")),
        ("https://example.com", None),
        ("https://example.com/my%20tools.git", None),
        ("git@host:", None),
    ];
    for (source, expected) in cases {
        assert_eq!(derive_git_name(source).as_deref(), expected, "{source}");
    }
}

#[test]
fn local_names_keep_their_suffix() {
    assert_eq!(
        derive_local_name(Path::new("/srv/tools.git")).as_deref(),
        Some("tools.git")
    );
    assert_eq!(derive_local_name(Path::new("/")), None);
    assert_eq!(derive_local_name(Path::new("/srv/bad name")), None);
}

#[test]
fn git_syntax_is_a_scheme_or_scp() {
    assert!(has_git_syntax("https://example.com/x"));
    assert!(has_git_syntax("git+ssh://example.com/x"));
    assert!(has_git_syntax("git@example.com:x"));
    assert!(has_git_syntax("host:x"));
    assert!(!has_git_syntax("owner/repository"));
    assert!(!has_git_syntax("./dir:with-colon"));
    assert!(has_git_syntax("1http://x/y"));
    assert!(has_git_syntax("ht_tp://x/y"));
    assert!(!has_git_syntax("1http/x:y"));
}

#[test]
fn shorthand_expands_to_github_https() {
    assert_eq!(
        expand_shorthand("owner/tools"),
        "https://github.com/owner/tools.git"
    );
    assert_eq!(
        expand_shorthand("owner/tools.git"),
        "https://github.com/owner/tools.git"
    );
    assert_eq!(
        expand_shorthand("owner/tools.GIT"),
        "https://github.com/owner/tools.GIT"
    );
    assert_eq!(expand_shorthand("./owner/tools"), "./owner/tools");
    assert_eq!(expand_shorthand("owner/"), "owner/");
    assert_eq!(expand_shorthand("owner/a/b"), "owner/a/b");
    assert_eq!(expand_shorthand("tools"), "tools");
    assert_eq!(expand_shorthand("_owner/tools"), "_owner/tools");
}

#[test]
fn classification_prefers_a_local_directory() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    fs::create_dir_all(work.join("owner/tools")).expect("a directory shaped like shorthand");
    fs::write(work.join("file"), "").expect("a file");
    let real = fs::canonicalize(work.join("owner/tools")).expect("a real path");
    assert_eq!(classify("owner/tools", &work), Ok(Source::Local(real)));
    assert_eq!(
        classify("other/tools", &work),
        Ok(Source::Git("https://github.com/other/tools.git".to_owned()))
    );
    assert_eq!(
        classify("file:///srv/tools", &work),
        Ok(Source::Git("file:///srv/tools".to_owned()))
    );
    assert!(
        classify("", &work)
            .expect_err("empty")
            .contains("must not be empty")
    );
    assert!(
        classify("file", &work)
            .expect_err("a file")
            .contains("is not a directory")
    );
    symlink(work.join("loop"), work.join("loop")).expect("a symbolic link loop");
    assert!(
        classify("loop", &work)
            .expect_err("a loop")
            .contains("cannot inspect")
    );
    symlink(work.join("nowhere"), work.join("dangling")).expect("a dangling link");
    assert!(
        classify("dangling", &work)
            .expect_err("dangling")
            .contains("cannot inspect")
    );
}

#[test]
fn the_ssh_retry_source_takes_only_host_and_path() {
    let cases = [
        (
            "https://github.com/owner/tools.git",
            Some("git@github.com:owner/tools.git"),
        ),
        (
            "HTTP://user:secret@example.com:8443/a/my%20tools.git?x=1#y",
            Some("git@example.com:a/my tools.git"),
        ),
        ("https://[::1]:8443/tools", Some("git@[::1]:tools")),
        ("https://example.com/%zz", None),
        ("https://example.com/%c3%28", None),
        ("https://example.com/", None),
        ("https:///path", None),
        ("ssh://git@example.com/tools", None),
        ("git@example.com:tools", None),
        ("file:///srv/tools", None),
    ];
    for (source, expected) in cases {
        assert_eq!(derive_ssh(source).as_deref(), expected, "{source}");
    }
    assert!(is_http("https://x/y"));
    assert!(!is_http("owner/tools"));
}

#[test]
fn credentials_are_removed_from_sources_and_messages() {
    assert_eq!(
        credential_free("https://user:secret@example.com/tools.git"),
        "https://example.com/tools.git"
    );
    assert_eq!(
        credential_free("git@example.com:tools.git"),
        "git@example.com:tools.git"
    );
    assert_eq!(
        credential_free("https://example.com/a@b"),
        "https://example.com/a@b"
    );
    assert_eq!(
        redactions("https://user:p@ss@example.com/x"),
        ["user:p@ss@", "user@"]
    );
    assert_eq!(redactions("https://token@example.com/x"), ["token@"]);
    assert_eq!(redactions("https://:token@example.com/x"), [":token@"]);
    assert_eq!(redactions("https://@example.com/x"), Vec::<String>::new());
    assert_eq!(redactions("https://example.com/x"), Vec::<String>::new());
    assert_eq!(
        redact(
            "fatal: 'https://user:pw@example.com/x' and 'https://user@example.com' for git@example.com",
            &redactions("https://user:pw@example.com/x")
        ),
        "fatal: 'https://example.com/x' and 'https://example.com' for git@example.com"
    );
}

#[test]
fn a_ref_is_separated_by_the_last_at_outside_the_authority() {
    let cases = [
        ("fx/cc@1.4.0", ("fx/cc", Some("1.4.0"))),
        ("fx/cc@release/1.4", ("fx/cc", Some("release/1.4"))),
        ("fx/cc", ("fx/cc", None)),
        ("fx/cc@", ("fx/cc", Some(""))),
        (
            "git@host:owner/repository",
            ("git@host:owner/repository", None),
        ),
        (
            "git@host:owner/repository@v2",
            ("git@host:owner/repository", Some("v2")),
        ),
        (
            "https://user@host/owner/repository",
            ("https://user@host/owner/repository", None),
        ),
        (
            "https://user@host/owner/repository@a@b",
            ("https://user@host/owner/repository@a", Some("b")),
        ),
        ("https://user@host", ("https://user@host", None)),
    ];
    for (source, expected) in cases {
        assert_eq!(split_ref(source), expected, "{source}");
    }
}

#[test]
fn a_requested_ref_is_split_only_from_a_git_source() {
    let sandbox = Sandbox::new();
    let work = sandbox.path("work");
    sandbox.directory("work/tools@2", &[("a", "")]);
    sandbox.directory("work/local", &[("a", "")]);
    let real = fs::canonicalize(work.join("tools@2")).expect("a real path");
    assert_eq!(
        classify_requested("tools@2", &work),
        Ok((Source::Local(real), None))
    );
    assert_eq!(
        classify_requested("fx/cc@1.4.0", &work),
        Ok((
            Source::Git("https://github.com/fx/cc.git".to_owned()),
            Some("1.4.0".to_owned())
        ))
    );
    assert_eq!(
        classify_requested("fx/cc", &work),
        Ok((Source::Git("https://github.com/fx/cc.git".to_owned()), None))
    );
    assert_eq!(
        classify_requested("local@v1", &work),
        Err("the local source local cannot carry a version: a local marketplace is a live reference, so there is no version to pin it to".to_owned())
    );
    assert_eq!(
        classify_requested("https://user:secret@host/o/r@", &work),
        Err("the version suffix of https://host/o/r@ is empty; name a tag, a branch or a commit after the @".to_owned())
    );
    assert!(classify_requested("@v1", &work).is_err());
}
