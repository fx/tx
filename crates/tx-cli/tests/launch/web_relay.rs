use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    support::{PATIENCE, Sandbox, finished},
    web::{Reply, Web},
    web_origin::{Deaf, Origin, Relayed, refusal, replied},
};

const LARGEST: usize = 8 * 1024 * 1024;
const LONGEST: usize = 32 * 1024;
const UNDECLARED: &str = "is not an origin the plugin declared";
const UNGIVEN: &str = "is not one of the origins given for this request";

fn face(name: &str, uses: &[&str], fetch: &Value) -> Value {
    let uses: serde_json::Map<_, _> = uses
        .iter()
        .map(|used| ((*used).to_owned(), json!("^1.0.0")))
        .collect();
    let mut plugin = json!({
        "name": name,
        "web": "face.ts",
        "provides": {"version": "1.0.0"},
    });
    if !uses.is_empty() {
        plugin["uses"] = Value::from(uses);
    }
    if !fetch.is_null() {
        plugin["capabilities"] = json!({"fetch": fetch});
    }
    plugin
}

fn offered(sandbox: &Sandbox, marketplace: &str, plugins: &[Value]) {
    let plugins: Vec<_> = plugins.iter().map(Value::to_string).collect();
    sandbox.cloned(marketplace, &plugins.join(", "), &[("face.ts", "")]);
}

fn serving(plugins: &[Value]) -> Web {
    let (sandbox, _) = Sandbox::with_web();
    offered(&sandbox, "tools", plugins);
    sandbox.approved("tools");
    Web::local(sandbox)
}

fn notes(origin: &Origin) -> Web {
    serving(&[face("notes", &[], &json!([origin.origin()]))])
}

fn to(origin: &Origin) -> Value {
    json!({"url": origin.origin()})
}

#[test]
fn a_face_reaches_the_origins_of_its_plugin_and_of_the_providers_it_uses() {
    let own = Origin::new(|_, stream| {
        replied(
            stream,
            "418 Teapot",
            "x-kind: caf\u{e9}\r\nx-many: a\r\nx-many: b\r\n",
            "short and stout",
        );
    });
    let [near, far, other] = [(); 3].map(|()| Origin::plain());
    let web = serving(&[
        face("notes", &["near"], &json!([own.origin()])),
        face("near", &["far"], &json!([near.origin()])),
        face("far", &[], &json!([far.origin()])),
        face("alone", &[], &Value::Null),
        face("any", &[], &json!(true)),
        face("behind", &["any"], &Value::Null),
    ]);
    let request = json!({
        "url": format!("{}/a%20b?q=1#part", own.origin().to_uppercase()),
        "method": "PUT",
        "headers": {"X-Asked": "yes", "authorization": "from the face"},
    });
    let reply = web.posted("notes", &request.to_string(), b"\x00\xffbody");
    let answer = Relayed::from(&reply);
    assert_eq!(
        (answer.status, answer.body.as_str()),
        (418, "short and stout")
    );
    assert_eq!(answer.headers["x-kind"], "caf\u{e9}");
    assert_eq!(answer.headers["x-many"], "a, b");
    let asked = own.one();
    assert_eq!(asked.line, "PUT /a%20b?q=1 HTTP/1.1");
    assert_eq!(asked.header("x-asked"), ["yes"]);
    assert_eq!(asked.header("authorization"), ["from the face"]);
    assert_eq!(asked.body, b"\x00\xffbody");
    for origin in [&near, &far] {
        assert_eq!(web.relayed("notes", &to(origin)).body, "/");
        assert_eq!(origin.one().line, "GET / HTTP/1.1");
    }
    web.refused(
        "notes",
        &to(&other),
        403,
        &format!("tx.fetch is refused: {} {UNDECLARED}\n", other.origin()),
    );
    web.refused("near", &to(&own), 403, UNDECLARED);
    web.refused(
        "alone",
        &to(&own),
        403,
        "tx.fetch is refused: the plugin has not declared the fetch capability, or it was not approved\n",
    );
    web.refused("alone", &json!({"url": "/x"}), 403, "has not declared");
    assert!(own.taken().is_empty() && other.taken().is_empty());
    for plugin in ["any", "behind"] {
        assert_eq!(web.relayed(plugin, &to(&other)).body, "/");
    }
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_redirect_is_followed_within_the_reach_alone() {
    let [inside, outside] = [(); 2].map(|()| Origin::plain());
    let to_inside = Origin::moving(&format!("{}/in", inside.origin()));
    let to_outside = Origin::moving(&format!("{}/out", outside.origin()));
    let web = serving(&[
        face(
            "notes",
            &["near"],
            &json!([to_inside.origin(), to_outside.origin()]),
        ),
        face("near", &[], &json!([inside.origin()])),
        face("any", &[], &json!(true)),
    ]);
    assert_eq!(web.relayed("notes", &to(&to_inside)).body, "/in");
    web.refused("notes", &to(&to_outside), 502, &outside.origin());
    assert!(outside.taken().is_empty());
    assert_eq!(web.relayed("any", &to(&to_outside)).body, "/out");
}

#[test]
fn a_request_another_site_could_make_is_not_sent_on() {
    let origin = Origin::plain();
    let web = notes(&origin);
    let host = format!("Host: {}", web.address);
    let reply = web.raw(&format!("POST /-/fetch/notes HTTP/1.1\r\n{host}"));
    refusal(&reply, 403, "without tx-request");
    let preflight = web.raw(&format!(
        "OPTIONS /-/fetch/notes HTTP/1.1\r\n{host}\r\nOrigin: http://attacker.example\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: tx-request"
    ));
    refusal(&preflight, 405, "answers only POST");
    assert_eq!(preflight.header("allow"), Some("POST"));
    let request = to(&origin).to_string();
    for method in ["GET", "HEAD", "PUT"] {
        let head = format!("{method} /-/fetch/notes HTTP/1.1\r\n{host}\r\ntx-request: {request}");
        let reply = web.raw(&head);
        assert_eq!((reply.status, reply.header("allow")), (405, Some("POST")));
    }
    let head =
        format!("POST /-/fetch/notes HTTP/1.1\r\nHost: attacker.example\r\ntx-request: {request}");
    assert_eq!(web.raw(&head).status, 421);
    for target in ["/-/fetch", "/-/fetch/notes/more"] {
        assert_eq!(web.get(target).status, 404, "{target}");
    }
    assert!(origin.taken().is_empty());
}

#[test]
fn a_face_that_is_not_served_reaches_nothing() {
    let origin = Origin::plain();
    let (sandbox, _) = Sandbox::with_web();
    let fetch = json!([origin.origin()]);
    let screen = json!({"name": "screen", "entry": "face.ts", "capabilities": {"fetch": fetch}});
    offered(
        &sandbox,
        "tools",
        &[
            face("notes", &[], &fetch),
            face("needy", &["kept"], &fetch),
            face("leaning", &["lost"], &fetch),
            screen,
        ],
    );
    offered(&sandbox, "vault", &[face("kept", &[], &fetch)]);
    offered(&sandbox, "broken", &[face("lost", &[], &fetch)]);
    for marketplace in ["tools", "vault", "broken"] {
        sandbox.approved(marketplace);
    }
    let web = Web::local(sandbox);
    let request = to(&origin).to_string();
    let until = |plugin: &str, status: u16| -> Reply {
        let started = Instant::now();
        loop {
            let reply = web.posted(plugin, &request, b"");
            if reply.status == status {
                return reply;
            }
            assert!(started.elapsed() < PATIENCE, "{plugin}: {reply:?}");
            thread::sleep(Duration::from_millis(50));
        }
    };
    for plugin in ["notes", "needy", "leaning", "kept", "lost"] {
        assert_eq!(web.page(&format!("/{plugin}")).status, 200);
        assert_eq!(web.posted(plugin, &request, b"").status, 200);
    }
    for plugin in ["screen", "web", "nothing"] {
        let said = format!("No plugin named {plugin} has a face.");
        web.refused(plugin, &to(&origin), 404, &said);
    }
    let data = web.sandbox.data();
    let config = data.join("tx/marketplaces/broken/.tx/config.json");
    let ahead = fs::read_to_string(&config).expect("the manifest");
    let ahead = ahead.replacen('{', r#"{"tx": "^99.0.0", "#, 1);
    fs::write(config, ahead).expect("a marketplace for a later tx");
    refusal(&until("lost", 503), 503, "has a problem");
    refusal(
        &until("leaning", 403),
        403,
        "leaning cannot run: it uses lost ^1.0.0, but plugin lost is refused: ",
    );
    fs::remove_file(data.join("tx/approvals/vault.json")).expect("one approval is withdrawn");
    refusal(&until("kept", 403), 403, "kept is withheld");
    refusal(
        &until("needy", 403),
        403,
        "needy cannot run: it uses kept ^1.0.0, but plugin kept of marketplace vault is withheld until approved; ",
    );
    assert_eq!(web.posted("notes", &request, b"").status, 200);
    fs::remove_file(data.join("tx/approvals/tools.json")).expect("the other is withdrawn");
    refusal(&until("notes", 403), 403, "notes is withheld");
    origin.taken();
    for plugin in ["notes", "needy", "leaning", "kept", "lost"] {
        assert_ne!(web.posted(plugin, &request, b"").status, 200);
    }
    assert!(origin.taken().is_empty());
}

#[test]
fn an_origin_that_fails_is_told_apart_from_the_relay() {
    let failing = Origin::new(|_, stream| replied(stream, "500 Broken", "", "broken"));
    let gone = Deaf::new();
    let cut = Origin::new(|_, stream| drop(stream));
    let web = serving(&[face(
        "notes",
        &[],
        &json!([failing.origin(), cut.origin(), gone.origin]),
    )]);
    let answer = web.relayed("notes", &to(&failing));
    assert_eq!((answer.status, answer.body.as_str()), (500, "broken"));
    web.refused(
        "notes",
        &json!({"url": gone.origin}),
        502,
        "tx.fetch failed",
    );
    web.refused("notes", &to(&cut), 502, "tx.fetch failed");
    assert_eq!(web.stopped(), "");
}

struct Silent {
    origin: Origin,
    arrived: mpsc::Receiver<()>,
    resume: mpsc::Sender<()>,
    closed: mpsc::Receiver<()>,
}

fn silent(before: &'static str, after: &'static str) -> Silent {
    let (begun, arrived) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    let (over, closed) = mpsc::channel();
    let resumed = Mutex::new(resumed);
    let origin = Origin::new(move |target, mut stream| {
        if target == "/moved" {
            return replied(stream, "302 Moved", "location: /slow\r\n", "");
        }
        stream.write_all(before.as_bytes()).expect("a start");
        begun.send(()).expect("the test waits");
        let resumed = resumed.lock().expect("one request at a time");
        resumed.recv_timeout(PATIENCE).expect("the test goes on");
        drop(stream.write_all(after.as_bytes()));
        stream.set_read_timeout(Some(PATIENCE)).expect("a bound");
        let read = stream.read(&mut [0]);
        let ended = match read {
            Ok(count) => count == 0,
            Err(error) => error.kind() == std::io::ErrorKind::ConnectionReset,
        };
        assert!(ended, "the connection stays open");
        over.send(()).expect("the test waits");
    });
    Silent {
        origin,
        arrived,
        resume,
        closed,
    }
}

const BEGUN: &str = "HTTP/1.1 200 OK\r\n\r\nfirst";

#[test]
fn a_page_that_goes_away_closes_the_connection_to_a_silent_origin() {
    for path in ["/slow", "/moved"] {
        for (before, after) in [("", BEGUN), (BEGUN, "")] {
            let silent = silent(before, after);
            let web = notes(&silent.origin);
            let request = json!({"url": format!("{}{path}", silent.origin.origin())});
            let mut page = web.holding("notes", &request.to_string(), b"");
            silent.arrived.recv_timeout(PATIENCE).expect("a request");
            if !before.is_empty() {
                let mut read = Vec::new();
                while !String::from_utf8_lossy(&read).contains("first") {
                    let mut byte = [0];
                    page.read_exact(&mut byte).expect("the start as it arrives");
                    read.push(byte[0]);
                }
            }
            page.shutdown(Shutdown::Both).expect("the page goes away");
            drop(page);
            silent.resume.send(()).expect("the origin waits");
            silent
                .closed
                .recv_timeout(PATIENCE)
                .expect("the connection to the origin is closed");
            assert_eq!(web.stopped(), "");
        }
    }
}

#[test]
fn the_host_is_that_of_the_address() {
    let origin = Origin::plain();
    let web = notes(&origin);
    let request = json!({
        "url": origin.origin(),
        "headers": {"HoSt": "attacker.example", "x-other": "kept"},
    });
    assert_eq!(web.relayed("notes", &request).status, 200);
    let asked = origin.one();
    assert_eq!(asked.header("host"), [format!("127.0.0.1:{}", origin.port)]);
    assert_eq!(asked.header("x-other"), ["kept"]);
}

#[test]
fn the_origins_of_a_request_narrow_its_reach() {
    let [near, other] = [(); 2].map(|()| Origin::plain());
    let moving = Origin::moving(&near.origin());
    let web = serving(&[
        face("notes", &[], &json!([near.origin(), moving.origin()])),
        face("any", &[], &json!(true)),
    ]);
    let asked = |to: &Origin, origins: &[&Origin]| {
        let origins: Vec<_> = origins.iter().map(|origin| origin.origin()).collect();
        json!({"url": to.origin(), "origins": origins})
    };
    let spelled = json!({"url": near.origin(), "origins": [format!("http://127.1:{}", near.port)]});
    for plugin in ["notes", "any"] {
        for request in [
            asked(&near, &[&other, &near]),
            asked(&moving, &[&moving, &near]),
            spelled.clone(),
        ] {
            assert_eq!(web.relayed(plugin, &request).body, "/", "{plugin}");
        }
        near.taken();
        web.refused(plugin, &asked(&near, &[&moving]), 403, UNGIVEN);
        web.refused(plugin, &asked(&near, &[]), 403, UNGIVEN);
        web.refused(plugin, &asked(&moving, &[&moving]), 502, UNGIVEN);
        assert!(near.taken().is_empty());
    }
    web.refused("notes", &asked(&other, &[&other]), 403, UNDECLARED);
    assert!(other.taken().is_empty());
    assert_eq!(web.relayed("any", &asked(&other, &[&other])).body, "/");
}

fn length(origin: &Origin) -> usize {
    origin.one().body.len()
}

#[test]
fn a_body_has_a_bound_and_the_bodies_held_at_once_have_one() {
    let origin = Origin::plain();
    let (resume, resumed) = mpsc::channel::<()>();
    let (begun, arrived) = mpsc::channel();
    let resumed = Mutex::new(resumed);
    let slow = Origin::new(move |target, stream| {
        begun.send(()).expect("the test waits");
        let resumed = resumed.lock().expect("the turn");
        resumed.recv_timeout(PATIENCE).expect("the test goes on");
        replied(stream, "200 OK", "", target);
    });
    let web = serving(&[face("notes", &[], &json!([origin.origin(), slow.origin()]))]);
    let request = to(&origin).to_string();
    let mut body = vec![b'x'; LARGEST];
    assert_eq!(web.posted("notes", &request, &body).status, 200);
    assert_eq!(length(&origin), LARGEST);
    let held: Vec<TcpStream> = (0..8)
        .map(|_| {
            let page = web.holding("notes", &to(&slow).to_string(), &body);
            arrived.recv_timeout(PATIENCE).expect("the body arrives");
            page
        })
        .collect();
    for body in [&b"x"[..], &body] {
        refusal(&web.posted("notes", &request, body), 503, "try again");
    }
    assert_eq!(web.posted("notes", &request, b"").status, 200);
    assert_eq!(length(&origin), 0);
    body.push(b'x');
    refusal(&web.posted("notes", &request, &body), 413, "8388608 bytes");
    body.pop();
    for _ in &held {
        resume.send(()).expect("the origin waits");
    }
    for mut page in held {
        assert_eq!(Reply::read(&mut page).status, 200);
    }
    assert!(origin.taken().is_empty());
    assert_eq!(web.posted("notes", &request, &body).status, 200);
    assert_eq!(length(&origin), LARGEST);
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_body_cut_short_is_not_sent_on() {
    let origin = Origin::plain();
    let web = notes(&origin);
    let head = format!(
        "POST /-/fetch/notes HTTP/1.1\r\nHost: {}\r\ntx-request: {}\r\nContent-Length: 10",
        web.address,
        to(&origin)
    );
    let mut stream = web.opened(&head, b"short");
    stream.shutdown(Shutdown::Write).expect("the page stops");
    let mut rest = Vec::new();
    drop(stream.read_to_end(&mut rest));
    assert!(!String::from_utf8_lossy(&rest).contains("tx-response"));
    assert_eq!(web.relayed("notes", &to(&origin)).status, 200);
    origin.one();
    assert_eq!(web.stopped(), "");
}

#[test]
fn headers_have_a_bound_each_way() {
    let origin = Origin::new(|target, stream| {
        let size = target.trim_start_matches('/').parse().unwrap_or(0);
        let header = format!("x-long: {}\r\n", "y".repeat(size));
        replied(stream, "200 OK", &header, "");
    });
    let web = notes(&origin);
    let padded = |size: usize| {
        let request = to(&origin).to_string();
        request.replacen('{', &format!("{{{}", " ".repeat(size - request.len())), 1)
    };
    assert_eq!(web.posted("notes", &padded(LONGEST), b"").status, 200);
    origin.one();
    refusal(
        &web.posted("notes", &padded(LONGEST + 1), b""),
        431,
        "tx-request is over 32768 bytes",
    );
    for letter in ["\u{e9}", "\u{20ac}", "\u{1f511}"] {
        let wide = |more: usize| {
            let request = to(&origin).to_string();
            let spare = LONGEST - request.len() - r#""":"","#.len();
            let odd = spare % letter.len() + more;
            let name = format!("{}{}", letter.repeat(spare / letter.len()), "x".repeat(odd));
            request.replacen('{', &format!(r#"{{"{name}":"","#), 1)
        };
        assert_eq!(wide(0).len(), LONGEST);
        assert_eq!(web.posted("notes", &wide(0), b"").status, 200);
        origin.one();
        let said = "tx-request is over 32768 bytes";
        refusal(&web.posted("notes", &wide(1), b""), 431, said);
    }
    refusal(
        &web.posted("notes", &"x".repeat(LONGEST + 1), b""),
        431,
        "tx-request is over 32768 bytes",
    );
    assert!(origin.taken().is_empty());
    let sized = |size: usize| {
        let request = json!({"url": format!("{}/{size}", origin.origin())});
        web.posted("notes", &request.to_string(), b"")
    };
    let answer = |reply: &Reply| reply.header("tx-response").map_or(0, str::len);
    let spare = LONGEST - answer(&sized(10_000)) + 10_000;
    assert_eq!(answer(&sized(spare)), LONGEST);
    refusal(
        &sized(spare + 1),
        502,
        "the headers of the response are over",
    );
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_request_that_is_not_one_is_refused() {
    let origin = Origin::plain();
    let web = notes(&origin);
    let url = origin.origin();
    for request in [
        json!(null),
        json!([url]),
        json!({}),
        json!({"url": 1}),
        json!({"url": url, "method": 1}),
        json!({"url": url, "headers": ["a"]}),
        json!({"url": url, "headers": null}),
        json!({"url": url, "headers": {"a": 1}}),
    ] {
        web.refused("notes", &request, 400, "does not describe a request");
    }
    for request in ["", "{", "url"] {
        let reply = web.posted("notes", request, b"");
        refusal(&reply, 400, "does not describe a request");
    }
    for request in [
        json!({"url": url, "method": "NO GOOD"}),
        json!({"url": url, "headers": {"no good": "a"}}),
        json!({"url": url, "headers": {"a": "b\nc: d"}}),
        json!({"url": url, "headers": {"a": "caf\u{e9}"}}),
    ] {
        web.refused("notes", &request, 502, "tx.fetch failed");
    }
    assert!(origin.taken().is_empty());
    assert_eq!(web.stopped(), "");
}

fn spellings(address: &str, wanted: &str) -> Vec<String> {
    address
        .split(' ')
        .map(|host| format!("http://{host}{wanted}"))
        .collect()
}

#[test]
fn an_address_has_one_origin_however_it_is_spelled() {
    let origin = Origin::plain();
    let web = serving(&[
        face("notes", &[], &json!([origin.origin()])),
        face("any", &[], &json!(true)),
    ]);
    let mut child = web
        .sandbox
        .spawn(&["web", "credential", "set", &origin.origin()]);
    let mut value = child.stdin.take().expect("the input");
    value.write_all(b"secret").expect("the value is read");
    drop(value);
    assert_eq!(finished(child).code, Some(0));
    let port = origin.port;
    let hosts = "127.0.0.1 127.1 127.0.1 2130706433 0x7F000001 0x7f.1 0177.0.0.01 127.0.0.1.";
    let mut addresses = spellings(hosts, &format!(":{port}/x"));
    addresses.push(format!("HTTP://127.0.0.1:0{port}\\x"));
    for address in &addresses {
        for plugin in ["notes", "any"] {
            let answer = web.relayed(plugin, &json!({"url": address}));
            assert_eq!((answer.status, answer.body.as_str()), (200, "/x"));
            let asked = origin.one();
            assert_eq!(asked.header("authorization"), ["secret"], "{address}");
            assert_eq!(asked.header("host"), [format!("127.0.0.1:{port}")]);
        }
    }
    let odd = "%3127.0.0.1 127.0.0.%31 \u{ff11}27.0.0.1 127\u{3002}0.0.1 127.0\t.0.1 127.0\n.0.1 me@127.0.0.1 me:pw@127.0.0.1 @127.0.0.1 256.1.1.1 1.2.3.4.5 a.08 [::1 [1:2] [::1%251] a|b a^b b\u{fc}cher.example \u{212a}.example";
    let mut refused = spellings(odd, &format!(":{port}/x"));
    refused.extend(
        ["", ":80", "a:x", "a:65536", "127.0.0.1:80.example"]
            .map(|authority| format!("http://{authority}/")),
    );
    refused.extend(
        [
            "",
            "/x",
            "//127.0.0.1",
            "http:",
            "http:/127.0.0.1",
            "http:\\\\127.0.0.1",
            "ftp://127.0.0.1",
            " http://127.0.0.1",
            "h\nttp://127.0.0.1",
        ]
        .map(|start| format!("{start}:{port}/x")),
    );
    for address in refused {
        for plugin in ["notes", "any"] {
            web.refused(
                plugin,
                &json!({"url": address}),
                400,
                "tx.fetch expects request.url to be an absolute http or https URL without credentials, its host written as a browser writes it\n",
            );
        }
    }
    for address in [
        format!("http://127.0.0.1\\@attacker.example:{port}/"),
        format!("http://localhost:{port}/"),
        "http://under_score.example/".to_owned(),
        "http://example.com./".to_owned(),
        "http://example.com:0/".to_owned(),
        "http://a\"b`{c}~.example/".to_owned(),
    ] {
        web.refused("notes", &json!({"url": address}), 403, UNDECLARED);
    }
    assert!(origin.taken().is_empty());
    assert_eq!(web.stopped(), "");
}

const FETCHING: &str = r#"
tx.command(async ({ args: [request = ""], out }) => {
  try {
    const { status } = await tx.fetch(JSON.parse(request));
    out(`${status}`);
  } catch (error) {
    out(`${error.message}`);
  }
});
"#;

fn commanding(mut plugins: Vec<Value>) -> Web {
    for plugin in &mut plugins {
        plugin["entry"] = json!("command.ts");
        plugin.as_object_mut().expect("a plugin").remove("provides");
    }
    let (sandbox, _) = Sandbox::with_web();
    let plugins: Vec<_> = plugins.iter().map(Value::to_string).collect();
    let files = [("face.ts", ""), ("command.ts", FETCHING)];
    sandbox.cloned("tools", &plugins.join(", "), &files);
    sandbox.approved("tools");
    Web::local(sandbox)
}

fn same(web: &Web, plugin: &str, request: &Value) -> String {
    let ran = web.sandbox.run(&[plugin, &request.to_string()]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    let reply = web.posted(plugin, &request.to_string(), b"");
    let said = if reply.header("tx-response").is_some() {
        Relayed::from(&reply).status.to_string()
    } else {
        reply.text().trim_end().to_owned()
    };
    assert_eq!(said, ran.out, "{plugin}: {request}");
    said
}

#[test]
fn a_face_and_a_command_reach_the_same_origins() {
    let fourth = Origin::plain();
    let sixth = Origin::at("::1", |_, stream| replied(stream, "200 OK", "", ""));
    let [four, six] = [fourth.port, sixth.port];
    let cases = [
        (format!("http://127.0.0.1:{four}"), true, fourth.origin()),
        (
            format!("http://LOCALHOST:{four}"),
            true,
            format!("http://localhost:{four}"),
        ),
        (format!("http://127.1:{four}"), false, fourth.origin()),
        (
            format!("http://127.1:{four}"),
            false,
            format!("http://127.1:{four}"),
        ),
        (format!("http://0x7f.0.0.1:{four}"), false, fourth.origin()),
        (format!("http://0177.0.0.1:{four}"), false, fourth.origin()),
        (
            format!("http://[::1]:{six}"),
            true,
            format!("http://[::1]:{six}"),
        ),
        (
            format!("http://[0:0::0001]:{six}"),
            true,
            format!("http://[::1]:{six}"),
        ),
        (
            format!("http://[::0.0.0.1]:{six}"),
            true,
            format!("http://[::1]:{six}"),
        ),
        (
            format!("http://[::ffff:127.0.0.1]:{four}"),
            false,
            format!("http://[::ffff:127.0.0.1]:{four}"),
        ),
        (
            format!("http://[::ffff:7f00:1]:{four}"),
            false,
            format!("http://[::ffff:7f00:1]:{four}"),
        ),
    ];
    let mut plugins: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(index, (declared, ..))| face(&format!("face-{index}"), &[], &json!([declared])))
        .collect();
    plugins.push(face("any", &[], &json!(true)));
    let web = commanding(plugins);
    for (index, (declared, reached, url)) in cases.iter().enumerate() {
        let said = same(&web, &format!("face-{index}"), &json!({"url": url}));
        assert_eq!(said == "200", *reached, "{declared}: {said}");
        assert_eq!(said.contains(UNDECLARED), !reached, "{declared}: {said}");
        let given = same(&web, "any", &json!({"url": url, "origins": [declared]}));
        assert_eq!(given, "200", "{declared}");
    }
    let url = fourth.origin();
    for origins in [json!([]), json!(["https://1.2.3.400"])] {
        let said = same(&web, "any", &json!({"url": url, "origins": origins}));
        assert!(said.contains(UNGIVEN), "{said}");
    }
}

#[test]
fn an_address_a_browser_writes_is_never_unclear() {
    let web = commanding(vec![
        face("notes", &[], &json!(["http://other.example"])),
        face("any", &[], &json!(true)),
    ]);
    for authority in [
        "example.com:0",
        "example.com:65535",
        "example.com:0065535",
        "example.com:00080",
        "example.com:",
        "EXAMPLE.com",
        "example.com.",
        "a..b",
        ".a.",
        "-a-",
        "a_b",
        "xn--bcher-kva.example",
        "1.2.3.4..",
        r#"a"b"#,
        "a`b",
        "{a}",
        "a!$&'()*+,;=~b",
        "[::ffff:102:304]:0",
    ] {
        let url = format!("http://{authority}/");
        let said = same(&web, "notes", &json!({"url": url}));
        assert!(said.contains(UNDECLARED), "{url}: {said}");
        let request = json!({"url": url, "origins": ["http://other.example"]});
        let said = same(&web, "any", &request);
        assert!(said.contains(UNGIVEN), "{url}: {said}");
    }
    let said = same(&web, "any", &json!({"url": "http://127.0.0.1:0/"}));
    assert!(said.starts_with("tx.fetch failed: "), "{said}");
}

#[test]
fn origins_that_are_not_ones_are_refused_first_and_as_a_command_is() {
    let origin = Origin::plain();
    let url = origin.origin();
    let web = commanding(vec![face("notes", &[], &json!([url]))]);
    let elsewhere = "http://127.0.0.2:1";
    for origins in [
        json!(url),
        json!(null),
        json!([1]),
        json!([url, null]),
        json!([url, "http://a.example/path"]),
        json!(["ftp://a.example"]),
        json!(["a.example"]),
        json!(["HTTP://a.example"]),
        json!(["http://a.example:0"]),
        json!(["http://a.example:65536"]),
        json!(["http://a_b.example"]),
        json!(["http://a.example."]),
        json!(["http://\u{212a}.example"]),
    ] {
        for url in [url.as_str(), elsewhere, "/x"] {
            let request = json!({"url": url, "origins": origins});
            let said = same(&web, "notes", &request);
            assert!(
                said.starts_with("tx.fetch expects request.origins"),
                "{said}"
            );
            web.refused("notes", &request, 400, &said);
        }
    }
    let said = same(
        &web,
        "notes",
        &json!({"url": elsewhere, "origins": [elsewhere]}),
    );
    assert!(said.contains(UNDECLARED), "{said}");
}
