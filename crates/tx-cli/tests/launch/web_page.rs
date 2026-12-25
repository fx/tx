use std::fs;

use serde_json::{Value, json};

use crate::{
    support::{Sandbox, plugin},
    web::{IMPORT_MAP, Web, vendored},
};

const PAGE: &str = "<script type=\"application/json\" id=\"tx-page\">";

#[test]
fn the_page_offers_react_and_the_faces_its_plugin_uses_and_lists_their_style_sheets() {
    let (sandbox, shell) = Sandbox::with_web();
    let provides = r#""provides": {"version": "1.0.0"}"#;
    let library = sandbox.cloned(
        "library",
        &format!(
            r#"{{"name": "base", "web": {{"module": "./x/../a+b</script>\u00e9?.ts", "styles": ["shared.css", "base\t\n\r #1.css"]}}, {provides}}},
               {{"name": "widgets", "web": {{"module": "widgets.ts", "styles": ["widgets.css"]}}, "uses": {{"base": "^1.0.0", "tool": "^1.0.0"}}, {provides}}},
               {{"name": "tool", "entry": "tool.ts", "capabilities": {{"fetch": true, "browse": true}}, {provides}}},
               {{"name": "unused", "web": "widgets.ts", {provides}}}"#
        ),
        &[
            ("a+b</script>\u{e9}?.ts", ""),
            ("widgets.ts", ""),
            ("tool.ts", ""),
            ("x/tool.ts", ""),
            ("shared.css", ""),
            ("base\t\n\r #1.css", ""),
            ("widgets.css", ""),
        ],
    );
    let tools = sandbox.cloned(
        "tools",
        r#"{"name": "notes", "web": {"module": "notes.ts", "styles": ["notes.css"]}, "uses": {"widgets": "^1.0.0", "base": "^1.0.0"}, "capabilities": {"storage": true, "clipboard": true, "audio": true}}"#,
        &[("notes.ts", ""), ("notes.css", "")],
    );
    sandbox.approved("library");
    sandbox.approved("tools");
    let web = Web::local(sandbox);
    let reply = web.page("/notes/a/b?c");
    assert_eq!(reply.status, 200, "{reply:?}");
    let map = reply.script(IMPORT_MAP);
    assert!(map.is_ascii() && !map.contains('<'), "{map}");
    let module = "a+b</script>\u{e9}%3F.ts";
    let own = |path: &str| format!("/-/shell/{shell}/{path}");
    let offered = |path: &str| format!("/-/m/library/{library}/{path}");
    assert_eq!(
        serde_json::from_str::<Value>(&map).expect("JSON"),
        json!({ "imports": {
            "react": own("react/react.js"),
            "react/jsx-runtime": own("react/jsx-runtime.js"),
            "react-dom": own("react/react-dom.js"),
            "react-dom/client": own("react/react-dom-client.js"),
            "tx:web": own("shell/web.tsx"),
            "tx:base": offered(module),
            "tx:widgets": offered("widgets.ts"),
        } })
    );
    let page = reply.script(PAGE);
    assert_eq!(
        serde_json::from_str::<Value>(&page).expect("JSON"),
        json!({
            "marketplace": "tools",
            "plugin": "notes",
            "module": format!("/-/m/tools/{tools}/notes.ts"),
            "version": env!("CARGO_PKG_VERSION"),
            "capabilities": ["clipboard", "fetch", "storage"],
            "styles": [
                own("shell/shell.css"),
                offered("shared.css"),
                offered("base%09%0A%0D %231.css"),
                offered("widgets.css"),
                format!("/-/m/tools/{tools}/notes.css"),
            ],
        })
    );
    let policy = reply
        .header("content-security-policy")
        .expect("a policy")
        .to_owned();
    let allowed = format!("script-src 'self' 'sha256-{}';", reply.map_hash());
    assert!(policy.contains(&allowed), "{policy}");
    let text = reply.text();
    assert!(text.contains(&format!(
        "<script type=\"module\" src=\"{}\">",
        own("shell/main.tsx")
    )));
    assert_eq!(text.matches("</script>").count(), 3, "{text}");
    for path in [
        own("shell/main.tsx"),
        offered("widgets.css"),
        offered("a+b%3C%2Fscript%3E%C3%A9%3F.ts"),
        offered("a+b%3C/script%3E%C3%A9%3F.ts"),
    ] {
        let status = if path.contains("%2F") { 404 } else { 200 };
        assert_eq!(web.get(&path).status, status, "{path}");
    }
}

#[test]
fn what_is_installed_is_listed_as_the_host_lists_it() {
    let (sandbox, _) = Sandbox::with_web();
    let manifest = r#"{"name": "lister", "entry": "lister.ts", "capabilities": {"plugins": true}}"#;
    let command = "tx.command(async ({ out }) => out(JSON.stringify(await tx.plugins.list())));\n";
    sandbox.cloned("lists", manifest, &[("lister.ts", command)]);
    sandbox.approved("lists");
    sandbox.cloned(
        "tools",
        r#"{"name": "notes", "web": "face.ts", "description": ""},
           {"name": "lister", "web": "face.ts"},
           {"name": "clock", "web": "face.ts", "entry": "face.ts", "description": "Tells <time>"},
           {"name": "withheld", "entry": "face.ts", "capabilities": {"browse": true}}"#,
        &[("face.ts", "")],
    );
    sandbox.raw_marketplace(
        "ahead",
        r#"{"tx": "^99.0.0", "plugins": [{"name": "early", "web": "face.ts"}, {"name": "notes", "web": "face.ts"}]}"#,
        &[("face.ts", "")],
    );
    let web = Web::local(sandbox);
    let reply = web.get("/-/plugins");
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    let ran = web.sandbox.run(&["lister"]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    let listed: Value = serde_json::from_str(&reply.text()).expect("JSON");
    assert_eq!(
        listed,
        serde_json::from_str::<Value>(&ran.out).expect("JSON")
    );
    assert_eq!(
        listed,
        json!([
            { "name": "lister", "marketplace": "lists", "entry": true },
            { "name": "web", "marketplace": "standard", "entry": true },
            { "name": "notes", "marketplace": "tools", "description": "", "entry": false },
            { "name": "clock", "marketplace": "tools", "description": "Tells <time>", "entry": true },
            { "name": "withheld", "marketplace": "tools", "entry": true },
        ])
    );
    assert_eq!(web.get("/-/plugins/notes").status, 404);
}

const ADDRESSES: &str = "import { address, addressed } from \"./path.ts\";\n\ntx.command(({ args: [path = \"\", ...args], out }) => {\n  if (args.length > 0) {\n    out(address(args, path));\n  } else {\n    out(JSON.stringify(addressed(path)));\n  }\n});\n";

#[test]
fn an_address_and_its_arguments_are_inverses() {
    let sandbox = Sandbox::new();
    let [path, indexed] = ["path.ts", "indexed.ts"]
        .map(|name| fs::read_to_string(vendored().join("shell").join(name)).expect("the source"));
    sandbox.marketplace(
        "tools",
        &plugin("address", "said.ts"),
        &[
            ("said.ts", ADDRESSES),
            ("path.ts", &path),
            ("indexed.ts", &indexed),
        ],
    );
    let run = |args: &[&str]| {
        let ran = sandbox.run(&[&["address"], args].concat());
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
        ran.out
    };
    for (path, args) in [
        ("/notes", json!([])),
        ("/notes/", json!([])),
        ("/%6Eotes//", json!([""])),
        ("/notes///", json!(["", ""])),
        ("/notes//x", json!(["", "x"])),
        ("/notes/tag/a%2Fb/", json!(["tag", "a/b"])),
        (
            "/notes/caf\u{e9}/%F0%9F%98%80",
            json!(["caf\u{e9}", "\u{1f600}"]),
        ),
    ] {
        let decoded: Value = serde_json::from_str(&run(&[path])).expect("JSON");
        assert_eq!(
            decoded,
            json!({ "plugin": "notes", "args": args }),
            "{path}"
        );
    }
    for args in [
        &[""][..],
        &["", ""],
        &["", "x", ""],
        &["a/b", "%2F", "?#&\\", "caf\u{e9} \u{1f600}", "..."],
    ] {
        let path = run(&[&["notes"], args].concat());
        assert!(path.is_ascii(), "{path}");
        let decoded: Value = serde_json::from_str(&run(&[&path])).expect("JSON");
        assert_eq!(
            decoded,
            json!({ "plugin": "notes", "args": args }),
            "{path}"
        );
    }
    for argument in [".", ".."] {
        let ran = sandbox.run(&["address", "notes", argument]);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert!(ran.err.contains("no address can carry"), "{ran:?}");
    }
}
