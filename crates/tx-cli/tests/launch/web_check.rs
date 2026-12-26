use std::{fs, os::unix::fs::symlink, path::Path};

use serde_json::{Value, json};

use crate::{
    support::Sandbox,
    web::{Reply, Web, committed},
};

const PROVIDES: &str = r#""provides": {"version": "1.0.0"}"#;
const FACE: &str = r#"{"name": "notes", "web": "notes/face.tsx", "uses": {"widgets": "^1.0.0", "tool": "^1.0.0"}, "webUses": {"lamp": "^1.0.0"}}"#;

fn checked(web: &Web, plugin: &str) -> (Reply, Value) {
    let reply = web.get(&format!("/-/check/{plugin}"));
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    let found = serde_json::from_slice(&reply.body).expect("JSON");
    (reply, found)
}

fn live(sandbox: &Sandbox, root: &Path) {
    let link = sandbox.data().join("tx/marketplaces/tools");
    symlink(root, link).expect("a live marketplace");
    sandbox.approved("tools");
}

fn library(sandbox: &Sandbox) {
    let manifest = format!(
        r#"{{"name": "base", "web": "base/base.ts", {PROVIDES}}},
           {{"name": "widgets", "web": "widgets.ts", "uses": {{"base": "^1.0.0"}}, {PROVIDES}}},
           {{"name": "tool", "entry": "tool.ts", {PROVIDES}}},
           {{"name": "lamp", "entry": "tool.ts", {PROVIDES}}},
           {{"name": "spare", "web": "spare.ts", {PROVIDES}}},
           {{"name": "faulty", "web": "faulty.ts", {PROVIDES}}}"#
    );
    sandbox.cloned(
        "library",
        &manifest,
        &[
            ("base/base.ts", "import \"../widgets.ts\";\n"),
            ("widgets.ts", "import \"tx:base\";\nexport {};\n"),
            ("tool.ts", ""),
            ("spare.ts", "const = 1;\n"),
            ("faulty.ts", "import \"tx:spare\";\n"),
        ],
    );
    sandbox.approved("library");
}

type Case = (&'static str, &'static str, u32, u32, &'static str);

const MODULE: &str = "notes/face.tsx";
const PROBLEMS: &[Case] = &[
    (
        "import \"./data.json\";\nimport \"./marked.json\";\nimport \"./bad.json\";\n",
        MODULE,
        3,
        8,
        "notes/bad.json is not valid JSON",
    ),
    (
        "import logo from \"./logo.svg\";\nexport default logo;\n",
        MODULE,
        1,
        18,
        "a browser cannot import notes/logo.svg as a module; use its address instead",
    ),
    (
        "import \"./data.json\";\nimport \"./face.woff2\";\n",
        MODULE,
        2,
        8,
        "a browser cannot import notes/face.woff2 as a module",
    ),
    (
        "import \"./gone.png\";\n",
        MODULE,
        1,
        8,
        "does not resolve to a file",
    ),
    (
        "import \"./fine.ts\";\nimport \"./[a]%20b%25.ts\";\n",
        "notes/bad.ts",
        2,
        14,
        "",
    ),
    (
        "\n  import \"./gone.ts\";\n",
        MODULE,
        2,
        10,
        "notes/gone.ts",
    ),
    (
        "import \"./fi\\tne.ts?a\";\nexport * from \"../notes/%2E/deep.ts#b\";\n",
        "notes/deep.ts",
        1,
        8,
        "notes/gone.ts",
    ),
    (
        "import \"./deep.ts\";\nimport \"./bad.ts\";\n",
        "notes/deep.ts",
        1,
        8,
        "notes/gone.ts",
    ),
    (
        "import \"lodash\";\nimport \"./bad.ts\";\n",
        MODULE,
        1,
        8,
        "the page does not offer \"lodash\"",
    ),
    (
        "import \"//example.com/a.js\";\n",
        MODULE,
        1,
        8,
        "the page does not offer \"//example.com/a.js\"",
    ),
    (
        "import \"tx:spare\";\n",
        MODULE,
        1,
        8,
        "the page does not offer \"tx:spare\"; declare spare in the uses or webUses of notes",
    ),
    (
        "import \"tx:tool\";\n",
        MODULE,
        1,
        8,
        "the page does not offer \"tx:tool\", because tool has no face",
    ),
    (
        "import \"tx:lamp\";\n",
        MODULE,
        1,
        8,
        "the page does not offer \"tx:lamp\", because lamp has no face",
    ),
    (
        "import \"tx:notes\";\n",
        MODULE,
        1,
        8,
        "notes has to import its own files by relative path, not as \"tx:notes\"",
    ),
    (
        "import \"./data.json\";\nimport \"./gone.json\";\n",
        MODULE,
        2,
        8,
        "notes/gone.json",
    ),
    (
        "import \"./read.md\";\n",
        MODULE,
        1,
        8,
        "files of this kind are not served",
    ),
    (
        "import \"/\";\n",
        MODULE,
        1,
        8,
        "tx web serves no file at /",
    ),
    (
        "import \"../../../gone/live/a.ts\";\n",
        MODULE,
        1,
        8,
        "no marketplace with a served face has a.ts",
    ),
];

#[test]
fn a_check_finds_the_first_problem_of_a_face_and_where_it_is() {
    let (sandbox, _) = Sandbox::with_web();
    library(&sandbox);
    let root = sandbox.path("tools");
    let manifest = format!(r#"{{"plugins": [{FACE}]}}"#);
    let write = |text: &str| {
        Sandbox::files(
            &root,
            &[
                (".tx/config.json", &manifest),
                ("notes/face.tsx", text),
                ("notes/[a] b%.ts", "import \"./bad.ts\";\n"),
                ("notes/bad.ts", "export const a = 1;\nexport const = 2;\n"),
                (
                    "notes/fine.ts",
                    "import \"./face.tsx\";\nexport const b = 1;\n",
                ),
                ("notes/data.json", "{\"caf\u{e9}\": \"\u{1f600}\"}"),
                ("notes/marked.json", "\u{feff}[]"),
                ("notes/bad.json", "{\"a\": 1,}"),
                ("notes/read.md", ""),
                ("notes/logo.svg", ""),
                ("notes/face.woff2", ""),
                ("notes/deep.ts", "import \"./gone.ts\";\n"),
            ],
        );
    };
    write("export default 1;\n");
    live(&sandbox, &root);
    let web = Web::local(sandbox);
    for (text, file, line, column, said) in PROBLEMS {
        write(text);
        let (reply, found) = checked(&web, "notes");
        assert_eq!(reply.status, 200, "{text}");
        assert_eq!(found["updated"], false, "{text}");
        let problem = &found["problem"];
        assert_eq!(
            *problem,
            json!({
                "problem": problem["problem"],
                "marketplace": "tools",
                "file": file,
                "line": line,
                "column": column,
            }),
            "{text}"
        );
        let told = problem["problem"].as_str().expect("a text");
        assert!(told.contains(*said) && !told.is_empty(), "{text}: {told}");
    }
    write(
        "/** @jsxImportSource other */\nimport type { A } from \"gone\";\nexport default () => <b />;\n",
    );
    assert_eq!(
        checked(&web, "notes").1["problem"],
        json!({
            "problem": "the page does not offer \"other/jsx-runtime\"",
            "marketplace": "tools",
            "file": MODULE,
        })
    );
}

#[test]
fn a_check_follows_providers_in_turn_and_modules_that_import_each_other() {
    let (sandbox, _) = Sandbox::with_web();
    library(&sandbox);
    let commit = sandbox.cloned(
        "tools",
        r#"{"name": "notes", "web": "face.tsx", "uses": {"widgets": "^1.0.0"}},
           {"name": "blamed", "web": "blamed.ts", "uses": {"faulty": "^1.0.0"}},
           {"name": "broken", "web": "broken.ts", "uses": {"faulty": "^1.0.0", "spare": "^1.0.0"}}"#,
        &[
            (
                "face.tsx",
                "import \"react\";\nimport \"tx:web\";\nimport \"tx:base\";\nimport \"tx:widgets\";\nimport \"./face.tsx\";\nimport \"/-/shell/any/react/react.js\";\nimport(\"./gone.ts\");\nexport default () => <b />;\n",
            ),
            ("blamed.ts", "import \"tx:faulty\";\n"),
            ("broken.ts", "import \"tx:faulty\";\n"),
        ],
    );
    sandbox.approved("tools");
    let web = Web::local(sandbox);
    assert_eq!(web.page("/notes").status, 200, "{commit}");
    assert_eq!(checked(&web, "notes").1, json!({ "updated": false }));
    assert_eq!(
        checked(&web, "blamed").1["problem"],
        json!({
            "problem": "the page does not offer \"tx:spare\"; declare spare in the uses of faulty",
            "marketplace": "library",
            "file": "faulty.ts",
            "line": 1,
            "column": 8,
        })
    );
    let broken = &checked(&web, "broken").1["problem"];
    assert_eq!(broken["marketplace"], "library", "{broken}");
    assert_eq!(broken["file"], "spare.ts", "{broken}");
    assert_eq!(broken["line"], 1, "{broken}");
}

#[test]
fn a_check_says_that_a_face_is_not_served_and_that_web_was_updated() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned(
        "tools",
        r#"{"name": "secret", "web": "face.ts", "capabilities": {"fetch": true}}"#,
        &[("face.ts", "export default 1;\n")],
    );
    let web = Web::local(sandbox);
    let (reply, found) = checked(&web, "secret");
    assert_eq!((reply.status, &found["updated"]), (403, &json!(false)));
    let told = found["problem"]["problem"].as_str().expect("a text");
    assert!(told.contains("tx marketplace approve tools"), "{found}");
    let (reply, found) = checked(&web, "gone");
    assert_eq!(reply.status, 404);
    assert_eq!(
        found["problem"],
        json!({ "problem": "No plugin named gone has a face." })
    );
    for target in ["/-/check", "/-/check/secret/more", "/-/check/secret/"] {
        assert_eq!(web.get(target).status, 404, "{target}");
    }
    web.sandbox.approved("tools");
    web.until("/-/check/secret", |reply| {
        reply.text() == r#"{"updated":false}"#
    });
    let root = web.sandbox.data().join("tx/marketplaces/standard");
    fs::write(root.join("plugins/web/host.ts"), "changed").expect("a new web");
    committed(&root);
    web.until("/-/check/secret", |reply| {
        reply.text() == r#"{"updated":true}"#
    });
    fs::remove_dir_all(root).expect("web is removed");
    web.until("/-/check/secret", |reply| {
        reply.text() == r#"{"updated":false}"#
    });
}

const MOST: usize = 1000;

#[test]
fn a_check_reads_a_bounded_number_of_files() {
    let (sandbox, _) = Sandbox::with_web();
    let files: Vec<_> = (0..=MOST)
        .map(|index| {
            let next = index + 1;
            (
                format!("f{index}.js"),
                format!("import \"./f{next}.js\";\n"),
            )
        })
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let manifest =
        r#"{"plugins": [{"name": "within", "web": "f2.js"}, {"name": "beyond", "web": "f1.js"}]}"#;
    let root = sandbox.path("tools");
    Sandbox::files(&root, &files);
    Sandbox::files(&root, &[(".tx/config.json", manifest)]);
    live(&sandbox, &root);
    let web = Web::local(sandbox);
    let within = &checked(&web, "within").1["problem"];
    assert_eq!(within["file"], format!("f{MOST}.js"), "{within}");
    assert_eq!(checked(&web, "beyond").1, json!({ "updated": false }));
}

#[test]
fn a_check_reads_no_module_the_server_refuses() {
    let (sandbox, _) = Sandbox::with_web();
    let root = sandbox.path("tools");
    let manifest = format!(
        r#"{{"plugins": [
            {{"name": "hidden", "web": ".hidden/face.ts"}},
            {{"name": "slashed", "web": "a\\b.ts", {PROVIDES}}},
            {{"name": "user", "web": "user.ts", "uses": {{"slashed": "^1.0.0"}}}}
        ]}}"#
    );
    Sandbox::files(
        &root,
        &[
            (".tx/config.json", &manifest),
            (".hidden/face.ts", "const = 1;\n"),
            ("a\\b.ts", "const = 1;\n"),
            ("user.ts", "import \"tx:slashed\";\n"),
        ],
    );
    live(&sandbox, &root);
    let web = Web::local(sandbox);
    for (plugin, address, file) in [
        (
            "hidden",
            "/-/m/tools/live/.hidden/face.ts",
            ".hidden/face.ts",
        ),
        ("slashed", "/-/m/tools/live/a%5Cb.ts", "a\\b.ts"),
        ("user", "/-/m/tools/live/a%5Cb.ts", "user.ts"),
    ] {
        assert_eq!(web.get(address).status, 404, "{address}");
        let problem = &checked(&web, plugin).1["problem"];
        assert_eq!(
            problem["problem"],
            format!("tx web serves no file at {address}")
        );
        assert_eq!(problem["file"], file, "{problem}");
    }
}

#[test]
fn a_check_names_the_plugin_whose_file_has_the_import() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned(
        "tools",
        &format!(
            r#"{{"name": "notes", "web": "notes.ts", "uses": {{"kit": "^1.0.0"}}}},
               {{"name": "kit", "web": "./kit/kit.ts", {PROVIDES}}}"#
        ),
        &[
            ("notes.ts", "import \"./kit/kit.ts\";\n"),
            ("kit/kit.ts", "import \"./part.ts\";\n"),
            ("kit/part.ts", "import \"tx:gone\";\n"),
        ],
    );
    sandbox.approved("tools");
    let web = Web::local(sandbox);
    assert_eq!(
        checked(&web, "notes").1["problem"],
        json!({
            "problem": "the page does not offer \"tx:gone\"; declare gone in the uses of kit",
            "marketplace": "tools",
            "file": "kit/part.ts",
            "line": 1,
            "column": 8,
        })
    );
}
