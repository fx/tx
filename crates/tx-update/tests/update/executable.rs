use std::{io, net::TcpListener, path::PathBuf};

use tx_market::git::Environment;
use tx_update::{Build, RELEASES, RELEASES_OVERRIDE, Releases, locate, platform, releases};

use crate::support::{RUNNING, Sandbox, Server, Setup, response};

#[test]
fn the_platform_names_follow_the_release_assets() {
    assert_eq!(platform("linux", "x86_64"), "linux-x64");
    assert_eq!(platform("linux", "aarch64"), "linux-arm64");
    assert_eq!(platform("macos", "riscv64"), "macos-riscv64");
}

#[test]
fn only_a_development_build_reads_the_release_override() {
    let mut build = Build {
        version: RUNNING.to_owned(),
        release: false,
        platform: "linux-x64".to_owned(),
    };
    let built_in = Releases {
        url: RELEASES.to_owned(),
        authenticated: true,
        loopback: false,
    };
    let overridden = Environment::default().with(RELEASES_OVERRIDE, "http://127.0.0.1:1/x");
    assert_eq!(
        releases(&build, &overridden),
        Releases {
            url: "http://127.0.0.1:1/x".to_owned(),
            authenticated: false,
            loopback: true,
        }
    );
    assert_eq!(
        releases(&build, &Environment::default().with(RELEASES_OVERRIDE, "")),
        built_in
    );
    assert_eq!(releases(&build, &Environment::default()), built_in);
    build.release = true;
    assert_eq!(releases(&build, &overridden), built_in);
    assert_eq!(
        RELEASES,
        "https://api.github.com/repos/fx/tx/releases/latest"
    );
}

fn lookup(sandbox: &Sandbox, server: &Server, url: &str, loopback: bool) -> String {
    let mut setup = Setup::new(sandbox, server);
    setup.releases = Releases {
        url: url.to_owned(),
        authenticated: false,
        loopback,
    };
    let outcome = setup.run(&["--dry-run"]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    outcome
        .err
        .strip_prefix("tx: cannot gather the tx executable: ")
        .expect("a gather failure")
        .trim_end()
        .to_owned()
}

#[test]
fn plain_http_is_refused_unless_a_development_override_names_a_loopback_host() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    let latest = server.url("/releases/latest");
    assert_eq!(
        lookup(&sandbox, &server, &latest, false),
        format!("refused {latest}: tx retrieves releases over HTTPS only")
    );
    for refused in [
        "http://example.invalid/releases/latest",
        "ftp://127.0.0.1/releases/latest",
        "not a url",
    ] {
        assert_eq!(
            lookup(&sandbox, &server, refused, true),
            format!("refused {refused}: tx retrieves releases over HTTPS only")
        );
    }
    assert_eq!(server.requests().len(), 0);
    let port = latest
        .rsplit_once(':')
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(port, _)| port)
        .expect("a port");
    for unreachable in [
        format!("https://127.0.0.1:{port}/releases/latest"),
        format!("http://[::1]:{port}/releases/latest"),
    ] {
        assert!(
            lookup(&sandbox, &server, &unreachable, true)
                .starts_with(&format!("cannot reach {unreachable}")),
            "{unreachable}"
        );
    }
}

#[test]
fn a_redirect_is_followed_only_to_a_permitted_address() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server.route(
        "/moved",
        response("302 Found", &["location: /releases/latest"], b""),
    );
    let mut setup = Setup::new(&sandbox, &server);
    setup.releases.url = server.url("/moved");
    let followed = setup.run(&["tx", "--dry-run"]);
    assert_eq!(
        (followed.code, followed.out.as_str()),
        (0, "tx 3.2.0 (nothing available)\n")
    );
    server.route(
        "/away",
        response(
            "302 Found",
            &["location: http://192.0.2.1/releases/latest"],
            b"",
        ),
    );
    server.route("/loop", response("302 Found", &["location: /loop"], b""));
    for path in ["/away", "/loop"] {
        let url = server.url(path);
        assert!(
            lookup(&sandbox, &server, &url, true).starts_with(&format!("cannot reach {url}")),
            "{path}"
        );
    }
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|request| request.starts_with("GET /loop "))
            .count(),
        10
    );
}

#[test]
fn a_development_build_reports_a_newer_release_and_is_never_replaced() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release("v3.3.0", &["SHA256SUMS", "tx-linux-x64"]);
    let outcome = sandbox.update(&server, &[]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        "tx 3.2.0 (nothing available)\n  tx 3.3.0 is published; this development build is never replaced\ntx: nothing applied\n  this is a development build, which tx update never replaces\n"
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn an_unpublished_platform_is_reported_and_not_attempted() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release("v3.3.0", &[]);
    let mut setup = Setup::new(&sandbox, &server);
    setup.build.release = true;
    setup.build.platform = "linux-riscv64".to_owned();
    let outcome = setup.run(&[]);
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert_eq!(
        outcome.out,
        "tx 3.2.0 (nothing available)\n  tx 3.3.0 is published, but not for linux-riscv64; it is published for linux-x64, linux-arm64\ntx: nothing applied\n  no executable is published for linux-riscv64; executables are published for linux-x64, linux-arm64\n"
    );
}

#[test]
fn an_older_release_is_never_a_downgrade_and_an_unlocated_executable_fails() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release("3.1.9", &[]);
    let mut setup = Setup::new(&sandbox, &server);
    setup.build.release = true;
    let older = setup.run(&["--dry-run"]);
    assert_eq!(older.out, "tx 3.2.0 (nothing available)\n");
    server.release("v3.3.0", &[]);
    setup.location = Err("no such file".to_owned());
    let outcome = setup.run(&[]);
    assert_eq!(outcome.code, 1, "{outcome:?}");
    assert_eq!(
        outcome.err,
        "tx: tx: cannot locate the running executable: no such file\n"
    );
}

#[test]
fn the_lookup_sends_a_token_only_from_the_two_variables() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    let mut setup = Setup::new(&sandbox, &server);
    setup.releases.authenticated = true;
    let authorization = |server: &Server| {
        server
            .requests()
            .last()
            .expect("a request")
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("authorization: ")
                    .map(str::to_owned)
            })
    };
    setup.environment = setup
        .environment
        .clone()
        .with("NPM_TOKEN", "unrelated")
        .with("GH_TOKEN", "")
        .with("GITHUB_TOKEN", "second");
    setup.run(&["tx", "--dry-run"]);
    assert_eq!(authorization(&server).as_deref(), Some("bearer second"));
    setup.environment = setup.environment.clone().with("GH_TOKEN", "first");
    setup.run(&["tx", "--dry-run"]);
    assert_eq!(authorization(&server).as_deref(), Some("bearer first"));
    let mut overridden = Setup::new(&sandbox, &server);
    overridden.environment = setup.environment.clone();
    overridden.run(&["tx", "--dry-run"]);
    assert_eq!(authorization(&server), None);
    let mut plain = Setup::new(&sandbox, &server);
    plain.releases.authenticated = true;
    plain.run(&["tx", "--dry-run"]);
    assert_eq!(authorization(&server), None);
    let request = server
        .requests()
        .last()
        .expect("a request")
        .to_ascii_lowercase();
    assert!(
        request.contains("accept: application/vnd.github+json"),
        "{request}"
    );
    assert!(request.contains("user-agent: tx/3.2.0"), "{request}");
}

#[test]
fn a_lookup_that_fails_is_a_gather_failure() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    let latest = server.url("/releases/latest");
    for (body, expected) in [
        (
            response("200 OK", &[], b"{\"tag_name\": \"latest\"}"),
            format!("{latest} did not describe a release with a semantic version"),
        ),
        (
            response("200 OK", &[], b"{\"tag_name\": \"v4.0.0\"}"),
            format!("{latest} did not describe a release with a semantic version"),
        ),
        (
            response(
                "200 OK",
                &[],
                b"{\"tag_name\": \"v4.0.0\", \"assets\": \"none\"}",
            ),
            format!("{latest} did not describe a release with a semantic version"),
        ),
        (
            response("200 OK", &[], b"not json"),
            format!("{latest} did not describe a release with a semantic version"),
        ),
        (
            b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\nconnection: close\r\n\r\nshort".to_vec(),
            format!("cannot download {latest}: "),
        ),
    ] {
        server.route("/releases/latest", body);
        let outcome = sandbox.update(&server, &["--dry-run"]);
        assert_eq!(outcome.code, 1, "{outcome:?}");
        assert!(
            outcome
                .err
                .starts_with(&format!("tx: cannot gather the tx executable: {expected}")),
            "{outcome:?}"
        );
    }
    let closed = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let gone = format!(
        "http://{}/releases/latest",
        closed.local_addr().expect("an address")
    );
    drop(closed);
    let mut setup = Setup::new(&sandbox, &server);
    setup.releases.url = gone.clone();
    let unreachable = setup.run(&["--dry-run"]);
    assert!(
        unreachable.err.starts_with(&format!(
            "tx: cannot gather the tx executable: cannot reach {gone}: "
        )),
        "{unreachable:?}"
    );
}

#[test]
fn the_running_executable_is_located_or_described() {
    assert_eq!(
        locate(Ok(PathBuf::from("/opt/tx"))),
        Ok(PathBuf::from("/opt/tx"))
    );
    assert_eq!(
        locate(Err(io::Error::other("no such executable"))),
        Err("no such executable".to_owned())
    );
}

#[test]
fn the_authenticated_lookup_follows_no_redirect() {
    let sandbox = Sandbox::new();
    let server = Server::start();
    server.release(&format!("v{RUNNING}"), &[]);
    server.route(
        "/moved",
        response("302 Found", &["location: /releases/latest"], b""),
    );
    let mut setup = Setup::new(&sandbox, &server);
    setup.releases.url = server.url("/moved");
    setup.releases.authenticated = true;
    setup.environment = setup.environment.clone().with("GH_TOKEN", "secret");
    let outcome = setup.run(&["--dry-run"]);
    assert_eq!(
        (outcome.code, outcome.err.as_str()),
        (
            1,
            format!(
                "tx: cannot gather the tx executable: {} answered 302 Found\n",
                server.url("/moved")
            )
            .as_str()
        )
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert!(requests[0].starts_with("GET /moved "), "{requests:?}");
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer secret"),
        "{requests:?}"
    );
}
