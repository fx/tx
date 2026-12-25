use std::{
    fs,
    io::Read,
    net::Shutdown,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    support::{Ran, Sandbox, fetching, finished, git, until},
    web::{Reply, Web, committed, copied, vendored},
    web_credentials::{given, quiet},
    web_events::Events,
    web_files::hexadecimal,
    web_origin::refusal,
};

const SECRET: &str = "0123456789abcdef";
const LARGEST: usize = 1024 * 1024;
const NONE: &str = "X-GitHub-Event: push";
const NOTES: &str = r#"{"name": "notes", "web": "face.ts"}"#;
const UNPROVEN: &str = "the request does not prove that it knows the secret\n";

fn hook(sandbox: &Sandbox, args: &[&str], input: &str) -> Ran {
    finished(given(
        sandbox.spawn(&[&["web", "hook"], args].concat()),
        input,
    ))
}

fn set(sandbox: &Sandbox, secret: &str) {
    quiet(&hook(sandbox, &["set"], secret));
}

fn bearer(secret: &str) -> String {
    format!("Authorization: Bearer {secret}")
}

fn signed(secret: &str, body: &[u8]) -> String {
    let pad = |with: u8| {
        let mut block = [with; 64];
        for (byte, key) in block.iter_mut().zip(secret.bytes()) {
            *byte ^= key;
        }
        block
    };
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(body);
    let outer = Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner.finalize());
    let code = hexadecimal(&outer.finalize());
    format!("X-Hub-Signature-256: sha256={code}")
}

fn to(web: &Web, marketplace: &str, headers: &str) -> String {
    let address = &web.address;
    format!("POST /-/hook/{marketplace} HTTP/1.1\r\nHost: {address}\r\n{headers}")
}

fn sized(headers: &str, body: &[u8]) -> String {
    format!("{headers}\r\nContent-Length: {}", body.len())
}

fn pushed(web: &Web, marketplace: &str, proof: &str, body: &[u8]) -> Reply {
    web.answered(&to(web, marketplace, &sized(proof, body)), body)
}

fn divided(web: &Web, marketplace: &str, proof: &str, body: &[u8], end: &[u8]) -> Reply {
    let mut sent = Vec::new();
    for chunk in body.chunks(50_000) {
        sent.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
        sent.extend_from_slice(chunk);
        sent.extend_from_slice(b"\r\n");
    }
    sent.extend_from_slice(end);
    let headers = format!("{proof}\r\nTransfer-Encoding: chunked");
    web.answered(&to(web, marketplace, &headers), &sent)
}

type Send = fn(&Web, &str, &str, &[u8]) -> Reply;

fn chunked(web: &Web, marketplace: &str, proof: &str, body: &[u8]) -> Reply {
    divided(web, marketplace, proof, body, b"0\r\n\r\n")
}

fn unended(web: &Web, marketplace: &str, proof: &str, body: &[u8]) -> Reply {
    divided(web, marketplace, proof, body, b"")
}

struct Published {
    author: PathBuf,
    clone: PathBuf,
}

impl Published {
    fn new(sandbox: &Sandbox, name: &str) -> Self {
        let published = Self {
            author: sandbox.path(name),
            clone: sandbox.data().join("tx/marketplaces").join(name),
        };
        published.commit(NOTES, "export const at = 1;\n");
        git(
            &published.author,
            &["config", "uploadpack.allowFilter", "true"],
        );
        let url = format!("file://{}", published.author.display());
        let added = sandbox.run(&["marketplace", "add", "--approve", &url]);
        assert_eq!(added.code, Some(0), "{added:?}");
        published
    }

    fn commit(&self, plugins: &str, text: &str) -> String {
        let manifest = format!(r#"{{"plugins": [{plugins}]}}"#);
        let files = [(".tx/config.json", manifest.as_str()), ("face.ts", text)];
        Sandbox::files(&self.author, &files);
        committed(&self.author)
    }

    fn pushes(&self) -> String {
        self.commit(NOTES, "export const at = 2;\n")
    }

    fn at(&self) -> String {
        git(&self.clone, &["rev-parse", "HEAD"])
    }
}

fn shop(names: &[&str]) -> (Web, Vec<Published>) {
    let (sandbox, _) = Sandbox::with_web();
    let published = names
        .iter()
        .map(|name| Published::new(&sandbox, name))
        .collect();
    (Web::local(sandbox), published)
}

fn answer(reply: &Reply) -> Value {
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    serde_json::from_slice(&reply.body).expect("JSON")
}

fn unproven(web: &Web, proof: &str, body: &[u8]) {
    for marketplace in ["tools", "gone"] {
        let reply = pushed(web, marketplace, proof, body);
        assert_eq!(
            (reply.status, reply.text().as_str()),
            (403, UNPROVEN),
            "{marketplace} {proof:?}"
        );
    }
}

#[test]
fn a_push_updates_a_marketplace_and_an_open_page_is_told() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    set(&web.sandbox, SECRET);
    let mut events = Events::open(&web);
    events.catalog();
    let body = br#"{"repository": {"name": "standard"}}"#;
    for proof in [bearer(SECRET), signed(SECRET, body)] {
        let next = tools.commit(NOTES, &format!("export const by = {proof:?};\n"));
        assert_ne!(tools.at(), next);
        let reply = pushed(&web, "tools", &proof, body);
        assert_eq!(answer(&reply), json!({"commit": next, "moved": true}));
        assert_eq!(tools.at(), next);
        let told = events.catalog().to_string();
        assert!(told.contains(&format!("/-/m/tools/{next}/face.ts")));
        let again = pushed(&web, "tools", &proof, body);
        assert_eq!(answer(&again), json!({"commit": next, "moved": false}));
    }
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_push_after_which_a_plugin_is_withheld_approves_nothing() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    set(&web.sandbox, SECRET);
    let approvals = web.sandbox.data().join("tx/approvals/tools.json");
    let approved = fs::read_to_string(&approvals).ok();
    let next = tools.commit(
        r#"{"name": "notes", "web": "face.ts", "capabilities": {"clipboard": true}}"#,
        "",
    );
    assert_eq!(
        answer(&pushed(&web, "tools", &bearer(SECRET), b"{}")),
        json!({
            "commit": next,
            "moved": true,
            "detail": "withheld until approved: notes; approve with `tx marketplace approve tools`"
        })
    );
    assert_eq!(fs::read_to_string(&approvals).ok(), approved);
    let page = web.until("/notes", |reply| reply.status == 403);
    assert!(page.text().contains("withheld"), "{page:?}");
}

#[test]
fn a_proof_sent_again_to_another_address_updates_that_marketplace_alone() {
    let (web, shop) = shop(&["tools", "other"]);
    let [tools, other] = &shop[..] else {
        unreachable!()
    };
    set(&web.sandbox, SECRET);
    let body = br#"{"after": "tools"}"#;
    let proof = signed(SECRET, body);
    answer(&pushed(&web, "tools", &proof, body));
    let before = tools.at();
    tools.pushes();
    let next = other.pushes();
    assert_eq!(
        answer(&pushed(&web, "other", &proof, body)),
        json!({"commit": next, "moved": true})
    );
    assert_eq!((tools.at(), other.at()), (before, next));
}

#[test]
fn a_request_has_to_prove_that_it_knows_the_secret() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    let first = tools.at();
    tools.pushes();
    let sandbox = &web.sandbox;
    let body = b"{\"ref\": \"refs/heads/main\"}";
    let every = [NONE.to_owned(), bearer(SECRET), signed(SECRET, body)];
    for proof in every.iter().chain([&bearer(""), &signed("", body)]) {
        unproven(&web, proof, body);
    }
    set(sandbox, SECRET);
    let code = signed(SECRET, body);
    let (rest, last) = code.split_at(code.len() - 1);
    let turned = |digit: &str| if digit == "0" { "1" } else { "0" };
    let (name, hex) = code.split_once('=').expect("a signature");
    let sha1 = code.replace("sha256=", "sha1=");
    for proof in [
        NONE.to_owned(),
        "Authorization: Bearer".to_owned(),
        format!("Authorization: {SECRET}"),
        format!("Authorization: Basic {SECRET}"),
        format!("{}g", bearer(SECRET)),
        bearer("0123456789abcde"),
        bearer("0123456789abcdeg"),
        bearer("1123456789abcdef"),
        bearer("0123456789ABCDEF"),
        signed(SECRET, b"{}"),
        signed("fedcba9876543210", body),
        signed("", body),
        format!("{rest}{}", turned(last)),
        format!("{name}={}{}", turned(&hex[..1]), &hex[1..]),
        rest.to_owned(),
        format!("{code}0"),
        format!("{name}="),
        format!("X-Hub-Signature-256: {hex}"),
        sha1,
    ] {
        unproven(&web, &proof, body);
    }
    assert_eq!(tools.at(), first);
    for proof in &every[1..] {
        let reply = pushed(&web, "gone", proof, body);
        refusal(&reply, 404, "no marketplace of this name is installed");
    }
    let [_, by_token, by_code] = &every;
    for proof in [
        format!("{by_token}\r\n{name}={}", "0".repeat(64)),
        format!("Authorization: Basic eDp5\r\n{by_code}"),
    ] {
        assert_eq!(pushed(&web, "gone", &proof, body).status, 404);
    }
    let changed = format!("{}~", "!".repeat(255));
    set(sandbox, &format!("{changed}\n"));
    unproven(&web, &bearer(SECRET), body);
    unproven(&web, &signed(SECRET, body), body);
    assert_eq!(pushed(&web, "gone", &bearer(&changed), body).status, 404);
    quiet(&hook(sandbox, &["remove"], ""));
    unproven(&web, &bearer(&changed), body);
    assert_eq!(tools.at(), first);
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_marketplace_that_is_live_or_blocked_is_told_apart() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    set(&web.sandbox, SECRET);
    let first = tools.at();
    tools.pushes();
    let live = web.sandbox.data().join("tx/marketplaces/live");
    symlink(&tools.author, live).expect("a live marketplace");
    let face = tools.clone.join("face.ts");
    fs::write(&face, "mine").expect("an edit");
    for (marketplace, status, said) in [
        ("live", 409, "a live one, which has nothing to update"),
        ("tools", 502, "tracked files carry local modifications"),
        ("%2E%2E", 404, "no marketplace of this name is installed"),
        ("a%2Fb", 404, "no marketplace of this name is installed"),
    ] {
        let reply = pushed(&web, marketplace, &bearer(SECRET), b"");
        refusal(&reply, status, said);
    }
    assert_eq!(tools.at(), first);
    assert_eq!(fs::read_to_string(&face).expect("the edit"), "mine");
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_body_has_a_bound_that_comes_before_the_proof() {
    let (sandbox, _) = Sandbox::with_web();
    let web = Web::local(sandbox);
    let mut body: Vec<u8> = (0..=250).cycle().take(LARGEST).collect();
    let proof = signed(SECRET, &body);
    let status = |send: Send, proof: &str| send(&web, "gone", proof, &body).status;
    assert_eq!(status(pushed, &proof), 403);
    set(&web.sandbox, SECRET);
    assert_eq!(status(pushed, &proof), 404);
    assert_eq!(status(chunked, &proof), 404);
    for send in [pushed, chunked] {
        assert_eq!(status(send, &bearer(SECRET)), 404);
        assert_eq!(status(send, &bearer("fedcba9876543210")), 403);
        assert_eq!(status(send, NONE), 403);
    }
    body.push(b'x');
    let over = |send: Send, proof: &str| {
        refusal(&send(&web, "gone", proof, &body), 413, "1048576 bytes");
    };
    over(pushed, &signed(SECRET, &body));
    over(chunked, &signed("fedcba9876543210", &body));
    let plain = || {
        for send in [pushed, chunked, unended] {
            for proof in [&bearer(SECRET), &bearer("fedcba9876543210"), NONE] {
                over(send, proof);
            }
        }
    };
    plain();
    quiet(&hook(&web.sandbox, &["remove"], ""));
    plain();
    assert_eq!(web.stopped(), "");
}

#[test]
fn an_update_goes_on_when_the_client_leaves() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    set(&web.sandbox, SECRET);
    let first = tools.at();
    let next = tools.pushes();
    let stalled = fetching(&web.sandbox, &tools.author);
    let head = to(&web, "tools", &sized(&signed(SECRET, b"{}"), b"{}"));
    let client = web.opened(&head, b"{}");
    let reader = stalled.reader();
    client.shutdown(Shutdown::Both).expect("the client leaves");
    drop(client);
    assert_eq!(web.get("/").status, 200);
    assert_eq!(tools.at(), first);
    stalled.release(reader);
    until(|| tools.at() == next);
    let body = vec![b'x'; 200_000];
    let head = to(&web, "tools", &sized(&signed(SECRET, &body), &body));
    for at in 3..6 {
        let next = tools.commit(NOTES, &format!("export const at = {at};\n"));
        drop(web.opened(&head, &body));
        until(|| tools.at() == next);
    }
    assert_eq!(web.stopped(), "");
}

#[test]
fn a_body_cut_short_updates_nothing() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    set(&web.sandbox, SECRET);
    let first = tools.at();
    let installed = || {
        (
            tools.at(),
            fs::read(tools.clone.join("face.ts")).expect("a file"),
        )
    };
    let before = installed();
    assert_ne!(tools.pushes(), first);
    for proof in [bearer(SECRET), signed(SECRET, b"short")] {
        let head = to(&web, "tools", &format!("{proof}\r\nContent-Length: 10"));
        let mut client = web.opened(&head, b"short");
        client.shutdown(Shutdown::Write).expect("the client stops");
        let mut rest = Vec::new();
        drop(client.read_to_end(&mut rest));
        assert!(!String::from_utf8_lossy(&rest).contains(" 200 "));
        assert_eq!(pushed(&web, "gone", &bearer(SECRET), b"").status, 404);
        assert_eq!(installed(), before);
    }
    let after = pushed(&web, "tools", &bearer(SECRET), b"");
    assert_eq!(answer(&after)["moved"], true);
    assert_ne!(installed(), before);
    assert_eq!(web.stopped(), "");
}

const BODIES: &str = "import { hook } from \"./hook.ts\";\nimport { gate, seen } from \"./seen.ts\";\n\nconst LARGEST = 1_048_576;\nconst TOGETHER = 32_768;\nconst SECRET = \"0123456789abcdef\";\nconst CODE = \"71872e00dfdb47cdf3ce0baa671a019408d1d2d121eab3bfb89e338f567ee0f9\";\nconst chunk = (size: number) => ({ bytes: new Uint8Array(size).fill(7), text: \"\" });\nconst [WHOLE, PART, BYTE] = [chunk(LARGEST), chunk(8192), chunk(1)];\nconst bearer = { authorization: `Bearer ${SECRET}` };\nconst signature = (code: string) => ({ \"x-hub-signature-256\": `sha256=${code}` });\nconst signed = signature(\"0\".repeat(64));\n\ntx.command(async ({ out }) => {\n  const said: string[] = [];\n  const ask = (headers: Record<string, string>, body: AsyncIterable<unknown>) =>\n    hook({ headers, body } as Incoming, \"gone\", (text) => said.push(text));\n  const show = ({ status, body }: Answer) => out(`${status} ${body}`);\n  const giving = async function* (...chunks: readonly unknown[]) {\n    yield* chunks;\n  };\n  const failing = async function* (...chunks: readonly unknown[]) {\n    yield* chunks;\n    throw new Error(\"cut short\");\n  };\n  let taken = 0;\n  const counted = async function* () {\n    taken += 1;\n    yield BYTE;\n  };\n\n  await tx.storage.write(\"hook/secret\", \"short\");\n  show(await ask({ ...signed, \"content-length\": `${LARGEST + 1}` }, counted()));\n  out(`${taken} ${said.length}\\n`);\n  await tx.storage.write(\"hook/secret\", SECRET);\n  show(await ask(bearer, failing()));\n  show(await ask(bearer, failing(BYTE)));\n\n  for (const rest of [failing(PART, PART), giving(PART, PART, WHOLE)]) {\n    seen.bytes = 0;\n    const begun = new Promise<void>((resolve) => {\n      seen.begun = resolve;\n    });\n    const body = async function* () {\n      yield PART;\n      await begun;\n      yield* rest;\n    };\n    const { status } = await ask(signed, body());\n    out(`${status} ${seen.bytes}\\n`);\n  }\n\n  let open = () => {};\n  gate.opened = new Promise((resolve) => {\n    open = resolve;\n  });\n  const sizes = [700, 8192, 8192, 8192, 1];\n  const parts = sizes.map((size, index) => ({ bytes: new Uint8Array(size).fill(index), text: \"\" }));\n  const slow = async function* () {\n    try {\n      for (const part of parts) {\n        yield part;\n        await tx.sleep(0);\n      }\n    } finally {\n      open();\n    }\n  };\n  await tx.sleep(0);\n  [seen.turns, seen.adds] = [0, 0];\n  const { status } = await ask(signature(CODE), slow());\n  out(`${status} ${seen.turns} ${seen.adds}\\n`);\n\n  const statuses = async (...bodies: readonly AsyncIterable<unknown>[]) => {\n    const answers = await Promise.all(bodies.map((body) => ask(signed, body)));\n    out(`${answers.map(({ status }) => status).join(\" \")}\\n`);\n  };\n  const full = () => statuses(giving(chunk(TOGETHER)));\n  show(await ask(signed, giving(chunk(TOGETHER + 1))));\n  await full();\n  await statuses(giving(chunk(TOGETHER - 512)), giving(chunk(513)), giving(chunk(512)));\n  await full();\n  await statuses(giving(chunk(TOGETHER - 1024)), giving(chunk(700), chunk(325)));\n  await full();\n  await statuses(failing(chunk(700)), giving(chunk(700), WHOLE));\n  await full();\n\n  const FULL = chunk(TOGETHER);\n  const after = async function* (early: readonly unknown[], ...later: readonly unknown[]) {\n    const known = new Promise<void>((resolve) => {\n      seen.known = resolve;\n    });\n    yield* early;\n    open();\n    await known;\n    await tx.sleep(0);\n    yield* later;\n  };\n  const closed = () => {\n    gate.opened = new Promise((resolve) => {\n      open = resolve;\n    });\n    [seen.all, seen.adds] = [0, 0];\n  };\n  closed();\n  const free = await ask(bearer, after([], FULL, FULL, BYTE));\n  out(`${free.status} ${seen.all}\\n`);\n  closed();\n  const large = await ask(bearer, after([], ...Array(32).fill(FULL), BYTE));\n  out(`${large.status} ${seen.all}\\n`);\n  closed();\n  const queued = await ask(bearer, after([chunk(TOGETHER - 1)], FULL));\n  out(`${queued.status} ${seen.adds}\\n`);\n  await full();\n  closed();\n  const whole = ask(bearer, giving(chunk(700)));\n  await tx.sleep(0);\n  await tx.sleep(0);\n  open();\n  out(`${(await whole).status} ${seen.adds}\\n`);\n  await full();\n  closed();\n  const other = ask(signed, giving(FULL));\n  const release = open;\n  closed();\n  open();\n  const past = await ask(bearer, after([], BYTE));\n  release();\n  out(`${past.status} ${(await other).status}\\n`);\n  await full();\n  closed();\n  const cut = await ask(signed, giving(chunk(700), WHOLE));\n  await tx.sleep(0);\n  await tx.sleep(0);\n  await tx.sleep(0);\n  out(`${cut.status} ${seen.all}\\n`);\n  open();\n  await full();\n});\n";

const SEEN: &str = "export const seen = { bytes: 0, begun: () => {}, known: () => {}, turns: 0, adds: 0, all: 0 };\n\nexport const gate = { opened: Promise.resolve() };\n\nconst counting = (name: \"turns\" | \"adds\") => {\n  let run = 0;\n  const ended = async (left: number): Promise<void> => {\n    if (left > 0) {\n      await undefined;\n      return ended(left - 1);\n    }\n    run = 0;\n  };\n  return () => {\n    if (run === 0) {\n      ended(1000);\n    }\n    run += 1;\n    seen[name] = Math.max(seen[name], run);\n  };\n};\n\nconst turned = counting(\"turns\");\nexport const added = counting(\"adds\");\n\nexport const turn = (): Promise<void> => {\n  turned();\n  seen.all += 1;\n  return tx.sleep(0);\n};\n\nexport const late = async <Value>(value: Promise<Value>): Promise<Value> => {\n  const { opened } = gate;\n  const kept = await value;\n  await opened;\n  seen.known();\n  return kept;\n};\n";

const COUNTING: &str = "import { hmac as real } from \"./real.ts\";\nimport { added, seen } from \"./seen.ts\";\n\nexport * from \"./real.ts\";\nexport const hmac = (key: Uint8Array) => {\n  const { add, end } = real(key);\n  const counted = (bytes: Uint8Array) => {\n    seen.bytes += bytes.length;\n    added();\n    seen.begun();\n    add(bytes);\n  };\n  return { add: counted, end };\n};\n";

#[test]
fn a_body_is_hashed_in_short_runs_that_end_once_it_is_refused_as_one_too_many_is() {
    let sandbox = Sandbox::new();
    let manifest = r#"{"name": "bodies", "entry": "web/bodies.ts", "capabilities": {"storage": true, "marketplaces": true}}"#;
    let root = sandbox.marketplace("tools", manifest, &[("web/bodies.ts", BODIES)]);
    let web = root.join("web");
    copied(&vendored(), &web);
    let source = fs::read_to_string(web.join("hook.ts")).expect("the source");
    let source = [
        ("TOGETHER = 16_777_216", "TOGETHER = 32_768"),
        ("tx.sleep(0)", "rest()"),
        ("tx.storage.read(KEY)", "late(tx.storage.read(KEY))"),
    ]
    .iter()
    .fold(source, |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replace(from, to)
    });
    let source = format!("import {{ late, turn as rest }} from \"./seen.ts\";\n{source}");
    fs::write(web.join("hook.ts"), source).expect("the hook under watch");
    fs::write(web.join("seen.ts"), SEEN).expect("what is seen of it");
    fs::rename(web.join("sha256.ts"), web.join("real.ts")).expect("the hashing has another name");
    fs::write(web.join("sha256.ts"), COUNTING).expect("one that counts");
    sandbox.approved("tools");
    let ran = sandbox.run(&["bodies"]);
    let expected = [
        "413 the body of a request is at most 1048576 bytes",
        "0 0",
        "400 the body of the request did not arrive whole",
        "400 the body of the request did not arrive whole",
        "400 512",
        "413 512",
        "404 16 1",
        "503 too many pushes are being checked at once; send it again",
        "403",
        "403 503 403",
        "403",
        "403 503",
        "403",
        "400 413",
        "403",
        "404 0",
        "413 0",
        "404 0",
        "403",
        "404 0",
        "403",
        "404 403",
        "403",
        "413 1",
        "403",
    ];
    assert_eq!(ran.out.lines().collect::<Vec<_>>(), expected, "{ran:?}");
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
}

#[test]
fn the_hook_answers_a_post_under_a_given_name() {
    let (sandbox, _) = Sandbox::with_web();
    let web = Web::local(sandbox);
    set(&web.sandbox, SECRET);
    let proof = bearer(SECRET);
    for method in ["GET", "HEAD", "PUT"] {
        let head = to(&web, "gone", &proof).replacen("POST", method, 1);
        let reply = web.raw(&head);
        assert_eq!((reply.status, reply.header("allow")), (405, Some("POST")));
    }
    let head = format!("POST /-/hook/gone HTTP/1.1\r\nHost: attacker.example\r\n{proof}");
    assert_eq!(web.raw(&head).status, 421);
    for target in ["/-/hook", "/-/hook/gone/more"] {
        assert_eq!(web.get(target).status, 404, "{target}");
    }
}

fn stored(sandbox: &Sandbox) -> PathBuf {
    let values = sandbox.data().join("tx/storage/standard/web");
    let mut found = fs::read_dir(values).expect("the stored values");
    let path = found.next().expect("a value").expect("an entry").path();
    assert!(found.next().is_none());
    path
}

fn hidden(said: &str) {
    assert!(!said.contains("0123456789"), "{said}");
}

#[test]
fn no_output_or_answer_has_the_secret_and_a_broken_one_lets_nothing_in() {
    let (web, shop) = shop(&["tools"]);
    let [tools] = &shop[..] else { unreachable!() };
    let sandbox = &web.sandbox;
    let first = tools.at();
    set(sandbox, SECRET);
    for args in [&["credential", "list"][..], &["hook", "list"]] {
        hidden(&format!(
            "{:?}",
            finished(sandbox.spawn(&[&["web"], args].concat()))
        ));
    }
    hidden(&format!("{:?}", hook(sandbox, &["set", SECRET], SECRET)));
    hidden(&format!("{:?}", hook(sandbox, &[SECRET], "")));
    for marketplace in ["tools", "gone"] {
        for proof in [bearer(SECRET), bearer("fedcba9876543210")] {
            hidden(&format!("{:?}", pushed(&web, marketplace, &proof, b"")));
        }
    }
    hidden(&format!("{:?}", web.get("/")));
    tools.pushes();
    let path = stored(sandbox);
    let overwritten = |value: &str| fs::write(&path, value).expect("a value written by hand");
    let broken = [
        SECRET.to_owned() + " \"",
        json!("0123456789").to_string(),
        json!("0123456789 abcdef").to_string(),
        json!([SECRET]).to_string(),
        json!({"secret": SECRET}).to_string(),
        "null".to_owned(),
        "\"\"".to_owned(),
    ];
    for value in &broken {
        overwritten(value);
        for secret in ["", "null", "0123456789", "0123456789 abcdef", SECRET] {
            for proof in [bearer(secret), signed(secret, b"{}")] {
                let reply = pushed(&web, "tools", &proof, b"{}");
                assert_eq!((reply.status, reply.text().as_str()), (403, UNPROVEN));
            }
        }
    }
    assert_eq!(tools.at(), first);
    quiet(&hook(sandbox, &["remove"], ""));
    set(sandbox, SECRET);
    assert_eq!(pushed(&web, "gone", &bearer(SECRET), b"").status, 404);
    let errors = web.stopped();
    hidden(&errors);
    assert_eq!(errors.lines().count(), broken.len() * 10, "{errors}");
    assert!(
        errors.lines().all(|line| line
            == "tx web: the stored value hook/secret is not a secret; set or remove it again"),
        "{errors}"
    );
}

#[test]
fn what_cannot_be_a_secret_is_refused_and_the_one_set_stays() {
    let (sandbox, _) = Sandbox::with_web();
    let none = hook(&sandbox, &["remove"], "");
    assert_eq!((none.code, none.out.as_str()), (Some(1), ""));
    assert_eq!(none.err, "tx web: no secret is set\n");
    set(&sandbox, SECRET);
    let path = stored(&sandbox);
    let kept = |path: &Path| fs::read_to_string(path).expect("the secret");
    let before = kept(&path);
    assert!(before.contains(SECRET), "{before}");
    let [short, long] = [15, 257].map(|length| "x".repeat(length));
    for value in [
        "",
        "\n",
        &short,
        &format!("{short}\n"),
        &long,
        "0123456789 abcdef",
        " 0123456789abcdef",
        "0123456789abcdef ",
        "0123456789\nabcdef",
        "0123456789abcdef\n\n",
        "0123456789abcdef\r",
        "0123456789\tabcdef",
        "0123456789abcdef\u{7f}",
        "0123456789abcd\u{e9}f",
    ] {
        let ran = hook(&sandbox, &["set"], value);
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{value:?}");
        assert!(ran.err.contains("16 to 256 characters"), "{ran:?}");
        hidden(&ran.err);
        assert_eq!(kept(&path), before, "{value:?}");
    }
    for value in ["\n", "\r\n"].map(|ending| format!("{SECRET}{ending}")) {
        set(&sandbox, &"x".repeat(256));
        assert_ne!(kept(&path), before);
        set(&sandbox, &value);
        assert_eq!(kept(&path), before);
    }
    for (args, said) in [
        (&[][..], "hook takes set or remove"),
        (&["list"], "hook takes set or remove"),
        (&["set", "tools"], "hook set takes no argument"),
        (&["remove", "tools"], "hook remove takes no argument"),
    ] {
        let ran = hook(&sandbox, args, SECRET);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        let start = format!("tx web: {said}\nusage: tx web ");
        assert!(ran.err.starts_with(&start), "{ran:?}");
    }
    assert_eq!(kept(&path), before);
}
