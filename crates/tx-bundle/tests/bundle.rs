use std::{fs, path::Path, process::Command};

use tempfile::TempDir;
use tx_bundle::{PAGE, POLICY, Sizes, USAGE, allowance, measure, page, run};

struct Place(TempDir);

impl Place {
    fn new() -> Self {
        let place = Self(tempfile::tempdir().expect("a temporary directory"));
        for (name, text) in [
            ("bindings/tx_web.js", "export default function start() {}\n"),
            ("bindings/tx_web_bg.wasm", "\0asm"),
            ("web/start.js", "start();\n"),
            ("web/tx.css", "body {}\n"),
        ] {
            place.write(name, text);
        }
        place
    }

    fn path(&self, name: &str) -> String {
        self.0.path().join(name).display().to_string()
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.path().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        fs::write(path, text).expect("the file is written");
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.path().join(name)).expect("the file is read")
    }

    fn run(&self, arguments: &[&str]) -> (u8, Vec<String>) {
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| {
                if argument.starts_with('-') || ["assemble", "size"].contains(argument) {
                    (*argument).to_owned()
                } else {
                    self.path(argument)
                }
            })
            .collect();
        run(&arguments, None)
    }

    fn assemble(&self) -> (u8, Vec<String>) {
        self.run(&["assemble", "bindings", "web", "bundle"])
    }
}

#[test]
fn the_page_is_generated_with_a_strict_policy_and_relative_addresses() {
    let page = page();
    assert!(page.starts_with("<!doctype html>\n"));
    assert!(page.contains(&format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">"
    )));
    for directive in [
        "default-src 'self'",
        "script-src 'self' 'wasm-unsafe-eval'",
        "worker-src 'self' blob:",
        "connect-src *",
    ] {
        assert!(POLICY.contains(directive), "{directive}");
    }
    assert!(!POLICY.contains(" 'unsafe-eval'"));
    assert!(!POLICY.contains("'unsafe-inline'"));
    assert!(page.contains("href=\"tx.css\""));
    assert!(page.contains("src=\"start.js\""));
    assert!(!page.contains("src=\"/"));
    assert!(!page.contains("<script>"));
}

#[test]
fn the_bundle_holds_the_page_the_bindings_and_no_jekyll_marker() {
    let place = Place::new();
    place.write("bundle/stale.txt", "left from an earlier build");
    let (code, lines) = place.assemble();
    assert_eq!(code, 0, "{lines:?}");
    assert_eq!(place.read(&format!("bundle/{PAGE}")), page());
    assert_eq!(place.read("bundle/.nojekyll"), "");
    assert_eq!(place.read("bundle/start.js"), "start();\n");
    assert_eq!(place.read("bundle/tx_web_bg.wasm"), "\0asm");
    let mut names: Vec<String> = fs::read_dir(place.path("bundle"))
        .expect("the bundle")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ".nojekyll",
            "index.html",
            "start.js",
            "tx.css",
            "tx_web.js",
            "tx_web_bg.wasm"
        ]
    );
}

#[test]
fn a_missing_input_or_an_unwritable_bundle_fails_the_assembly() {
    let place = Place::new();
    fs::remove_file(place.path("web/tx.css")).expect("the stylesheet is removed");
    let (code, lines) = place.assemble();
    assert_eq!(code, 2);
    assert!(lines[0].starts_with("cannot write "), "{lines:?}");
    assert!(lines[0].contains("cannot read "), "{lines:?}");
    let place = Place::new();
    place.write("bundle", "a file where the bundle goes");
    let (code, lines) = place.assemble();
    assert_eq!(code, 2);
    assert!(lines[0].starts_with("cannot clear "), "{lines:?}");
    let place = Place::new();
    place.write("parent", "a file");
    let (code, lines) = place.run(&["assemble", "bindings", "web", "parent/bundle"]);
    assert_eq!(code, 2);
    assert!(lines[0].starts_with("cannot create "), "{lines:?}");
}

#[test]
fn the_size_is_measured_raw_and_compressed() {
    let place = Place::new();
    place.write("bundle/a.txt", &"a".repeat(10_000));
    place.write("bundle/b.txt", "b");
    let sizes = measure(Path::new(&place.path("bundle"))).expect("the bundle is measured");
    assert_eq!(sizes.raw, 10_001);
    assert!(sizes.compressed > 0 && sizes.compressed < 200, "{sizes:?}");
    assert!(measure(Path::new(&place.path("absent"))).is_err());
    fs::create_dir_all(place.path("bundle/nested")).expect("a directory");
    assert!(measure(Path::new(&place.path("bundle"))).is_err());
}

#[test]
fn the_compressed_size_may_grow_a_tenth_over_its_baseline() {
    assert_eq!(allowance(1000), 1100);
    let place = Place::new();
    place.write("bundle/a.txt", &"a".repeat(10_000));
    let Sizes { compressed, raw } =
        measure(Path::new(&place.path("bundle"))).expect("the bundle is measured");
    let (code, lines) = place.run(&["size", "bundle", "size.json", "--record"]);
    assert_eq!(code, 0, "{lines:?}");
    assert_eq!(
        place.read("size.json"),
        format!("{{\"compressed\":{compressed}}}\n")
    );
    assert!(lines.contains(&format!("| raw | {raw} |")), "{lines:?}");
    let within = compressed * 100 / 110 + 1;
    place.write("size.json", &format!("{{\"compressed\":{within}}}\n"));
    assert_eq!(place.run(&["size", "bundle", "size.json"]).0, 0);
    let beyond = compressed * 100 / 111;
    place.write("size.json", &format!("{{\"compressed\":{beyond}}}\n"));
    let (code, lines) = place.run(&["size", "bundle", "size.json"]);
    assert_eq!(code, 1);
    assert!(
        lines
            .last()
            .is_some_and(|line| line.contains("grew more than 10%"))
    );
}

#[test]
fn a_baseline_that_cannot_be_read_or_written_is_an_error() {
    let place = Place::new();
    place.write("bundle/a.txt", "a");
    for (text, message) in [
        (None, "cannot read the size baseline"),
        (Some("{}"), "records no compressed size"),
        (Some("not json"), "records no compressed size"),
    ] {
        if let Some(text) = text {
            place.write("size.json", text);
        }
        let (code, lines) = place.run(&["size", "bundle", "size.json"]);
        assert_eq!(code, 2);
        assert!(lines[0].contains(message), "{lines:?}");
    }
    let (code, lines) = place.run(&["size", "bundle", "missing/size.json", "--record"]);
    assert_eq!(code, 2);
    assert!(
        lines[0].starts_with("cannot record the size baseline"),
        "{lines:?}"
    );
    let (code, _) = place.run(&["size", "absent", "size.json"]);
    assert_eq!(code, 2);
}

#[test]
fn the_report_is_added_to_the_step_summary() {
    let place = Place::new();
    place.write("bundle/a.txt", "a");
    place.write("size.json", "{\"compressed\":1000}");
    let arguments = [
        String::from("size"),
        place.path("bundle"),
        place.path("size.json"),
    ];
    let summary = place.path("summary.md");
    assert_eq!(run(&arguments, Some(Path::new(&summary))).0, 0);
    assert_eq!(run(&arguments, Some(Path::new(&summary))).0, 0);
    let written = place.read("summary.md");
    assert_eq!(written.matches("### Web bundle size").count(), 2);
    assert!(written.contains("| compressed baseline | 1000 |"));
    let unwritable = place.path("bundle");
    let (code, lines) = run(&arguments, Some(Path::new(&unwritable)));
    assert_eq!(code, 2);
    assert!(lines[0].starts_with("cannot write the step summary"));
}

#[test]
fn anything_else_prints_the_usage() {
    assert_eq!(run(&[], None), (2, vec![USAGE.to_owned()]));
    assert_eq!(
        run(&[String::from("serve")], None),
        (2, vec![USAGE.to_owned()])
    );
}

#[test]
fn the_binary_runs_the_tool() {
    let output = Command::new(env!("CARGO_BIN_EXE_tx-bundle"))
        .env_remove("GITHUB_STEP_SUMMARY")
        .output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{USAGE}\n")
    );
}
