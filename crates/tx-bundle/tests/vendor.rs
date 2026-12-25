use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use tar::{Builder, Header};
use tempfile::TempDir;
use tx_bundle::{USAGE, run};

const BULK: &str = "/-/npm/v1/security/advisories/bulk";
const REACT: &str = "\"use strict\";\nexports.useState = function () {\n  exports.inner.held = 1;\n};\nexports.Fragment =\n  1;\nexports.version = \"1.0.0\";\n";
const DOM: &str = "\"use strict\";\nvar React = require(\"react\");\nvar Again = require(\"react\");\nif (React)\n  exports.now = 1;\nelse exports.now = 2;\n  exports.now = 3;\nexports.now() == 3;\nexports.version = \"2.0.0\";";
const LICENCE: &str = "MIT License\n\nCopyright (c) Somebody\n";
const STYLES: &str = "Copyright (c) Somebody Else\n";
const REACT_TYPES: &str = "/// <reference path=\"global.d.ts\" />\n\nimport * as CSS from \"csstype\";\ndeclare const HELD: unique symbol;\nexport = React;\nexport as namespace React;\ndeclare namespace React {\n    export declare function useState(): void;\n    const declared: 1;\n}\n";
const DOM_TYPES: &str =
    "export as namespace ReactDOM;\n\ndeclare module \"react\" {\n    interface Added {}\n}\n";

type Answers = Arc<Mutex<BTreeMap<String, (u16, Vec<u8>)>>>;

struct Registry {
    address: String,
    answers: Answers,
    asked: Arc<Mutex<Vec<(String, String)>>>,
}

fn request(stream: &TcpStream) -> (String, String) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("a request line");
    let path = line.split(' ').nth(1).expect("a path").to_owned();
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).expect("a header");
        let header = header.trim_end().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(value) = header.strip_prefix("content-length: ") {
            length = value.parse().expect("a length");
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("a body");
    (path, String::from_utf8(body).expect("a text body"))
}

impl Registry {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let address = format!("http://{}", listener.local_addr().expect("an address"));
        let answers = Answers::default();
        let asked: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let (served, recorded) = (Arc::clone(&answers), Arc::clone(&asked));
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (path, body) = request(&stream);
                let (status, answer) = served
                    .lock()
                    .expect("the answers")
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, Vec::new()));
                recorded.lock().expect("the log").push((path, body));
                let head = format!(
                    "HTTP/1.1 {status} Answered\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                stream.write_all(head.as_bytes()).expect("a head is sent");
                stream.write_all(&answer).expect("a body is sent");
            }
        });
        Self {
            address,
            answers,
            asked,
        }
    }

    fn answer(&self, path: &str, status: u16, body: &[u8]) {
        self.answers
            .lock()
            .expect("the answers")
            .insert(path.to_owned(), (status, body.to_vec()));
    }

    fn asked(&self) -> Vec<(String, String)> {
        self.asked.lock().expect("the log").clone()
    }
}

fn packed(root: &str, files: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, text) in files {
        let mut header = Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        archive
            .append_data(&mut header, format!("{root}/{name}"), text.as_bytes())
            .expect("an entry");
    }
    archive
        .into_inner()
        .and_then(GzEncoder::finish)
        .expect("an archive")
}

fn integrity(bytes: &[u8]) -> String {
    format!("sha512-{}", STANDARD.encode(Sha512::digest(bytes)))
}

fn vendor(arguments: &[&str]) -> (u8, Vec<String>) {
    let arguments: Vec<String> = ["vendor"]
        .iter()
        .chain(arguments)
        .map(|argument| (*argument).to_owned())
        .collect();
    run(&arguments, None)
}

struct Place {
    directory: TempDir,
    registry: Registry,
}

impl Place {
    fn new() -> Self {
        let place = Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
            registry: Registry::start(),
        };
        place.write("react/vendor.json", &json!({
            "packages": [],
            "modules": [
                { "file": "react/react.js", "name": "react", "package": "react", "source": "cjs/react.js", "needs": [], "sha256": "", "exports": [] },
                { "file": "react/dom-client.js", "name": "dom/client", "package": "dom", "source": "cjs/dom.js", "needs": [], "sha256": "", "exports": [] },
            ],
            "licence": { "file": "react/LICENSE", "packages": [], "sha256": "" },
            "declarations": { "file": "types/react.d.ts", "packages": [], "sha256": "" },
            "accepted": [],
        }).to_string());
        place.publish(
            "react",
            "1.0.0",
            &[("LICENSE", LICENCE), ("cjs/react.js", REACT)],
        );
        place.publish("dom", "2.0.0", &[("LICENSE", LICENCE), ("cjs/dom.js", DOM)]);
        place.publish(
            "@types/react",
            "1.0.1",
            &[
                ("LICENSE", LICENCE),
                ("global.d.ts", "interface Element {}\n"),
                ("index.d.ts", REACT_TYPES),
                (
                    "jsx-runtime.d.ts",
                    "import * as React from \"./\";\nexport { Fragment, JSX } from \"./\";\n",
                ),
            ],
        );
        place.publish(
            "@types/react-dom",
            "1.0.2",
            &[
                ("LICENSE", LICENCE),
                ("index.d.ts", DOM_TYPES),
                ("client.d.ts", "export {};\n"),
            ],
        );
        place.publish(
            "csstype",
            "3.0.0",
            &[("LICENSE", STYLES), ("index.d.ts", "export type A = 1;\n")],
        );
        place
    }

    fn vendored() -> Self {
        let place = Self::new();
        let (code, lines) = place.update();
        assert_eq!(code, 0, "{lines:?}");
        place
    }

    fn path(&self, name: &str) -> String {
        self.directory.path().join(name).display().to_string()
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.directory.path().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        fs::write(path, text).expect("the file is written");
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).expect("the file is read")
    }

    fn replace(&self, name: &str, from: &str, to: &str) {
        let text = self.read(name);
        assert!(text.contains(from), "{name} holds no {from}");
        self.write(name, &text.replacen(from, to, 1));
    }

    fn record(&self) -> Value {
        serde_json::from_str(&self.read("react/vendor.json")).expect("a record")
    }

    fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut record = self.record();
        change(&mut record);
        self.write("react/vendor.json", &record.to_string());
    }

    fn publish_archive(&self, name: &str, version: &str, archive: &[u8]) {
        let basename = name.rsplit('/').next().expect("a name");
        self.registry
            .answer(&format!("/{name}/-/{basename}-{version}.tgz"), 200, archive);
        self.edit(|record| {
            let packages = record["packages"].as_array_mut().expect("packages");
            packages.retain(|package| package["name"] != name);
            packages
                .push(json!({ "name": name, "version": version, "integrity": integrity(archive) }));
        });
    }

    fn publish(&self, name: &str, version: &str, files: &[(&str, &str)]) {
        let root = if name.starts_with('@') {
            "types"
        } else {
            "package"
        };
        self.publish_archive(name, version, &packed(root, files));
    }

    fn update(&self) -> (u8, Vec<String>) {
        vendor(&["write", &self.path(""), &self.registry.address])
    }

    fn check(&self) -> (u8, Vec<String>) {
        vendor(&["check", &self.path("")])
    }

    fn advisories(&self) -> (u8, Vec<String>) {
        vendor(&["advisories", &self.path(""), &self.registry.address])
    }

    fn found(&self, problems: &[(&str, &str)]) {
        let expected: Vec<String> = problems
            .iter()
            .map(|(file, problem)| format!("{}: {problem}", self.path(file)))
            .collect();
        assert_eq!(self.check(), (1, expected));
    }

    fn refused(&self, message: &str) {
        let before = self.read("react/vendor.json");
        assert_eq!(self.update(), (2, vec![message.to_owned()]));
        assert_eq!(self.read("react/vendor.json"), before);
        assert!(!self.directory.path().join("react/react.js").exists());
    }
}

const BYTES: &str = "npm's code has another digest than the record";
const NAMES: &str = "npm's code exports other names than the record";
const NEEDS: &str = "npm's code requires other modules than the record";
const PACKAGES: &str = "it covers other packages than the record lists for it";
const BEFORE: &str = "what comes before npm's code is not what the record gives";
const AFTER: &str = "what comes after npm's code is not what the record gives";
const DIGEST: &str = "it has another digest than the record";
const MISSING: &str = "cannot be read: No such file or directory (os error 2)";
const GENERATED: &str =
    "it was generated from other versions than the record names; run `mise run vendor:react`";

#[test]
fn a_module_is_npms_file_between_a_prelude_and_an_epilogue() {
    let place = Place::vendored();
    assert_eq!(
        place.read("react/react.js"),
        format!(
            "const module = {{ exports: {{}} }};\nconst exports = module.exports;\nconst require = (name) => {{\n  const found = new Map([]).get(name);\n  if (found === undefined) throw new Error(`${{name}} is not vendored`);\n  return found;\n}};\n{REACT}\nconst {{\n  Fragment: $Fragment,\n  useState: $useState,\n  version: $version,\n}} = module.exports;\nexport {{\n  $Fragment as Fragment,\n  $useState as useState,\n  $version as version,\n}};\nexport default module.exports;\n"
        )
    );
    let dom = place.read("react/dom-client.js");
    assert!(dom.starts_with("import $from_react from \"./react.js\";\nconst module"));
    assert!(dom.contains("new Map([[\"react\", $from_react]])"));
    assert!(dom.contains(&format!("{DOM}\nconst {{\n  now: $now,\n  version")));
    assert_eq!(
        place.record()["modules"][1]["exports"],
        json!(["now", "version"])
    );
    assert_eq!(place.record()["modules"][0]["needs"], json!([]));
    assert_eq!(place.record()["modules"][1]["needs"], json!(["react"]));
    assert_eq!(place.read("react/LICENSE"), LICENCE);
}

#[test]
fn the_declarations_are_one_ambient_file_with_the_licences_of_what_they_hold() {
    let place = Place::vendored();
    assert_eq!(
        place.read("types/react.d.ts"),
        "/*\nGenerated from @types/react 1.0.1, @types/react-dom 1.0.2, csstype 3.0.0.\n\n@types/react, @types/react-dom:\n\nMIT License\n\nCopyright (c) Somebody\n\ncsstype:\n\nCopyright (c) Somebody Else\n*/\ninterface Element {}\ndeclare module \"csstype\" {\nexport type A = 1;\n}\ndeclare module \"react\" {\n\nimport * as CSS from \"csstype\";\nconst HELD: unique symbol;\nexport = React;\nnamespace React {\n    export function useState(): void;\n    const declared: 1;\n}\n}\ndeclare module \"react/jsx-runtime\" {\nimport * as React from \"react\";\nexport { Fragment, JSX } from \"react\";\n}\ndeclare module \"react-dom\" {\n\nmodule \"react\" {\n    interface Added {}\n}\n}\ndeclare module \"react-dom/client\" {\nexport {};\n}\n"
    );
}

#[test]
fn writing_says_which_files_changed_and_the_check_accepts_them() {
    let place = Place::new();
    let files = [
        "react/react.js",
        "react/dom-client.js",
        "react/LICENSE",
        "types/react.d.ts",
        "react/vendor.json",
    ];
    let lines = |state: &str| {
        files
            .map(|file| format!("{}: {state}", place.path(file)))
            .to_vec()
    };
    assert_eq!(place.update(), (0, lines("changed")));
    let record = place.read("react/vendor.json");
    assert!(record.starts_with("{\n  \"packages\": [\n    {\n      \"name\": \"react\",\n"));
    assert!(record.ends_with("\n}\n"));
    assert_eq!(place.update(), (0, lines("unchanged")));
    assert_eq!(
        place.check(),
        (
            0,
            vec![format!(
                "the files in {} agree with their record",
                place.path("")
            )]
        )
    );
    place.replace("types/react.d.ts", "Element", "Elephant");
    let mut again = lines("unchanged");
    again[3] = format!("{}: changed", place.path(files[3]));
    assert_eq!(place.update(), (0, again));
}

#[test]
fn a_new_version_is_taken_from_the_record() {
    let place = Place::vendored();
    let code = REACT.replace("1.0.0", "1.1.0").replace("Fragment", "Memo");
    place.publish(
        "react",
        "1.1.0",
        &[("LICENSE", LICENCE), ("cjs/react.js", &code)],
    );
    place.found(&[(
        "react/react.js",
        "npm's code is react 1.0.0, but the record says 1.1.0; run `mise run vendor:react`",
    )]);
    assert_eq!(place.update().0, 0);
    assert_eq!(
        place.record()["modules"][0]["exports"],
        json!(["Memo", "useState", "version"])
    );
    assert_eq!(place.check().0, 0);
}

#[test]
fn a_version_of_the_declarations_changed_in_the_record_alone_is_found() {
    let place = Place::vendored();
    place.edit(|record| {
        for package in record["packages"].as_array_mut().expect("packages") {
            if package["name"] == "csstype" {
                package["version"] = json!("3.0.1");
            }
        }
    });
    place.found(&[("types/react.d.ts", GENERATED)]);
}

#[test]
fn a_changed_byte_a_changed_prelude_and_a_changed_epilogue_are_found() {
    let place = Place::vendored();
    place.replace("react/react.js", "inner.held", "inner.hold");
    place.replace("react/dom-client.js", "not vendored", "not here");
    place.found(&[("react/react.js", BYTES), ("react/dom-client.js", BEFORE)]);
    place.replace(
        "react/react.js",
        "$Fragment as Fragment",
        "$Fragment as Part",
    );
    place.replace("react/dom-client.js", "export default", "export  default");
    place.found(&[
        ("react/react.js", AFTER),
        ("react/dom-client.js", BEFORE),
        ("react/dom-client.js", AFTER),
    ]);
}

#[test]
fn a_name_lost_from_the_record_and_the_epilogue_together_is_found() {
    let place = Place::vendored();
    place.replace("react/react.js", "  Fragment: $Fragment,\n", "");
    place.replace("react/react.js", "  $Fragment as Fragment,\n", "");
    place.edit(|record| {
        record["modules"][0]["exports"] = json!(["useState", "version"]);
    });
    place.found(&[("react/react.js", NAMES)]);
}

#[test]
fn a_need_lost_from_the_record_and_the_prelude_together_is_found() {
    let place = Place::vendored();
    place.replace(
        "react/dom-client.js",
        "import $from_react from \"./react.js\";\n",
        "",
    );
    place.replace("react/dom-client.js", "[\"react\", $from_react]", "");
    place.edit(|record| record["modules"][1]["needs"] = json!([]));
    place.found(&[("react/dom-client.js", NEEDS)]);
}

#[test]
fn what_a_licence_covers_is_not_taken_from_the_record() {
    let place = Place::vendored();
    let (record, declarations) = (place.record(), place.read("types/react.d.ts"));
    assert_eq!(record["licence"]["packages"], json!(["dom", "react"]));
    assert_eq!(
        record["declarations"]["packages"],
        json!(["@types/react", "@types/react-dom", "csstype"])
    );
    place.edit(|record| {
        record["licence"]["packages"] = json!(["react"]);
        record["declarations"]["packages"] = json!(["@types/react", "@types/react-dom"]);
    });
    place.found(&[("react/LICENSE", PACKAGES), ("types/react.d.ts", PACKAGES)]);
    assert_eq!(place.update().0, 0);
    assert_eq!(place.record(), record);
    assert_eq!(place.read("types/react.d.ts"), declarations);
}

#[test]
fn a_record_that_names_something_twice_fails_every_command() {
    let place = Place::vendored();
    let record = place.record();
    let refused = |what: &str| {
        let refusal = (
            2,
            vec![format!(
                "{} names the {what} twice",
                place.path("react/vendor.json")
            )],
        );
        assert_eq!(place.update(), refusal);
        assert_eq!(place.check(), refusal);
        assert_eq!(place.advisories(), refusal);
        place.write("react/vendor.json", &record.to_string());
    };
    place.edit(|record| {
        let mut again = record["packages"][0].clone();
        again["version"] = json!("9.0.0");
        record["packages"]
            .as_array_mut()
            .expect("packages")
            .push(again);
    });
    refused("package react");
    place.edit(|record| record["modules"][1]["name"] = json!("react"));
    refused("module react");
    place.edit(|record| record["modules"][1]["file"] = json!("react/react.js"));
    refused("file react/react.js");
    place.edit(|record| record["licence"]["file"] = json!("react/vendor.json"));
    refused("file react/vendor.json");
}

#[test]
fn a_missing_file_and_a_changed_licence_or_declaration_are_found() {
    let place = Place::vendored();
    fs::remove_file(place.path("react/react.js")).expect("the module is removed");
    place.replace("react/LICENSE", "Somebody", "Nobody");
    place.replace("types/react.d.ts", "Added", "Removed");
    place.found(&[
        ("react/react.js", MISSING),
        ("react/LICENSE", DIGEST),
        ("types/react.d.ts", DIGEST),
    ]);
    fs::remove_file(place.path("types/react.d.ts")).expect("the declarations are removed");
    fs::remove_file(place.path("react/LICENSE")).expect("the licence is removed");
    place.found(&[
        ("react/react.js", MISSING),
        ("react/LICENSE", MISSING),
        ("types/react.d.ts", MISSING),
    ]);
}

#[test]
fn a_file_the_record_does_not_name_is_found() {
    let place = Place::vendored();
    place.write("react/server.js", "");
    place.write("react/cjs/react.js", REACT);
    place.found(&[
        ("react/cjs", "the record does not name it"),
        ("react/server.js", "the record does not name it"),
    ]);
}

#[test]
fn a_record_that_names_what_it_does_not_hold_is_found() {
    let place = Place::vendored();
    place.edit(|record| {
        record["modules"][0]["package"] = json!("preact");
        record["modules"][1]["needs"] = json!(["preact"]);
        record["packages"]
            .as_array_mut()
            .expect("packages")
            .retain(|package| package["name"] != "csstype");
    });
    place.found(&[
        ("react/react.js", "the record names no package preact"),
        ("react/dom-client.js", "the record names no module preact"),
        ("react/LICENSE", PACKAGES),
        ("types/react.d.ts", "the record names no package csstype"),
    ]);
}

#[test]
fn a_record_or_directory_that_cannot_be_read_fails_every_command() {
    let place = Place::new();
    let path = place.path("react/vendor.json");
    place.write("react/vendor.json", "{}");
    let unreadable = (
        2,
        vec![format!(
            "{path} is not a vendor record: missing field `packages` at line 1 column 2"
        )],
    );
    assert_eq!(place.update(), unreadable);
    assert_eq!(place.check(), unreadable);
    assert_eq!(place.advisories(), unreadable);
    fs::remove_file(&path).expect("the record is removed");
    let absent = format!("cannot read {path}: No such file or directory (os error 2)");
    assert_eq!(place.check(), (2, vec![absent]));
    assert_eq!(vendor(&["update"]), (2, vec![USAGE.to_owned()]));
}

#[test]
fn a_package_npm_did_not_publish_as_recorded_is_refused_before_anything_is_written() {
    let place = Place::new();
    let archive = packed("package", &[("LICENSE", STYLES)]);
    let recorded = place.record()["packages"][4]["integrity"].clone();
    place
        .registry
        .answer("/csstype/-/csstype-3.0.0.tgz", 200, &archive);
    place.refused(&format!(
        "csstype 3.0.0 has the integrity {}, but the record says {}",
        integrity(&archive),
        recorded.as_str().expect("an integrity")
    ));
    place.publish_archive("csstype", "3.0.0", b"no archive");
    place.refused("cannot unpack csstype 3.0.0: invalid gzip header");
    place
        .registry
        .answer("/csstype/-/csstype-3.0.0.tgz", 503, b"");
    place.refused(&format!(
        "HTTP status server error (503 Answered) for url ({}/csstype/-/csstype-3.0.0.tgz)",
        place.registry.address
    ));
}

#[test]
fn a_package_without_what_the_record_asks_of_it_is_refused() {
    let place = Place::new();
    place.publish("dom", "2.0.0", &[("LICENSE", LICENCE)]);
    place.refused("dom holds no cjs/dom.js");
    place.publish("dom", "2.0.0", &[("LICENSE", STYLES), ("cjs/dom.js", DOM)]);
    place.refused("dom, react do not ship one and the same LICENSE");
    let archive = {
        let mut builder = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        let mut header = Header::new_gnu();
        header.set_size(1);
        builder
            .append_data(&mut header, "package/cjs/dom.js", [0xff].as_slice())
            .expect("an entry");
        builder
            .into_inner()
            .and_then(GzEncoder::finish)
            .expect("an archive")
    };
    place.publish_archive("dom", "2.0.0", &archive);
    place.refused("cjs/dom.js of dom is not text: invalid utf-8 sequence of 1 bytes from index 0");
    let code = DOM.replace("require(\"react\")", "require(\"preact\")");
    place.publish(
        "dom",
        "2.0.0",
        &[("LICENSE", LICENCE), ("cjs/dom.js", &code)],
    );
    place.refused("the record names no module preact");
    place.edit(|record| record["modules"][1]["package"] = json!("preact"));
    place.refused("the record names no package preact");
}

#[test]
fn a_file_that_cannot_be_written_is_named() {
    let place = Place::new();
    place.write("types", "a file where a directory belongs");
    let (code, lines) = place.update();
    assert_eq!(code, 2);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with(&format!(
            "cannot write {}: ",
            place.path("types/react.d.ts")
        )),
        "{lines:?}"
    );
}

#[test]
fn every_recorded_package_is_asked_about_and_no_advisory_passes() {
    let place = Place::new();
    place.registry.answer(BULK, 200, b"{}");
    assert_eq!(
        place.advisories(),
        (
            0,
            vec![format!(
                "npm reports no advisory that {} does not accept",
                place.path("react/vendor.json")
            )]
        )
    );
    let asked = place.registry.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, BULK);
    assert_eq!(
        serde_json::from_str::<Value>(&asked[0].1).expect("a JSON question"),
        json!({
            "react": ["1.0.0"],
            "dom": ["2.0.0"],
            "@types/react": ["1.0.1"],
            "@types/react-dom": ["1.0.2"],
            "csstype": ["3.0.0"],
        })
    );
}

fn reported() -> Value {
    json!({
        "dom": [
            { "id": 1, "url": "https://example.com/1", "title": "It leaks\n::error::", "severity": "low", "vulnerable_versions": "<3" },
            { "id": 2, "url": "https://example.com/2", "title": "It breaks", "severity": "critical", "vulnerable_versions": "<3" },
        ],
        "react": [],
    })
}

#[test]
fn an_advisory_of_any_severity_fails_until_it_is_accepted_with_a_reason() {
    let place = Place::new();
    place
        .registry
        .answer(BULK, 200, reported().to_string().as_bytes());
    let low = "dom 2.0.0: low: It leaks ::error:: (https://example.com/1)".to_owned();
    let critical = "dom 2.0.0: critical: It breaks (https://example.com/2)".to_owned();
    assert_eq!(place.advisories(), (1, vec![low, critical.clone()]));
    place.edit(|record| {
        record["accepted"] = json!([
            { "advisory": "https://example.com/1", "reason": "nothing here is secret" },
        ]);
    });
    assert_eq!(place.advisories(), (1, vec![critical]));
    place.edit(|record| {
        record["accepted"] = json!([
            { "advisory": "https://example.com/1", "reason": " " },
            { "advisory": "https://example.com/2", "reason": "it is not called" },
            { "advisory": "https://example.com/3", "reason": "it was fixed" },
        ]);
    });
    assert_eq!(
        place.advisories(),
        (
            1,
            vec![
                "https://example.com/1: accepted without a reason".to_owned(),
                "https://example.com/3: accepted, but npm reports it for no recorded version"
                    .to_owned(),
            ]
        )
    );
}

#[test]
fn a_question_npm_did_not_answer_fails_as_unanswered() {
    const UNKNOWN: &str =
        "npm's advisories could not be looked up, so whether there are any is unknown: ";
    let place = Place::new();
    let url = format!("{}{BULK}", place.registry.address);
    place.registry.answer(BULK, 503, b"{}");
    assert_eq!(
        place.advisories(),
        (
            2,
            vec![format!(
                "{UNKNOWN}HTTP status server error (503 Answered) for url ({url})"
            )]
        )
    );
    place.registry.answer(BULK, 200, b"{\"error\":\"later\"}");
    let (code, lines) = place.advisories();
    assert_eq!(code, 2);
    assert!(
        lines[0].starts_with(&format!(
            "{UNKNOWN}{url} answered something else than advisories: "
        )),
        "{lines:?}"
    );
    place.registry.answer(BULK, 200, b"{\"preact\":[]}");
    assert_eq!(
        place.advisories(),
        (
            2,
            vec![format!("{UNKNOWN}the record names no package preact")]
        )
    );
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        format!("http://{}", listener.local_addr().expect("an address"))
    };
    let (code, lines) = vendor(&["advisories", &place.path(""), &closed]);
    assert_eq!(code, 2);
    assert!(
        lines[0].starts_with(&format!(
            "{UNKNOWN}error sending request for url ({closed}{BULK}): "
        )) && lines[0].contains("Connection refused"),
        "{lines:?}"
    );
}
