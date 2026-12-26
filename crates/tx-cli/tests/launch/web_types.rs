use std::{
    fmt::Write,
    fs,
    process::{Command, Output},
};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    support::{Ran, Sandbox, standard},
    web::{committed, vendored},
};

const DECLARED: (&str, &str) = (
    "1.5.0",
    "6e12c8ec282a92c425dfc4fa394b18c47d57b553890d4138598c00474cf8adf2",
);
const LARGEST: usize = 8 * 1024 * 1024;
const MARK: &str = "\u{feff}";
const WIDGETS: &str = r#"import type { ReactNode } from "react";

export declare const Badge: (props: { readonly text: string }) => ReactNode;
"#;
const WRONG_FACE: &str = r#"import { useState } from "react";
import { href } from "tx:web";
export const version: number = tx.version;
export const address: number = href([]);
export const state: number = useState("");
export const element = <main className={1} />;
export const queried: string = href([], { query: { tag: "work" } });
"#;

fn types(sandbox: &Sandbox, args: &[&str]) -> Ran {
    sandbox.run(&[&["web", "types"], args].concat())
}

fn printed(sandbox: &Sandbox, args: &[&str]) -> String {
    let ran = types(sandbox, args);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{args:?}");
    ran.out
}

fn block(heading: &str, language: &str) -> String {
    let manual = fs::read_to_string(standard().join("docs/manual/plugins.md")).expect("the manual");
    let (_, section) = manual
        .split_once(&format!("\n{heading}\n"))
        .expect("the section");
    let (_, rest) = section
        .split_once(&format!("```{language}\n"))
        .expect("its first block");
    let (block, _) = rest.split_once("```").expect("the end of it");
    block.to_owned()
}

fn author(sandbox: &Sandbox, face: &str) {
    let declared = printed(sandbox, &[]);
    Sandbox::files(
        &sandbox.path("author"),
        &[
            ("face.tsx", face),
            ("tsconfig.json", &block("### Type-check a face", "json")),
            ("types/face.d.ts", &declared),
        ],
    );
}

fn checked(sandbox: &Sandbox) -> Output {
    Command::new("tsc")
        .arg("--project")
        .arg(sandbox.path("author"))
        .current_dir(standard())
        .output()
        .expect("tsc runs")
}

fn passes(sandbox: &Sandbox) {
    let output = checked(sandbox);
    assert!(output.status.success(), "{output:?}");
}

fn fails(sandbox: &Sandbox, places: &[&str]) {
    let output = checked(sandbox);
    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stdout);
    let errors: Vec<_> = said.lines().filter(|line| line.contains("error")).collect();
    assert_eq!(errors.len(), places.len(), "{said}");
    for (error, place) in errors.iter().zip(places) {
        assert!(error.contains(place), "{place}: {said}");
    }
}

#[test]
fn the_face_of_notes_type_checks_with_the_printed_declarations_alone() {
    let (sandbox, _) = Sandbox::with_web();
    let face = standard().join("plugins/notes/web/face.tsx");
    author(&sandbox, &fs::read_to_string(face).expect("the face"));
    passes(&sandbox);
    Sandbox::files(&sandbox.path("author"), &[("wrong.tsx", WRONG_FACE)]);
    fails(
        &sandbox,
        &[
            "wrong.tsx(3,14): error TS2322",
            "wrong.tsx(4,14): error TS2322",
            "wrong.tsx(5,14): error TS2322",
            "wrong.tsx(6,30): error TS2322",
            "wrong.tsx(7,52): error TS2353",
        ],
    );
}

#[test]
fn the_manuals_face_that_keeps_state_in_its_address_type_checks() {
    let (sandbox, _) = Sandbox::with_web();
    author(&sandbox, &block("### Keep state in the address", "tsx"));
    passes(&sandbox);
}

#[test]
fn a_face_that_imports_a_provider_type_checks_with_its_printed_declarations() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned(
        "tools",
        r#"{"name": "widgets", "web": {"module": "src/widgets.tsx", "types": "src/widgets.d.ts"}, "provides": {"version": "1.0.0"}}"#,
        &[("src/widgets.tsx", ""), ("src/widgets.d.ts", WIDGETS)],
    );
    let face = |badge: &str| {
        format!("import {{ Badge }} from \"tx:widgets\";\n\nexport default () => {badge};\n")
    };
    author(&sandbox, &face("<Badge text=\"shared\" />"));
    fails(&sandbox, &["face.tsx(1,23): error TS2307"]);
    let root = sandbox.path("author");
    let declared = printed(&sandbox, &["widgets"]);
    Sandbox::files(&root, &[("types/widgets.d.ts", &declared)]);
    passes(&sandbox);
    Sandbox::files(&root, &[("face.tsx", &face("<Badge text={1} />"))]);
    fails(&sandbox, &["face.tsx(3,29): error TS2322"]);
}

#[test]
fn the_declarations_are_printed_unchanged() {
    let (sandbox, _) = Sandbox::with_web();
    let own = |name: &str| fs::read_to_string(vendored().join("types").join(name));
    let both = ["face.d.ts", "react.d.ts"].map(|name| own(name).expect("declarations"));
    let installed = sandbox.data().join("tx/marketplaces/standard/plugins/web");
    Sandbox::files(&installed, &[("types/face.d.ts", "not committed")]);
    let unchanged = printed(&sandbox, &[]) == both.concat();
    assert!(unchanged, "one file after the other, as committed");
    let texts: Vec<_> = (0..4)
        .map(|shift| {
            let clefs = "\u{1d11e}".repeat(40_000);
            let others = "\u{e9}\u{20ac}%41\r\n".repeat(20_000);
            format!("{MARK}{}{clefs}{others}\n\nno end", "a".repeat(shift))
        })
        .chain([String::new(), MARK.to_owned(), format!("{MARK}{MARK}\n")])
        .collect();
    let names: Vec<_> = (0..texts.len()).map(|at| format!("p{at}")).collect();
    let plugins: Vec<_> = names
        .iter()
        .map(|name| {
            format!(
                r#"{{"name": "{name}", "web": {{"module": "face.ts", "types": "./{name}//types.d.ts"}}}}"#
            )
        })
        .collect();
    let paths: Vec<_> = names
        .iter()
        .map(|name| format!("{name}/types.d.ts"))
        .collect();
    let mut files = vec![("face.ts", "")];
    files.extend(
        paths
            .iter()
            .zip(&texts)
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    sandbox.cloned("tools", &plugins.join(", "), &files);
    for (name, text) in names.iter().zip(&texts) {
        let unchanged = printed(&sandbox, &[name]) == *text;
        assert!(unchanged, "{name}");
    }
}

#[test]
fn the_marketplaces_version_is_the_one_recorded_for_the_printed_declarations() {
    let (sandbox, _) = Sandbox::with_web();
    let digest =
        Sha256::digest(printed(&sandbox, &[]))
            .iter()
            .fold(String::new(), |mut text, byte| {
                write!(text, "{byte:02x}").expect("text");
                text
            });
    let manifest = fs::read(standard().join(".tx/config.json")).expect("the manifest");
    let manifest: Value = serde_json::from_slice(&manifest).expect("JSON");
    assert_eq!(
        (manifest["version"].as_str(), digest.as_str()),
        (Some(DECLARED.0), DECLARED.1),
        "If web now gives a face something more, raise `version` in .tx/config.json. Then record that version and the digest of what `tx web types` prints in DECLARED."
    );
}

#[test]
fn the_first_plugin_of_a_name_is_the_one_printed() {
    let (sandbox, _) = Sandbox::with_web();
    let widgets = r#"{"name": "widgets", "web": {"module": "w.ts", "types": "w.d.ts"}}"#;
    let gadgets = r#"{"name": "gadgets", "web": {"module": "w.ts", "types": "w.d.ts"}}"#;
    let untyped = r#"{"name": "gadgets", "web": "w.ts"}"#;
    for (marketplace, gadgets) in [("beta", gadgets), ("alpha", untyped)] {
        sandbox.cloned(
            marketplace,
            &format!("{widgets}, {gadgets}"),
            &[("w.ts", ""), ("w.d.ts", marketplace)],
        );
    }
    assert_eq!(printed(&sandbox, &["widgets"]), "alpha");
    let ran = types(&sandbox, &["gadgets"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
}

#[test]
fn the_types_of_a_withheld_plugin_are_printed() {
    let (sandbox, _) = Sandbox::with_web();
    let plugin = r#"{"name": "clip", "web": {"module": "c.ts", "types": "c.d.ts"}, "capabilities": {"clipboard": true}}"#;
    sandbox.cloned("tools", plugin, &[("c.ts", ""), ("c.d.ts", "declared")]);
    let list = sandbox.run(&["marketplace", "list"]).out;
    assert!(list.contains("withheld"), "{list}");
    assert_eq!(printed(&sandbox, &["clip"]), "declared");
}

#[test]
fn the_types_of_a_marketplace_for_another_tx_are_printed() {
    let (sandbox, _) = Sandbox::with_web();
    let later = format!(r#"{{"tx": "^99.0.0", "plugins": [{}]}}"#, typed("next"));
    let files = &[("face.ts", ""), ("next.d.ts", "declared")];
    committed(&sandbox.raw_marketplace("later", &later, files));
    let list = sandbox.run(&["marketplace", "list"]).out;
    assert!(list.contains("^99.0.0"), "{list}");
    assert_eq!(printed(&sandbox, &["next"]), "declared");
}

fn refused(sandbox: &Sandbox, name: &str) -> String {
    let ran = types(sandbox, &[name]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
    let said = ran.err.strip_prefix("tx web: ").expect("who says it");
    said.to_owned()
}

fn typed(name: &str) -> String {
    format!(r#"{{"name": "{name}", "web": {{"module": "face.ts", "types": "{name}.d.ts"}}}}"#)
}

#[test]
fn types_that_cannot_be_printed_are_reported() {
    let (sandbox, _) = Sandbox::with_web();
    sandbox.cloned(
        "tools",
        r#"{"name": "plain", "web": "face.ts"}, {"name": "screen", "entry": "face.ts"}"#,
        &[("face.ts", "")],
    );
    for name in ["nothing", "plain", "screen", "web", ""] {
        let said = refused(&sandbox, name);
        assert_eq!(
            said,
            format!("No plugin named {name} declares types for its browser module.\n")
        );
    }
    let coded = sandbox.marketplace("coded", &typed("latin"), &[("face.ts", "")]);
    fs::write(coded.join("latin.d.ts"), b"caf\xe9").expect("a file");
    committed(&coded);
    assert_eq!(refused(&sandbox, "latin"), "latin.d.ts is not UTF-8\n");
    sandbox.cloned("gone", &typed("lost"), &[("face.ts", "")]);
    let said = refused(&sandbox, "lost");
    assert!(said.starts_with("lost.d.ts cannot be read: "), "{said}");
    let long = "a".repeat(LARGEST + 1);
    let files = &[("face.ts", ""), ("long.d.ts", long.as_str())];
    sandbox.cloned("lengthy", &typed("long"), files);
    let said = refused(&sandbox, "long");
    assert!(said.starts_with("long.d.ts cannot be read: "), "{said}");
    committed(&sandbox.raw_marketplace("unread", "{", &[]));
    for name in ["nothing", "plain"] {
        let said = refused(&sandbox, name);
        let (none, unread) = said.split_once('\n').expect("two lines");
        assert_eq!(
            none,
            format!("No plugin named {name} declares types for its browser module.")
        );
        assert!(
            unread.starts_with("Marketplace unread may offer it: "),
            "{said}"
        );
    }
}

#[test]
fn nothing_is_printed_when_one_of_the_two_files_is_missing() {
    let (sandbox, _) = Sandbox::with_web();
    let root = sandbox.data().join("tx/marketplaces/standard");
    fs::remove_file(root.join("plugins/web/types/react.d.ts")).expect("the file goes");
    committed(&root);
    let ran = types(&sandbox, &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{ran:?}");
    let said = "tx web: plugins/web/types/react.d.ts cannot be read: ";
    assert!(ran.err.starts_with(said), "{ran:?}");
}

#[test]
fn arguments_types_does_not_take_are_misuse() {
    let (sandbox, _) = Sandbox::with_web();
    for (args, said) in [
        (&["one", "two"][..], "types takes the name of one plugin\n"),
        (&["--all"], "types takes no option, so not --all\n"),
        (&["-"], "types takes no option, so not -\n"),
    ] {
        let ran = types(&sandbox, args);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        let said = format!("tx web: {said}usage: tx web ");
        assert!(ran.err.starts_with(&said), "{ran:?}");
    }
}
