use std::{
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::json;

use crate::fixtures::write;

pub const VIOLATIONS: &str = "globalThis.violations = []; addEventListener(\"securitypolicyviolation\", ({ effectiveDirective, blockedURI }) => { violations.push(`${effectiveDirective} ${blockedURI}`); });";
pub const INTERCEPTED: &str = "globalThis.intercepted = 0; { const { intercept } = NavigateEvent.prototype; NavigateEvent.prototype.intercept = function (options) { intercepted += 1; intercept.call(this, options); }; }";
pub const CONCEALABLE: &str = "{ let hidden = false; Object.defineProperties(Document.prototype, { hidden: { get: () => hidden }, visibilityState: { get: () => hidden ? \"hidden\" : \"visible\" } }); globalThis.conceal = (given) => { hidden = given; document.dispatchEvent(new Event(\"visibilitychange\")); }; }";
pub const STREAMS: &str = "{ const made = []; globalThis.EventSource = class extends EventSource { constructor(address) { super(globalThis.elsewhere ?? address); made.push(this); this.addEventListener(\"message\", ({ data }) => { globalThis.heard = data; }); } }; globalThis.streams = () => made.map(({ readyState }) => readyState); }";
pub const CLOCK: &str = "{ const [set, clear, now] = [setTimeout, clearTimeout, performance.now.bind(performance)]; const waiting = new Map(); let [skew, next] = [0, -1]; performance.now = () => now() + skew; globalThis.setTimeout = (run, ms = 0, ...given) => { if (ms < 1000) { return set(run, ms, ...given); } next -= 1; waiting.set(next, { run: () => run(...given), left: ms }); return next; }; globalThis.clearTimeout = (id) => { waiting.delete(id); clear(id); }; globalThis.waits = () => [...waiting.values()].map(({ left }) => left); globalThis.advance = (ms) => { skew += ms; for (const [id, timer] of [...waiting]) { timer.left -= ms; if (timer.left <= 0) { waiting.delete(id); timer.run(); } } }; }";
pub const SHOWN: &str = "document.querySelector(\"#tx-root\")?.innerText ?? null";
pub const AWKWARD: &str = "base/[id] a+b,'(c)^|~;=@$&!%41#?\t\u{e9}\u{1f600}.ts";
const AWKWARD_SPECIFIER: &str = "../base/[id] a+b,'(c)^|~;=@$&!%2541%23%3F%09\u{e9}\u{1f600}.ts";

const BASE: &str = r#"import * as React from "react";
export const react = React;
export const made = {};
"#;

const WIDGETS: &str = r#"import { made, react } from "tx:base";
import * as React from "react";
export const agreed: boolean = react === React;
export const base = made;
export const Counter = ({ label }: { label: string }) => {
  const [count, setCount] = React.useState(0);
  return <button className="probe" onClick={() => setCount(count + 1)}>{label} {count}</button>;
};
"#;

const NOTES: &str = r#"import { agreed, base, Counter } from "tx:widgets";
import * as offered from "tx:base";
import * as near from "SPECIFIER";
Object.assign(globalThis, { seen: { agreed, same: near === offered && near.made === base } });
export default () => {
  const probe = getComputedStyle(document.documentElement).getPropertyValue("--probe");
  return <><Counter label="count" /><i>{probe}</i></>;
};
"#;

const MIRROR: &str = r#"import { memo } from "react";
import { href, navigate, pages } from "tx:web";
Object.assign(globalThis, { href, navigate, pages });
export default memo(({ args }: { args: readonly string[] }) => (
  <output>{JSON.stringify(args)}{location.search}</output>
));
"#;

const ROUTED: &str = r#"import { type ComponentType } from "react";
import { href, navigate, pages } from "tx:web";
type Params = Readonly<Record<string, string>>;
Object.assign(globalThis, { navigate, pages });
const page = (name: string): ComponentType<{ args: readonly string[]; params: Params }> =>
  ({ args, params }) => <>{name} {JSON.stringify(params)} {args.length}</>;
const List = () => (
  <div style={{ height: 5000, paddingTop: 2000 }}>
    <a id="new" href={href(["new"])}>list</a>
  </div>
);
export default pages({
  ":id": page("item"),
  "": List,
  ":id/edit": page("edit"),
  "tag/:name": page("tag"),
  ":a/:b": page("two"),
  "new": page("create"),
  "tag/": page("untagged"),
  "tall/:row": () => <div style={{ height: 5000 }}>tall</div>,
});
"#;

const LINKS: &str = r##"import { href } from "tx:web";
export default ({ args }: { args: readonly string[] }) => (
  <>
    <p id="at">{args.join()}</p>
    <a id="path" href={href(["a b"])}><b>path</b></a>
    <a id="encoded" href="/%6cinks/x">encoded</a>
    <a id="query" href="?q=1">query</a>
    <a id="emptied" href="?">emptied</a>
    <a id="hash" href="#at">hash</a>
    <a id="other" href="/mirror">other</a>
    <a id="longer" href="/linkster">longer</a>
    <a id="server" href="/-/shell">server</a>
    <a id="malformed" href="/links/%zz">malformed</a>
    <a id="origin" href="http://localhost:1/links/x">origin</a>
    <a id="mail" href="mailto:a@example.com">mail</a>
    <a id="target" href="/links/x" target="_self">target</a>
    <a id="download" href="/links/x" download="x">download</a>
    <a id="none">none</a>
    <p onClick={(event) => event.stopPropagation()}><a id="stopped" href={href(["stopped"])}>stopped</a></p>
    <a id="assigned" href="/links/x" onClick={(event) => { location.assign("/links/x"); event.preventDefault(); }}>assigned</a>
    <a id="pushed" href="/links/x" onClick={(event) => { history.pushState(null, "", "/links/x"); event.preventDefault(); }}>pushed</a>
    <svg><a id="drawn" href="/links/x"><text>drawn</text></a></svg>
    <form action="/links/x"><button id="sent">sent</button></form>
    <a id="kept" href="/links/x" onClick={(event) => event.preventDefault()}>kept</a>
    <button id="button">button</button>
  </>
);
"##;

const BROKEN: &str = r#"const Inner = ({ why }: { why: string }) => {
  throw new Error(why);
};
const Outer = () => <section><Inner why="no <b>luck</b>" /></section>;
export default ({ args: [first] }: { args: readonly string[] }) => {
  if (first === "odd") {
    throw Object.create(null);
  }
  return first === "fine" ? <a id="bad" href="/broken/bad">fine</a> : <Outer />;
};
"#;

const MOUNTED: &str = r#"export default () => {
  Object.assign(globalThis, { mounted: true });
  return "mounted";
};
"#;

pub fn git(directory: &Path, arguments: &[&str]) -> Result<(), String> {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=tx test",
            "-c",
            "user.email=tx-test@example.invalid",
        ])
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .map_err(|error| format!("cannot start git: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    ))
}

pub fn committed(root: &Path) -> Result<(), String> {
    git(root, &["init", "--quiet"])?;
    git(root, &["add", "--all"])?;
    git(root, &["commit", "--quiet", "-m", "faces"])
}

fn uncommitted(root: &Path) -> Result<(), String> {
    let partial = root.join("data/tx/marketplaces/partial");
    let declared = json!({ "plugins": [
        { "name": "partial", "web": { "module": "mounted.tsx", "styles": ["gone.css"] } },
    ] });
    write(
        &partial.join(".tx/config.json"),
        declared.to_string().as_bytes(),
    )?;
    write(&partial.join("mounted.tsx"), MOUNTED.as_bytes())?;
    committed(&partial)?;
    write(&partial.join("gone.css"), b"")
}

pub fn write_all(root: &Path) -> Result<PathBuf, String> {
    let tools = root.join("tools");
    let provides = json!({ "version": "1.0.0" });
    let declared = json!({ "plugins": [
        { "name": "base", "web": { "module": AWKWARD, "styles": ["shared.css", "base/base.css"] }, "provides": provides },
        { "name": "widgets", "web": { "module": "widgets.tsx", "styles": ["widgets.css"] }, "provides": provides, "uses": { "base": "^1.0.0" } },
        { "name": "notes", "web": { "module": "notes/face.tsx", "styles": ["./notes/../notes/notes.css", "shared.css"] }, "uses": { "widgets": "^1.0.0" } },
        { "name": "mirror", "web": "mirror.tsx" },
        { "name": "routed", "web": "routed.tsx" },
        { "name": "links", "web": "links.tsx" },
        { "name": "broken", "web": "broken.tsx" },
        { "name": "unstyled", "web": { "module": "mounted.tsx", "styles": ["sheet.txt"] } },
        { "name": "odd", "web": "odd.ts" },
        { "name": "unoffered", "web": "unoffered.ts" },
        { "name": "incomplete", "web": "incomplete.ts" },
    ] });
    let notes = NOTES.replace("SPECIFIER", AWKWARD_SPECIFIER);
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        (AWKWARD, BASE),
        ("shared.css", ".probe { order: 1; }"),
        ("base/base.css", ".probe { order: 2; flex-grow: 2; }"),
        ("widgets.tsx", WIDGETS),
        (
            "widgets.css",
            ".probe { order: 3; flex-grow: 3; flex-shrink: 3; }",
        ),
        ("notes/face.tsx", &notes),
        (
            "notes/notes.css",
            ":root { --probe: loaded; } .probe { order: 4; flex-shrink: 4; }",
        ),
        ("mirror.tsx", MIRROR),
        ("routed.tsx", ROUTED),
        ("links.tsx", LINKS),
        ("broken.tsx", BROKEN),
        ("mounted.tsx", MOUNTED),
        ("sheet.txt", ""),
        ("odd.ts", "throw Object.create(null);\n"),
        (
            "unoffered.ts",
            "import \"tx:widgets\";\nexport default 1;\n",
        ),
        (
            "incomplete.ts",
            "import \"./gone.ts\";\nexport default 1;\n",
        ),
        ("picture.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
    ] {
        write(&tools.join(name), text.as_bytes())?;
    }
    uncommitted(root)?;
    Ok(tools)
}
