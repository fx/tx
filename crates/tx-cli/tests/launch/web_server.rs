use std::{fs, net::TcpListener};

use crate::{
    support::{Sandbox, plugin},
    web::{CLOSED, Reply, Web, vendored},
};

const NOTES: &str = r#"{"name": "notes", "description": "Notes & <lists>", "web": "face.ts"}"#;

fn with_notes() -> Sandbox {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned("tools", NOTES, &[("face.ts", "")]);
    sandbox
}

#[test]
fn the_command_reports_what_it_cannot_use() {
    let (sandbox, _) = Sandbox::with_web();
    let usage = "usage: tx web [--listen <ip:port>] [--host <name>]...\n       tx web credential set <origin> [--header <name>]\n       tx web credential list\n       tx web credential remove <origin>\n       tx web hook set\n       tx web hook remove\n       tx web types [<plugin>]\n";
    for (args, said) in [
        (&["--bogus"][..], "unknown argument --bogus\n"),
        (&["notes"], "unknown argument notes\n"),
        (&["--listen"], "--listen needs a value\n"),
        (&["--host"], "--host needs a value\n"),
        (
            &["--listen", "127.0.0.1:0", "--listen", "127.0.0.1:0"],
            "--listen is given twice\n",
        ),
        (&["--host", "http://a.example"], "not http://a.example\n"),
        (&["--host", "a.example:80"], "not a.example:80\n"),
        (&["--host", "a.example/b"], "not a.example/b\n"),
        (&["--host", "a.example."], "not a.example.\n"),
        (&["--host", ""], "not \n"),
    ] {
        let ran = sandbox.run(&[&["web"], args].concat());
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        assert!(ran.err.starts_with("tx web: "), "{ran:?}");
        assert!(ran.err.ends_with(&format!("{said}{usage}")), "{ran:?}");
    }
    for address in ["localhost:80", "127.0.0.1", "127.0.0.1:99999"] {
        let ran = sandbox.run(&["web", "--listen", address]);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        assert!(ran.err.contains("an IP address and a port"), "{ran:?}");
    }
    let taken = TcpListener::bind("127.0.0.1:0").expect("a port");
    let taken = taken.local_addr().expect("its address").to_string();
    for address in [taken.as_str(), "192.0.2.1:80"] {
        let ran = sandbox.run(&["web", "--listen", address]);
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
        let said = format!("{address} cannot be used: ");
        assert!(ran.err.contains(&said), "{ran:?}");
    }
}

#[test]
fn the_default_address_is_a_loopback_one() {
    let sandbox = Sandbox::new();
    let options = fs::read_to_string(vendored().join("options.ts")).expect("the source");
    let said = "import { parsed } from \"./options.ts\";\n\ntx.command(({ args, out }) => {\n  out(JSON.stringify(parsed(args)));\n});\n";
    sandbox.marketplace(
        "tools",
        &plugin("options", "said.ts"),
        &[("said.ts", said), ("options.ts", &options)],
    );
    let ran = sandbox.run(&["options"]);
    assert_eq!(
        ran.out, r#"{"address":"127.0.0.1:7350","hosts":[]}"#,
        "{ran:?}"
    );
}

#[test]
fn only_an_address_localhost_and_the_given_names_are_answered() {
    let web = Web::start(
        with_notes(),
        &[
            "--listen",
            "[::1]:0",
            "--host",
            "Faces.example",
            "--host",
            "b",
        ],
    );
    assert!(web.address.starts_with("[::1]:"), "{}", web.address);
    let asked = |host: &str| web.face(&format!("GET /notes HTTP/1.1\r\nHost: {host}"));
    for name in [
        "127.0.0.1",
        "203.0.113.255",
        "[::1]",
        "[2001:DB8::1]",
        "localhost",
        "LOCALHOST",
        "faces.EXAMPLE",
        "b",
    ] {
        for host in [name.to_owned(), format!("{name}:7350")] {
            assert_eq!(asked(&host).status, 200, "{host}");
        }
    }
    let misdirected = |reply: &Reply| {
        assert_eq!(reply.status, 421, "{reply:?}");
        assert!(reply.text().contains("--host <name>"), "{reply:?}");
        assert!(!reply.text().contains("notes"), "{reply:?}");
    };
    for host in [
        "attacker.example:7350",
        "localhost.",
        "faces.example.",
        "a.faces.example",
        "1.2.3.4.example",
        "999.1.1.1",
        "1.2.3",
        "",
    ] {
        misdirected(&asked(host));
    }
    misdirected(&web.raw("GET /notes HTTP/1.0"));
    misdirected(&web.raw("GET http://attacker.example/notes HTTP/1.1\r\nHost: localhost"));
    misdirected(&web.raw("POST /notes HTTP/1.1\r\nHost: attacker.example"));
}

#[test]
fn only_get_and_head_are_answered() {
    let web = Web::local(with_notes());
    for asked in [
        "POST /notes",
        "PUT /",
        "DELETE /-/m/tools/live/face.ts",
        "OPTIONS /notes",
        "OPTIONS *",
        "get /notes",
    ] {
        let reply = web.raw(&format!("{asked} HTTP/1.1\r\nHost: localhost"));
        assert_eq!(reply.status, 405, "{asked}");
        assert_eq!(reply.header("allow"), Some("GET, HEAD"), "{asked}");
    }
    for encoding in ["identity", "gzip"] {
        for target in ["/notes", "/", "/gone"] {
            let [got, headed] = ["GET", "HEAD"].map(|method| {
                let asked = if target == "/notes" { Web::face } else { Web::raw };
                asked(&web, &format!(
                    "{method} {target} HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {encoding}"
                ))
            });
            assert_eq!(headed.status, got.status);
            assert!(headed.body.is_empty(), "{headed:?}");
            let kept = |reply: &Reply| -> Vec<_> {
                let named = |(name, _): &(String, String)| {
                    !["date", "transfer-encoding"].contains(&name.as_str())
                };
                let mut kept: Vec<_> = reply
                    .headers
                    .iter()
                    .filter(|&h| named(h))
                    .cloned()
                    .collect();
                kept.sort();
                kept
            };
            assert_eq!(kept(&headed), kept(&got));
            let encoded = (encoding == "gzip").then_some("gzip");
            assert_eq!(got.header("content-encoding"), encoded);
        }
    }
}

#[test]
fn a_face_has_a_document_whatever_its_arguments() {
    let (sandbox, _) = Sandbox::with_web();
    let images = r#"{"name": "charts", "web": "face.ts", "uses": {"tiles": "^1.0.0"}, "capabilities": {"images": ["https://a.example", "https://[2001:db8::1]:8443", "https://b.example:8443"]}},
        {"name": "tiles", "entry": "face.ts", "provides": {"version": "1.0.0"}, "uses": {"any": "^1.0.0"}, "capabilities": {"images": ["https://c.example", "https://a.example"]}},
        {"name": "any", "web": "face.ts", "provides": {"version": "1.0.0"}, "capabilities": {"images": true}}"#;
    sandbox.cloned("tools", &format!("{NOTES}, {images}"), &[("face.ts", "")]);
    sandbox.approved("tools");
    let web = Web::local(sandbox);
    let policy = |reply: &Reply, images: &str| {
        let hash = reply.map_hash();
        format!(
            "default-src 'none'; script-src 'self' 'sha256-{hash}'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:{images}; font-src 'self' data:; media-src 'self' blob:; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
        )
    };
    for target in [
        "/notes",
        "/notes/",
        "/notes//",
        "/notes/tag/a%2Fb/",
        "/notes/caf\u{e9}",
        "/notes?q=%zz",
        "/%6Eotes",
    ] {
        let reply = web.page(target);
        assert_eq!(reply.status, 200, "{target}");
        assert!(reply.text().contains("<title>notes</title>"), "{reply:?}");
        assert_eq!(reply.header("cache-control"), Some("no-store"));
        assert_eq!(
            reply.header("content-type"),
            Some("text/html; charset=utf-8")
        );
        let given = reply.header("content-security-policy");
        assert_eq!(given, Some(policy(&reply, "").as_str()), "{target}");
    }
    let given = web.page("/charts");
    assert_eq!(
        given.header("content-security-policy"),
        Some(
            policy(
                &given,
                " https: https://c.example https://a.example https://b.example:8443"
            )
            .as_str()
        )
    );
    for target in ["/notes/%zz", "/notes/%ff", "/%zz", "/-/m/tools/live/%zz.ts"] {
        assert_eq!(web.get(target).status, 400, "{target}");
    }
    for target in ["/-", "/-/", "/-/nothing", "/-/m/tools/live", "/-notes"] {
        assert_eq!(web.get(target).status, 404, "{target}");
    }
}

#[test]
fn the_start_leads_to_the_first_face_that_claims_it_or_lists_the_faces() {
    let web = Web::local(with_notes());
    let reply = web.get("/");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert!(
        reply
            .text()
            .contains("<li><a href=\"/notes\">notes</a> Notes &#38; &#60;lists&#62;</li>"),
        "{reply:?}"
    );
    assert!(!reply.text().contains("/web"), "{reply:?}");
    let claim = |name: &str| format!(r#"{{"name": "{name}", "web": "face.ts", "home": true}}"#);
    let claims = format!(
        r#"{{"name": "screen", "entry": "face.ts", "home": true}}, {}, {}"#,
        claim("second"),
        claim("third")
    );
    for (marketplace, claims, to) in [
        ("later", claim("only"), "/only"),
        ("earlier", claims, "/second"),
    ] {
        web.sandbox.cloned(marketplace, &claims, &[("face.ts", "")]);
        let reply = web.until("/", |reply| reply.header("location") == Some(to));
        let policy = reply.header("content-security-policy");
        assert_eq!(policy, Some(CLOSED));
        assert_eq!(reply.status, 302);
        assert_eq!(reply.header("cache-control"), Some("no-store"));
    }
    let whole = format!("GET http://{}?q HTTP/1.1\r\nHost: x", web.address);
    assert_eq!(web.raw(&whole).header("location"), Some("/second"));
    assert_eq!(web.get("//attacker.example/x").status, 404);
}

#[test]
fn nothing_to_list_is_said() {
    let (sandbox, _) = Sandbox::with_web();
    let reply = Web::local(sandbox).get("/");
    assert_eq!(reply.status, 200);
    assert!(
        reply.text().contains("No installed plugin has a face."),
        "{reply:?}"
    );
}

#[test]
fn a_failure_to_answer_is_told_apart_and_does_not_last() {
    let web = Web::local(with_notes());
    let installed = web.sandbox.data().join("tx/marketplaces");
    let aside = web.sandbox.path("aside");
    fs::rename(&installed, &aside).expect("the marketplaces are put aside");
    fs::write(&installed, "").expect("a file in their place");
    let reply = web.until("/notes", |reply| reply.status == 500);
    assert!(reply.text().contains("its error output"), "{reply:?}");
    assert_eq!(web.get("/notes").status, 500);
    fs::remove_file(&installed).expect("the file is removed");
    fs::rename(&aside, &installed).expect("the marketplaces are back");
    assert_eq!(web.page("/notes").status, 200);
    let said = web.stopped();
    assert!(said.starts_with("tx web: tx.marketplaces.list"), "{said}");
}

#[test]
fn headers_a_manifest_makes_too_long_are_not_sent() {
    let (sandbox, _) = Sandbox::with_web();
    let origins: Vec<_> = (0..4000)
        .map(|index| format!(r#""https://pictures-{index}.example""#))
        .collect();
    let plugins = format!(
        r#"{{"name": "album", "web": "face.ts", "uses": {{"tiles": "^1.0.0"}}}},
           {{"name": "tiles", "web": "face.ts", "provides": {{"version": "1.0.0"}}, "capabilities": {{"images": [{}]}}}},
           {{"name": "{}", "web": "face.ts", "home": true}}"#,
        origins.join(", "),
        "n".repeat(70_000)
    );
    sandbox.cloned("tools", &plugins, &[("face.ts", "")]);
    sandbox.approved("tools");
    let sole = format!(
        r#"{{"name": "sole", "web": "face.ts", "capabilities": {{"images": [{}]}}}}"#,
        origins.join(", ")
    );
    let commit = sandbox.cloned("pictures", &sole, &[("face.ts", "")]);
    sandbox.approved("pictures");
    let web = Web::local(sandbox);
    assert_eq!(web.get("/sole").status, 500);
    let file = format!("/-/m/pictures/{commit}/face.ts");
    assert_eq!(web.get(&file).status, 404);
    let reply = web.get("/album");
    assert_eq!(reply.status, 500);
    let said = "album and the plugins it uses declare too many image origins";
    assert!(reply.text().contains(said), "{reply:?}");
    assert_eq!(web.get("/").status, 500);
    let said = web.stopped();
    assert_eq!(
        said,
        "tx web: the headers of an answer are too long to send\n"
    );
}
