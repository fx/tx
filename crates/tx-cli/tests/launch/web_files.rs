use std::{fmt::Write as _, fs, os::unix::fs::symlink};

use serde_json::Value;

use crate::{
    support::{Sandbox, git, plugin},
    web::{Web, committed, vendored},
};

const FACE: &str = r#"{"name": "notes", "web": "notes/face.tsx"}"#;
const IMMUTABLE: Option<&str> = Some("private, max-age=31536000, immutable");
const STORED: Option<&str> = Some("no-store");
const SCRIPT: &str = "text/javascript; charset=utf-8";
const KINDS: [(&str, &str); 12] = [
    ("css", "text/css; charset=utf-8"),
    ("json", "application/json"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("ico", "image/x-icon"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
];

#[test]
fn a_committed_file_is_served_as_its_kind_and_no_other_is() {
    let (sandbox, _) = Sandbox::with_web();
    let root = sandbox.marketplace(
        "tools",
        FACE,
        &[
            (
                "notes/face.tsx",
                "import { a } from \"./a.ts\";\nexport default () => <b>{a}</b>;\n",
            ),
            ("notes/a.ts", "export const a: number = 1;\n"),
            ("notes/b.mts", "export const b: number = 2;\n"),
            ("notes/c.js", "export const c =  3;\n"),
            ("notes/d.mjs", "export const d =  4;\n"),
            ("notes/bad.ts", "const fine = 1;\nconst = 2;\n"),
            ("notes/read.md", "text"),
            ("notes/none", "text"),
            ("notes/png", "text"),
            ("notes/v1.ts/json", "text"),
            ("css", "text"),
            ("notes/.hidden/x.ts", ""),
            ("notes/[id] a+b.ts", "export {};\n"),
        ],
    );
    let bytes: Vec<u8> = (0..=255).collect();
    for (extension, _) in KINDS {
        fs::write(root.join(format!("notes/x.{extension}")), &bytes).expect("a file");
    }
    let commit = committed(&root);
    let web = Web::local(sandbox);
    let get = |path: &str| web.get(&format!("/-/m/tools/{commit}/{path}"));
    for (extension, kind) in KINDS {
        let reply = get(&format!("notes/x.{extension}"));
        assert_eq!((reply.status, &reply.body), (200, &bytes), "{extension}");
        assert_eq!(reply.header("content-type"), Some(kind));
        assert_eq!(reply.header("cache-control"), IMMUTABLE);
    }
    for (path, code) in [
        ("notes/a.ts", "export const a = 1;\n"),
        ("notes/b.mts", "export const b = 2;\n"),
        ("notes/c.js", "export const c =  3;\n"),
        ("notes/d.mjs?v=1", "export const d =  4;\n"),
        ("notes/%5Bid%5D%20a+b.ts", "export {};\n"),
    ] {
        let reply = get(path);
        assert_eq!((reply.status, reply.text().as_str()), (200, code), "{path}");
        assert_eq!(reply.header("content-type"), Some(SCRIPT));
        assert_eq!(reply.header("cache-control"), IMMUTABLE);
    }
    let compiled = get("notes/face.tsx").text();
    assert!(compiled.contains("from \"./a.ts\""), "{compiled}");
    assert!(compiled.contains("react/jsx-runtime"), "{compiled}");
    let bad = get("notes/bad.ts");
    assert_eq!(bad.status, 422);
    assert_eq!(bad.header("cache-control"), STORED);
    assert!(bad.text().starts_with("notes/bad.ts:2:"), "{bad:?}");
    let missing = get("notes/gone.ts");
    assert_eq!(missing.status, 404);
    assert_eq!(missing.header("cache-control"), STORED);
    assert!(missing.text().contains("notes/gone.ts"), "{missing:?}");
    for path in [
        "notes/read.md",
        "notes/none",
        "notes/png",
        "notes/v1.ts/json",
        "css",
        ".tx/config.json",
        "notes/.hidden/x.ts",
        "notes/../notes/a.ts",
        "notes/%2e%2e/notes/a.ts",
        "notes%2Fa.ts",
        "notes%5Ca.ts",
        "notes/a%00.ts",
        "notes//a.ts",
        "/notes/a.ts",
        "notes/",
        "notes",
        "",
    ] {
        assert_eq!(get(path).status, 404, "{path}");
    }
    for target in [
        "/-/m/tools/live/notes/a.ts".to_owned(),
        "/-/m/tools/HEAD/notes/a.ts".to_owned(),
        format!("/-/m/tools/{}/notes/a.ts", "0".repeat(40)),
        format!("/-/m/standard/{commit}/plugins/web/index.ts"),
        format!("/-/m/gone/{commit}/notes/a.ts"),
    ] {
        assert_eq!(web.get(&target).status, 404, "{target}");
    }
}

#[test]
fn an_earlier_commit_is_served_after_an_update_and_one_never_installed_is_not() {
    let (sandbox, _) = Sandbox::with_web();
    let author = sandbox.path("tools");
    let publish = |text: &str| {
        let manifest = format!(r#"{{"plugins": [{FACE}]}}"#);
        Sandbox::files(
            &author,
            &[
                (".tx/config.json", manifest.as_str()),
                ("notes/face.tsx", text),
            ],
        );
        committed(&author)
    };
    let first = publish("export const at = 1;\n");
    git(&author, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", author.display());
    let added = sandbox.run(&["marketplace", "add", "--approve", &url]);
    assert_eq!(added.code, Some(0), "{added:?}");
    let second = publish("export const at = 2;\n");
    let updated = sandbox.run(&["update", "tools"]);
    assert!(updated.out.contains("tools: updated to "), "{updated:?}");
    let third = publish("export const at = 3;\n");
    let web = Web::local(sandbox);
    let get = |commit: &str| web.get(&format!("/-/m/tools/{commit}/notes/face.tsx"));
    assert_eq!(get(&first).text(), "export const at = 1;\n");
    assert_eq!(get(&first).header("cache-control"), IMMUTABLE);
    assert_eq!(get(&second).text(), "export const at = 2;\n");
    assert_eq!(get(&third).status, 404);
}

#[test]
fn a_live_file_is_served_as_it_is_now() {
    let (sandbox, _) = Sandbox::with_web();
    let author = sandbox.path("mine");
    let manifest = format!(r#"{{"plugins": [{FACE}]}}"#);
    let write = |text: &str| Sandbox::files(&author, &[("notes/face.tsx", text)]);
    write("export const at = 1;\n");
    Sandbox::files(&author, &[(".tx/config.json", &manifest)]);
    let link = sandbox.data().join("tx/marketplaces/mine");
    symlink(&author, link).expect("a live marketplace");
    let web = Web::local(sandbox);
    for text in ["export const at = 1;\n", "export const at = 2;\n"] {
        write(text);
        let reply = web.get("/-/m/mine/live/notes/face.tsx");
        assert_eq!((reply.status, reply.text().as_str()), (200, text));
        assert_eq!(reply.header("cache-control"), STORED);
    }
    let commit = format!("/-/m/mine/{}/notes/face.tsx", "0".repeat(40));
    assert_eq!(web.get(&commit).status, 404);
}

#[test]
fn react_and_the_shell_are_served_as_they_were_when_the_command_started() {
    let (sandbox, commit) = Sandbox::with_web();
    let web = Web::local(sandbox);
    let record = fs::read(vendored().join("react/vendor.json")).expect("the record");
    let record: Value = serde_json::from_slice(&record).expect("JSON");
    let modules = record["modules"].as_array().expect("the modules").iter();
    let mut files: Vec<_> = modules
        .map(|module| (module["file"].as_str().expect("a file"), SCRIPT))
        .collect();
    files.push(("react/LICENSE", "text/plain; charset=utf-8"));
    let root = web.sandbox.data().join("tx/marketplaces/standard");
    fs::write(root.join("plugins/web/react/react.js"), "changed").expect("a new React");
    fs::write(root.join("plugins/web/shell/path.ts"), "changed").expect("a new shell");
    let next = committed(&root);
    for (file, kind) in files {
        let reply = web.get(&format!("/-/shell/{commit}/{file}"));
        let expected = fs::read(vendored().join(file)).expect("the file");
        assert_eq!((reply.status, reply.body == expected), (200, true));
        assert_eq!(reply.header("content-type"), Some(kind), "{file}");
        assert_eq!(reply.header("cache-control"), IMMUTABLE, "{file}");
    }
    for (file, kind, said) in [
        (
            "shell/path.ts",
            SCRIPT,
            "export { address, addressed, parts };",
        ),
        ("shell/main.tsx", SCRIPT, "from \"react/jsx-runtime\""),
        (
            "shell/shell.css",
            "text/css; charset=utf-8",
            "color-scheme: dark;",
        ),
    ] {
        let reply = web.get(&format!("/-/shell/{commit}/{file}"));
        assert!(reply.text().contains(said), "{file}: {reply:?}");
        assert_eq!(reply.header("content-type"), Some(kind), "{file}");
        assert_eq!(reply.header("cache-control"), IMMUTABLE, "{file}");
    }
    for target in [
        format!("/-/shell/{commit}/shell/tsconfig.json"),
        format!("/-/shell/{next}/react/react.js"),
        "/-/shell/live/react/react.js".to_owned(),
        format!("/-/shell/{commit}/react/vendor.json"),
        format!("/-/shell/{commit}/index.ts"),
        format!("/-/shell/{commit}"),
        "/-/shell".to_owned(),
    ] {
        assert_eq!(web.get(&target).status, 404, "{target}");
    }
}

#[test]
fn a_web_whose_files_cannot_be_read_does_not_start() {
    let (sandbox, _) = Sandbox::with_web();
    let root = sandbox.data().join("tx/marketplaces/standard");
    let refused = |file: &str| {
        committed(&root);
        let ran = sandbox.run(&["web", "--listen", "127.0.0.1:0"]);
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
        assert!(
            ran.err
                .starts_with("tx web: the files of web cannot be read: ")
                && ran.err.contains(file),
            "{ran:?}"
        );
    };
    let kept = root.join("plugins/web/shell/routes.ts");
    let source = fs::read(&kept).expect("a file of the shell");
    fs::write(&kept, "const = 1;\n").expect("a file that does not parse");
    refused("plugins/web/shell/routes.ts:1:");
    fs::write(&kept, source).expect("the file is back");
    fs::remove_file(root.join("plugins/web/react/scheduler.js")).expect("a file is removed");
    refused("plugins/web/react/scheduler.js");
    let ran = sandbox.run(&["web", "--listen", "localhost:80"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
    assert!(ran.err.contains("an IP address and a port"), "{ran:?}");
}

const HASHING: &str = "import { base64, digest } from \"./sha256.ts\";\n\ntx.command(({ args, out }) => {\n  for (const text of args) {\n    const bytes = Uint8Array.from(text, (character) => character.charCodeAt(0));\n    const hex = Array.from(digest(bytes), (byte) => byte.toString(16).padStart(2, \"0\"));\n    out(`${hex.join(\"\")} ${base64(bytes)}\\n`);\n  }\n});\n";

#[test]
fn sha_256_and_base64_agree_with_the_published_vectors() {
    let sandbox = Sandbox::new();
    let source = fs::read_to_string(vendored().join("sha256.ts")).expect("the source");
    sandbox.marketplace(
        "tools",
        &plugin("hash", "hash.ts"),
        &[("hash.ts", HASHING), ("sha256.ts", &source)],
    );
    let vectors = [
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1",
        ),
    ];
    let ran = sandbox.run(&[&["hash"], &vectors.map(|(text, _)| text)[..]].concat());
    let hashed: Vec<_> = ran
        .out
        .lines()
        .filter_map(|line| line.split(' ').next())
        .collect();
    assert_eq!(hashed, vectors.map(|(_, hash)| hash), "{ran:?}");
    let encoded = [
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
        ("~~?>", "fn4/Pg=="),
        ("\u{b}\u{f}>~", "Cw8+fg=="),
    ];
    let ran = sandbox.run(&[&["hash"], &encoded.map(|(text, _)| text)[..]].concat());
    let shown: Vec<_> = ran
        .out
        .lines()
        .filter_map(|line| line.split(' ').nth(1))
        .collect();
    assert_eq!(shown, encoded.map(|(_, text)| text), "{ran:?}");
    let lengths = [55, 56, 63, 64].map(|length| "a".repeat(length));
    let ran = sandbox.run(&[&["hash"], &lengths.each_ref().map(String::as_str)[..]].concat());
    let hashed: Vec<_> = ran
        .out
        .lines()
        .filter_map(|line| line.split(' ').next())
        .collect();
    assert_eq!(hashed, LENGTHS, "{ran:?}");
}

const LENGTHS: [&str; 4] = [
    "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
    "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
    "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
    "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
];

pub fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").expect("text takes more text");
        text
    })
}

const SIGNING: &str = "import { hexadecimal, hmac } from \"./sha256.ts\";\n\nconst bytes = (hex: string): Uint8Array =>\n  Uint8Array.from(hex.match(/../gu) ?? [], (pair) => Number.parseInt(pair, 16));\n\ntx.command(({ args: [step = \"\", key = \"\", hex = \"\"], out }) => {\n  const [mac, data] = [hmac(bytes(key)), bytes(hex)];\n  for (let at = 0; at < data.length; at += Number(step)) {\n    mac.add(data.subarray(at, at + Number(step)));\n  }\n  out(hexadecimal(mac.end()));\n});\n";

#[test]
fn hmac_sha_256_agrees_with_the_published_vectors_however_the_message_is_divided() {
    let sandbox = Sandbox::new();
    let source = fs::read_to_string(vendored().join("sha256.ts")).expect("the source");
    sandbox.marketplace(
        "tools",
        &plugin("sign", "sign.ts"),
        &[("sign.ts", SIGNING), ("sha256.ts", &source)],
    );
    let counted: Vec<u8> = (1..=25).collect();
    for (key, message, code) in [
        (
            vec![0x0b; 20],
            b"Hi There".to_vec(),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        ),
        (
            b"Jefe".to_vec(),
            b"what do ya want for nothing?".to_vec(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        ),
        (
            vec![0xaa; 20],
            vec![0xdd; 50],
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
        ),
        (
            counted,
            vec![0xcd; 50],
            "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
        ),
        (
            vec![0x0c; 20],
            b"Test With Truncation".to_vec(),
            "a3b6167473100ee06e0c796c2955552b",
        ),
        (
            vec![0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
        ),
        (
            vec![0xaa; 131],
            b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
            "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
        ),
    ] {
        for step in ["1", "7", "63", "64", "65", "200"] {
            let ran = sandbox.run(&["sign", step, &hexadecimal(&key), &hexadecimal(&message)]);
            assert!(ran.out.starts_with(code), "{step} {code}: {ran:?}");
            assert_eq!(ran.out.trim_end().len(), 64, "{ran:?}");
        }
    }
}
