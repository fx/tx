use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
};

use oxc::{
    allocator::Allocator,
    ast::ast::{
        Program, Statement, TSInterfaceDeclaration, TSSignature, TSType, TSTypeName,
        TSTypeOperatorOperator,
    },
    parser::Parser,
    span::{GetSpan, SourceType},
};
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use tx_plugin::{Desktop, DesktopIsolate, Limits, Offer, Plugin, Reply};

const VERSION: &str = "3.0.0-test";

type Interfaces<'a> = HashMap<&'a str, &'a TSInterfaceDeclaration<'a>>;

fn api() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/api")
}

fn start(marketplace: PathBuf, entry: &str) -> DesktopIsolate {
    Desktop::new(VERSION, Limits::default())
        .start(&Plugin {
            marketplace,
            entry: Some(entry.to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        })
        .expect("the plugin starts")
}

#[derive(Clone, Copy)]
enum Optional {
    Refused,
    Present,
}

fn kind(annotated: &TSType<'_>, interfaces: &Interfaces<'_>, optional: Optional) -> Value {
    match annotated {
        TSType::TSFunctionType(_) => json!("function"),
        TSType::TSStringKeyword(_) => json!("string"),
        TSType::TSNumberKeyword(_) => json!("number"),
        TSType::TSBooleanKeyword(_) => json!("boolean"),
        TSType::TSArrayType(_) => json!("array"),
        TSType::TSTypeOperatorType(operator)
            if operator.operator == TSTypeOperatorOperator::Readonly =>
        {
            kind(&operator.type_annotation, interfaces, optional)
        }
        TSType::TSTypeReference(reference) => {
            let TSTypeName::IdentifierReference(name) = &reference.type_name else {
                panic!("a member type must name an interface of the declarations");
            };
            let interface = interfaces
                .get(name.name.as_str())
                .unwrap_or_else(|| panic!("{} is not an interface of the declarations", name.name));
            assert!(
                interface.extends.is_empty(),
                "{} must list its members itself",
                interface.id.name
            );
            if interface
                .body
                .body
                .iter()
                .all(|signature| matches!(signature, TSSignature::TSCallSignatureDeclaration(_)))
            {
                return json!("function");
            }
            members(interface, interfaces, optional)
        }
        other => panic!("the parity test does not know the member type {other:?}"),
    }
}

fn members(
    interface: &TSInterfaceDeclaration<'_>,
    interfaces: &Interfaces<'_>,
    optional: Optional,
) -> Value {
    let members: Map<String, Value> = interface
        .body
        .body
        .iter()
        .map(|signature| {
            let TSSignature::TSPropertySignature(property) = signature else {
                panic!(
                    "{} declares a member that is not a property",
                    interface.id.name
                );
            };
            let name = property
                .key
                .static_name()
                .expect("a named member")
                .display()
                .to_string();
            assert!(
                !property.optional || matches!(optional, Optional::Present),
                "{name} is declared optional"
            );
            let annotation = property.type_annotation.as_ref().expect("a typed member");
            (
                name,
                kind(&annotation.type_annotation, interfaces, optional),
            )
        })
        .collect();
    Value::Object(members)
}

fn interfaces<'a>(program: &'a Program<'a>) -> Interfaces<'a> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::TSInterfaceDeclaration(interface) => {
                Some((interface.id.name.as_str(), &**interface))
            }
            _ => None,
        })
        .collect()
}

struct Written<'a> {
    source: &'a str,
    interfaces: Interfaces<'a>,
    members: BTreeMap<String, String>,
}

impl Written<'_> {
    fn note(&mut self, path: &str, signatures: &[TSSignature<'_>]) {
        for (index, signature) in signatures.iter().enumerate() {
            let property = match signature {
                TSSignature::TSPropertySignature(property) => property,
                TSSignature::TSCallSignatureDeclaration(call) => {
                    let written = call.span().source_text(self.source);
                    self.members
                        .insert(format!("{path}({index})"), written.to_owned());
                    continue;
                }
                _ => continue,
            };
            let name = property.key.static_name().expect("a named member");
            let path = format!("{path}.{}", name.display());
            let annotation = property.type_annotation.as_ref().expect("a typed member");
            let interfaces = &self.interfaces;
            let nested = match &annotation.type_annotation {
                TSType::TSTypeLiteral(literal) => Some(&literal.members),
                TSType::TSTypeReference(reference) => interfaces
                    .get(reference.type_name.to_string().as_str())
                    .map(|interface| &interface.body.body),
                _ => None,
            };
            if let Some(nested) = nested {
                self.note(&path, nested);
            } else {
                let written = property.span().source_text(self.source);
                self.members
                    .insert(path, written.trim_end_matches(';').to_owned());
            }
        }
    }
}

const SHARED: [&str; 5] = [
    "FetchChunk",
    "FetchRequest",
    "FetchResponse",
    "FetchStream",
    "PluginInfo",
];

fn written(file: &str) -> BTreeMap<String, String> {
    let source = fs::read_to_string(api().join(file)).expect("the declarations are read");
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source, SourceType::d_ts()).parse();
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut written = Written {
        source: &source,
        interfaces: interfaces(&parsed.program),
        members: BTreeMap::new(),
    };
    for name in SHARED.into_iter().chain(["Tx"]) {
        let interface = written.interfaces[name];
        written.note(name, &interface.body.body);
    }
    written.members
}

fn declared() -> Value {
    let source = fs::read_to_string(api().join("tx.d.ts")).expect("the declarations are read");
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source, SourceType::d_ts()).parse();
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let interfaces = interfaces(&parsed.program);
    let tx = parsed
        .program
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::VariableDeclaration(declaration) => {
                declaration.declarations.iter().find(|declarator| {
                    declarator
                        .id
                        .get_identifier_name()
                        .is_some_and(|name| name == "tx")
                })
            }
            _ => None,
        })
        .expect("the declarations declare tx");
    let annotation = tx.type_annotation.as_ref().expect("tx has a type");
    let invocation = interfaces
        .get("Invocation")
        .expect("the declarations declare Invocation");
    json!({
        "tx": kind(&annotation.type_annotation, &interfaces, Optional::Refused),
        "invocation": members(invocation, &interfaces, Optional::Present),
    })
}

fn built() -> Value {
    let marketplace = TempDir::new().expect("a temporary directory");
    fs::write(
        marketplace.path().join("index.js"),
        "const shape = (value) => Object.fromEntries(Reflect.ownKeys(value).map((key) => {\n  const member = value[key];\n  if (Array.isArray(member)) {\n    return [String(key), \"array\"];\n  }\n  return [String(key), typeof member === \"object\" && member !== null ? shape(member) : typeof member];\n}));\ntx.command((invocation) => ({ tx: shape(tx), invocation: shape(invocation) }));\n",
    )
    .expect("the plugin is written");
    let mut isolate = start(marketplace.path().to_path_buf(), "index.js");
    let invocation = json!({
        "args": ["a"],
        "cwd": "/",
        "terminal": { "stdin": false, "stdout": true, "stderr": true, "columns": 80 },
    });
    match isolate.call(Offer::Command, "", &[invocation]) {
        Ok(Reply::Value(shape)) => shape,
        other => panic!("the shape of tx was not returned: {other:?}"),
    }
}

#[test]
fn declarations_and_host_agree() {
    assert_eq!(declared(), built());
}

#[test]
fn a_face_is_given_the_members_it_shares_with_a_plugin_under_the_same_declarations() {
    let shared = written("../web/types/face.d.ts");
    let mut whole = written("tx.d.ts");
    whole.retain(|path, _| {
        let interface = path.split('.').next().unwrap_or_default();
        SHARED.contains(&interface) || path.starts_with("Tx.fetch") || shared.contains_key(path)
    });
    assert_eq!(shared, whole);
    let names: Vec<&str> = shared
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("Tx."))
        .collect();
    assert_eq!(
        names,
        [
            "Tx.browse",
            "Tx.clipboard.write",
            "Tx.fetch(0)",
            "Tx.fetch(1)",
            "Tx.fetch(2)",
            "Tx.plugins.list",
            "Tx.plugins.open",
            "Tx.sleep",
            "Tx.storage.list",
            "Tx.storage.read",
            "Tx.storage.remove",
            "Tx.storage.write",
            "Tx.version",
        ]
    );
}

#[test]
fn the_fixture_plugin_runs_against_the_host() {
    let mut isolate = start(api().join("fixture"), "index.ts");
    let size = json!({ "columns": 80, "rows": 24 });
    let before = isolate
        .call(Offer::Screen, "view", std::slice::from_ref(&size))
        .expect("the screen renders");
    let Reply::Value(before) = before else {
        panic!("the view returned no value");
    };
    assert_eq!(
        before["children"][0]["text"],
        json!(format!("tx {VERSION}"))
    );
    assert_eq!(before["children"][1]["children"][0]["text"], json!("80x24"));
    let enter =
        json!({ "key": "enter", "ctrl": false, "alt": false, "shift": false, "meta": false });
    isolate
        .call(Offer::Screen, "key", &[enter])
        .expect("the key is handled");
    let after = isolate
        .call(Offer::Screen, "view", &[size])
        .expect("the screen renders again");
    let Reply::Value(after) = after else {
        panic!("the view returned no value");
    };
    assert_eq!(
        after["children"][2]["children"][0]["text"],
        json!("pressed 1")
    );
    let invocation = json!({ "args": ["a", "b"], "cwd": "/", "terminal": { "stdin": false, "stdout": false, "stderr": false } });
    assert_eq!(
        isolate.call(Offer::Command, "", &[invocation]),
        Ok(Reply::Value(json!("hello a b".len())))
    );
}
