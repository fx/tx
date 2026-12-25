use std::{fs, io::Write, process::Child};

use serde_json::{Value, json};

use crate::{
    support::{Ran, Sandbox, finished},
    web::Web,
    web_events::Events,
    web_origin::{Deaf, Origin, refusal, replied},
};

const SECRET: &str = "Bearer s3cret";

fn started(sandbox: &Sandbox, args: &[&str]) -> Child {
    sandbox.spawn(&[&["web", "credential"], args].concat())
}

pub fn given(mut child: Child, input: &str) -> Child {
    let mut stdin = child.stdin.take().expect("the input");
    drop(stdin.write_all(input.as_bytes()));
    child
}

fn credential(sandbox: &Sandbox, args: &[&str], input: &str) -> Ran {
    finished(given(started(sandbox, args), input))
}

pub fn quiet(ran: &Ran) {
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), "", ""),
        "{ran:?}"
    );
}

fn set(sandbox: &Sandbox, args: &[&str], value: &str) {
    quiet(&credential(sandbox, &[&["set"], args].concat(), value));
}

fn listed(sandbox: &Sandbox) -> String {
    let ran = credential(sandbox, &["list"], "");
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    ran.out
}

fn serving(origins: &[&Origin]) -> Web {
    let (sandbox, _) = Sandbox::with_web();
    let origins: Vec<_> = origins.iter().map(|origin| origin.origin()).collect();
    let notes = json!({"name": "notes", "web": "face.ts", "capabilities": {"fetch": origins}});
    let any = json!({"name": "any", "web": "face.ts", "capabilities": {"fetch": true}});
    sandbox.cloned("tools", &format!("{notes}, {any}"), &[("face.ts", "")]);
    sandbox.approved("tools");
    Web::local(sandbox)
}

fn to(origin: &Origin) -> Value {
    json!({"url": origin.origin()})
}

fn carried(web: &Web, origin: &Origin, header: &str) -> String {
    assert_eq!(web.relayed("notes", &to(origin)).status, 200);
    origin.one().header(header).join(" and ")
}

#[test]
fn a_credential_counts_for_the_next_request() {
    let [one, other] = [(); 2].map(|()| Origin::plain());
    let web = serving(&[&one, &other]);
    let sandbox = &web.sandbox;
    assert_eq!(listed(sandbox), "");
    assert_eq!(carried(&web, &one, "authorization"), "");
    let at = one.origin();
    for (given, value) in [
        ("Bearer one", "Bearer one"),
        ("Bearer two\n", "Bearer two"),
        ("Bearer three\r\n", "Bearer three"),
        ("a ~ key", "a ~ key"),
    ] {
        set(sandbox, &[&at], given);
        assert_eq!(carried(&web, &one, "authorization"), value);
        assert_eq!(listed(sandbox), format!("{at} authorization\n"));
    }
    assert_eq!(carried(&web, &other, "authorization"), "");
    set(sandbox, &[&at, "--header", "X-Key"], "key");
    assert_eq!(listed(sandbox), format!("{at} x-key\n"));
    assert_eq!(carried(&web, &one, "x-key"), "key");
    assert_eq!(carried(&web, &one, "authorization"), "");
    quiet(&credential(sandbox, &["remove", &at], ""));
    assert_eq!(listed(sandbox), "");
    assert_eq!(carried(&web, &one, "x-key"), "");
    let ran = credential(sandbox, &["remove", &at], "");
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(ran.err, format!("tx web: no credential is set for {at}\n"));
}

#[test]
fn credentials_set_at_once_are_both_kept_and_an_origin_may_be_long() {
    let (sandbox, _) = Sandbox::with_web();
    let long = format!("https://{}.example.com", "a".repeat(200));
    let args = [
        ["set", "https://a.example.com"],
        ["set", "https://b.example.com:8443"],
        ["set", &long],
    ];
    let running = args.map(|args| started(&sandbox, &args));
    for child in running.map(|child| given(child, SECRET)) {
        quiet(&finished(child));
    }
    assert_eq!(
        listed(&sandbox),
        format!(
            "https://a.example.com authorization\n{long} authorization\nhttps://b.example.com:8443 authorization\n"
        )
    );
}

#[test]
fn an_origin_is_the_same_however_it_is_spelled() {
    let origin = Origin::at("::1", |_, stream| replied(stream, "200 OK", "", ""));
    let port = origin.port;
    let unused = Origin::plain();
    let web = serving(&[&unused]);
    let sandbox = &web.sandbox;
    set(sandbox, &[&format!("HTTP://[0:0:0::0:0:1]:{port}")], SECRET);
    assert_eq!(
        listed(sandbox),
        format!("http://[::1]:{port} authorization\n")
    );
    for host in ["[::1]", "[0:0:0:0:0:0:0:1]", "[::0001]"] {
        let request = json!({"url": format!("http://{host}:{port}/x")});
        assert_eq!(web.relayed("any", &request).status, 200);
        let asked = origin.one();
        assert_eq!(asked.header("authorization"), [SECRET], "{host}");
        assert_eq!(asked.header("host"), [format!("[::1]:{port}")]);
    }
    quiet(&credential(
        sandbox,
        &["remove", &format!("http://[::0.0.0.1]:{port}")],
        "",
    ));
    for (first, other, same) in [
        (
            "https://API.example.com:443",
            "https://api.example.com",
            "https://api.example.com",
        ),
        (
            "http://a.example:0080",
            "HTTP://A.example",
            "http://a.example",
        ),
        ("http://127.1", "http://0x7f.0.0.1:80", "http://127.0.0.1"),
        ("http://010.1:81", "http://8.0.0.1:81", "http://8.0.0.1:81"),
        (
            "https://[2001:DB8:0:0:1:0:0:1]",
            "https://[2001:db8::1:0:0:1]",
            "https://[2001:db8::1:0:0:1]",
        ),
        (
            "https://[::ffff:1.2.3.4]",
            "https://[::FFFF:102:304]:443",
            "https://[::ffff:102:304]",
        ),
        (
            "https://[1:0:2:3:4:5:6:7]",
            "https://[1::2:3:4:5:6:7]",
            "https://[1:0:2:3:4:5:6:7]",
        ),
        (
            "https://[1:0:0:2:0:0:0:3]",
            "https://[1::2:0:0:0:3]",
            "https://[1:0:0:2::3]",
        ),
        ("https://[::]", "https://[0::0]", "https://[::]"),
        ("https://[1::]", "https://[1:0::0]", "https://[1::]"),
    ] {
        set(sandbox, &[first], SECRET);
        set(sandbox, &[other, "--header", "x-key"], SECRET);
        assert_eq!(listed(sandbox), format!("{same} x-key\n"), "{first}");
        quiet(&credential(sandbox, &["remove", first], ""));
        assert_eq!(listed(sandbox), "", "{first}");
    }
}

#[test]
fn a_credential_takes_the_place_of_a_face_s_own_header() {
    let origin = Origin::plain();
    let web = serving(&[&origin]);
    let request = json!({
        "url": origin.origin(),
        "headers": {"AUTHORIZATION": "own", "X-Key": "own", "x-other": "own"},
    });
    for (header, kept) in [("Authorization", "x-key"), ("x-KEY", "authorization")] {
        set(
            &web.sandbox,
            &[&origin.origin(), "--header", header],
            SECRET,
        );
        assert_eq!(web.relayed("notes", &request).status, 200);
        let asked = origin.one();
        assert_eq!(asked.header(&header.to_lowercase()), [SECRET]);
        assert_eq!(asked.header(kept), ["own"]);
        assert_eq!(asked.header("x-other"), ["own"]);
    }
}

#[test]
fn a_credential_does_not_follow_a_redirect_to_another_origin() {
    let other = Origin::plain();
    let elsewhere = other.origin();
    let origin = Origin::new(move |target, stream| {
        let to = match target {
            "/away" => elsewhere.as_str(),
            "/within" => "/here",
            _ => return replied(stream, "200 OK", "", target),
        };
        replied(stream, "307 Moved", &format!("location: {to}\r\n"), "");
    });
    let web = serving(&[&origin, &other]);
    let sandbox = &web.sandbox;
    let asked = |path: &str| json!({"url": format!("{}{path}", origin.origin())});
    for plugin in ["notes", "any"] {
        set(sandbox, &[&origin.origin()], SECRET);
        set(sandbox, &[&other.origin()], "Bearer other");
        for header in ["authorization", "x-key"] {
            set(sandbox, &[&other.origin(), "--header", header], "other");
            assert_eq!(web.relayed(plugin, &asked("/away")).body, "/");
            assert_eq!(origin.one().header("authorization"), [SECRET]);
            let reached = other.one();
            assert!(reached.header("authorization").is_empty(), "{reached:?}");
            assert!(reached.header("x-key").is_empty(), "{reached:?}");
        }
        set(sandbox, &[&origin.origin(), "--header", "x-key"], SECRET);
        web.refused(plugin, &asked("/away"), 502, &other.origin());
        assert_eq!(origin.one().header("x-key"), [SECRET]);
        let mut narrowed = asked("/away");
        narrowed["origins"] = json!([origin.origin(), other.origin()]);
        web.refused(plugin, &narrowed, 502, &other.origin());
        origin.one();
        narrowed["origins"] = json!([other.origin()]);
        web.refused(plugin, &narrowed, 403, "origins given for this request");
        assert!(origin.taken().is_empty() && other.taken().is_empty());
        assert_eq!(web.relayed(plugin, &asked("/within")).body, "/here");
        let taken = origin.taken();
        assert_eq!(taken.len(), 2);
        for one in taken {
            assert_eq!(one.header("x-key"), [SECRET]);
        }
    }
}

#[test]
fn a_cookie_an_origin_sets_is_left_out() {
    let origin = Origin::new(|target, stream| {
        let cookie = "Set-Cookie: session=secret\r\n";
        let cookies = cookie.repeat(target.len() - 1);
        replied(stream, "200 OK", &format!("{cookies}x-kept: yes\r\n"), "");
    });
    let web = serving(&[&origin]);
    for path in ["/", "/1", "/12"] {
        let request = json!({"url": format!("{}{path}", origin.origin())});
        let reply = web.posted("notes", &request.to_string(), b"");
        assert!(!format!("{reply:?}").to_lowercase().contains("cookie"));
        assert!(!format!("{reply:?}").contains("secret"), "{reply:?}");
        assert_eq!(web.relayed("notes", &request).headers["x-kept"], "yes");
    }
}

#[test]
fn no_output_or_answer_has_a_value() {
    let origin = Origin::plain();
    let gone = Deaf::new();
    let gone_at = gone.origin.as_str();
    let web = serving(&[&origin]);
    let sandbox = &web.sandbox;
    let at = origin.origin();
    let mut said = Vec::new();
    for args in [
        &["set", at.as_str()][..],
        &["set", gone_at],
        &["list"],
        &["set", &at, "s3cret"],
        &["set", "s3cret"],
        &["set", "https://me:s3cret@a.example"],
        &["set", &at, "--header", "Bearer s3cret"],
        &["s3cret"],
    ] {
        said.push(format!("{:?}", credential(sandbox, args, SECRET)));
    }
    let values = sandbox.data().join("tx/storage/standard/web");
    let stored = || -> Vec<_> {
        fs::read_dir(&values)
            .expect("the stored values")
            .map(|entry| entry.expect("an entry").path())
            .collect()
    };
    assert_eq!(stored().len(), 2);
    let request = to(&origin).to_string();
    for (plugin, request) in [
        ("notes", request.clone()),
        ("any", json!({"url": gone_at}).to_string()),
        ("notes", json!({"url": gone_at}).to_string()),
        (
            "notes",
            json!({"url": at, "headers": {"no good": ""}}).to_string(),
        ),
    ] {
        said.push(format!("{:?}", web.posted(plugin, &request, b"")));
    }
    for target in ["/", "/-/check/notes"] {
        said.push(format!("{:?}", web.get(target)));
    }
    said.push(format!("{:?}", web.page("/notes")));
    said.push(Events::open(&web).catalog().to_string());
    assert_eq!(origin.one().header("authorization"), [SECRET]);
    for broken in [
        "s3cret".to_owned(),
        json!("s3cret").to_string(),
        json!({"origin": at, "header": "authorization", "value": ["s3cret"]}).to_string(),
        json!({"origin": "https://a.example", "header": "x", "value": "s3cret"}).to_string(),
    ] {
        for path in stored() {
            fs::write(path, &broken).expect("a value written by hand");
        }
        let ran = credential(sandbox, &["list"], "");
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
        assert!(ran.err.contains("is not a credential"), "{ran:?}");
        said.push(ran.err);
        let reply = web.posted("notes", &request, b"");
        refusal(&reply, 500, "its error output says why");
        said.push(format!("{reply:?}"));
    }
    assert!(origin.taken().is_empty());
    set(sandbox, &[&at], SECRET);
    assert_eq!(carried(&web, &origin, "authorization"), SECRET);
    quiet(&credential(sandbox, &["remove", gone_at], ""));
    let errors = web.stopped();
    assert_eq!(errors.lines().count(), 4, "{errors}");
    said.push(errors);
    for text in said {
        assert!(!text.contains("s3cret"), "{text}");
    }
}

#[test]
fn what_cannot_be_a_credential_is_refused() {
    let (sandbox, _) = Sandbox::with_web();
    let at = "https://a.example";
    let mut refused = vec![
        (vec![], "credential takes set, list or remove"),
        (vec!["add", at], "credential takes set, list or remove"),
        (vec!["list", at], "credential takes set, list or remove"),
        (vec!["set"], "credential set needs an http or https origin"),
        (
            vec!["remove"],
            "credential remove needs an http or https origin",
        ),
        (vec!["remove", at, "more"], "an argument it does not take"),
        (vec!["set", at, "more"], "an argument it does not take"),
        (
            vec!["set", at, "--header", "a", "more"],
            "an argument it does not take",
        ),
        (vec!["set", at, "--header"], "--header needs the name"),
        (vec!["set", at, "--header", ""], "--header needs the name"),
        (
            vec!["set", at, "--header", "a b"],
            "--header needs the name",
        ),
        (vec!["set", at, "--header", "a:"], "--header needs the name"),
        (
            vec!["set", at, "--header", "caf\u{e9}"],
            "--header needs the name",
        ),
    ];
    for header in [
        "host",
        "Host",
        "content-length",
        "Content-LENGTH",
        "transfer-encoding",
        "TRANSFER-encoding",
    ] {
        refused.push((vec!["set", at, "--header", header], "--header cannot be "));
    }
    for origin in [
        "a.example",
        "ftp://a.example",
        "https://",
        "https://a.example/",
        "https://a.example/path",
        "https://me@a.example",
        "https://a.example:0",
        "https://a.example:65536",
        "https://a.example:443x",
        "https://a_b.example",
        "https://a.example.",
        "https://256.1.1.1",
        "https://1.2.3.4.5",
        "https://a.08",
        "https://[1:2]",
        "https://[1::2::3]",
        "https://[1:2:3:4:5:6:7:8:9]",
        "https://[12345::]",
        "https://[::1.2.3.256]",
        "https://[]",
    ] {
        refused.push((vec!["set", origin], "with nothing after the host and port"));
    }
    for (args, said) in refused {
        let ran = credential(&sandbox, &args, SECRET);
        assert_eq!(
            (ran.code, ran.out.as_str()),
            (Some(2), ""),
            "{args:?}: {ran:?}"
        );
        assert!(ran.err.starts_with("tx web: "), "{args:?}: {ran:?}");
        assert!(ran.err.contains(said), "{args:?}: {ran:?}");
        assert!(ran.err.contains("\nusage: tx web "), "{args:?}: {ran:?}");
    }
    for value in [
        "",
        "\n",
        "a\nb",
        "a\n\n",
        "a\rb",
        "a\tb",
        "a\0b",
        "a\u{7f}",
        "caf\u{e9}",
    ] {
        let ran = credential(&sandbox, &["set", at], value);
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{value:?}");
        assert!(ran.err.contains("standard input has to hold"), "{ran:?}");
    }
    assert_eq!(listed(&sandbox), "");
}
