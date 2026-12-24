use std::thread;

use serde_json::json;
use tx_plugin::{Dialect, MODULE_STACK, ModuleImport, ModuleProblem, Served, module};

fn served(path: &str, source: &str) -> Served {
    let dialect = Dialect::of(path).expect("an extension tx serves");
    module(path, source.as_bytes(), dialect).expect("the module is served")
}

fn problem(path: &str, bytes: &[u8]) -> ModuleProblem {
    let dialect = Dialect::of(path).expect("an extension tx serves");
    module(path, bytes, dialect).expect_err("the module has a problem")
}

fn import(specifier: &str, dynamic: bool, place: Option<(u32, u32)>) -> ModuleImport {
    ModuleImport {
        specifier: specifier.to_owned(),
        dynamic,
        place,
    }
}

#[test]
fn only_the_extensions_of_a_module_are_served() {
    let known = [
        ("a.ts", Dialect::TypeScript),
        ("a.mts", Dialect::TypeScript),
        ("dir.x/a.tsx", Dialect::Jsx),
        ("a.js", Dialect::JavaScript),
        ("a.b.mjs", Dialect::JavaScript),
    ];
    for (path, dialect) in known {
        assert_eq!(Dialect::of(path), Some(dialect), "{path}");
    }
    for path in [
        "a", ".ts", "a.jsx", "a.cts", "a.TS", "a.json", "a.css", "a.",
    ] {
        assert_eq!(Dialect::of(path), None, "{path}");
    }
}

#[test]
fn types_are_removed_and_an_import_only_of_types_goes_with_them() {
    let source = "import type { A } from \"./a.ts\";\nimport { B, value } from \"./b.ts\";\nimport { C } from \"./c.ts\";\nexport type { D } from \"./d.ts\";\nenum E { One }\nexport const made: B & C = value as A;\nexport { E };\n";
    for path in ["a.ts", "a.mts", "a.tsx"] {
        let served = served(path, source);
        assert_eq!(served.imports, [import("./b.ts", false, Some((2, 26)))]);
        assert!(
            served.code.contains("export const made = value;"),
            "{}",
            served.code
        );
        assert!(
            served
                .code
                .starts_with("import { value } from \"./b.ts\";\n"),
            "{}",
            served.code
        );
    }
}

#[test]
fn jsx_is_compiled_to_the_automatic_runtime_whose_imports_come_last() {
    let source = "import type { Row } from \"./data.ts\";\nimport { rows } from \"./data.ts\";\nexport const Panel = (p: { row: Row }) => <><b {...p} key=\"k\">{rows}</b><i /></>;\n";
    let compiled = served("panel.tsx", source);
    assert_eq!(
        compiled.imports,
        [
            import("./data.ts", false, Some((2, 22))),
            import("react", false, None),
            import("react/jsx-runtime", false, None),
        ]
    );
    assert!(!compiled.code.contains("<b"), "{}", compiled.code);
    let sourced = format!("/** @jsxImportSource preact */\n{source}");
    assert_eq!(
        served("panel.tsx", &sourced).imports,
        [
            import("./data.ts", false, Some((3, 22))),
            import("preact", false, None),
            import("preact/jsx-runtime", false, None),
        ]
    );
    let alone = served("alone.tsx", "document.title = String(<b />);\n");
    assert_eq!(alone.imports, [import("react/jsx-runtime", false, None)]);
    assert!(!alone.code.contains("require"), "{}", alone.code);
    assert_eq!(served("plain.tsx", "export const a = 1;\n").imports, []);
}

#[test]
fn no_comment_turns_the_automatic_runtime_off() {
    let source = "/** @jsxRuntime classic @jsx h @jsxFrag F */\n// @jsxRuntime classic\nimport * as React from \"react\";\nimport { h, F } from \"h\";\n/* @jsxRuntime classic */\nexport const a: React.Node = <><b /></>;\n";
    let served = served("a.tsx", source);
    assert_eq!(served.imports, [import("react/jsx-runtime", false, None)]);
    assert!(!served.code.contains("createElement"), "{}", served.code);
    let empty = module("a.tsx", b"/* @jsxRuntime classic */\n", Dialect::Jsx);
    assert_eq!(empty.map(|empty| empty.imports), Ok(Vec::new()));
}

#[test]
fn only_a_directive_that_chooses_a_runtime_is_hidden_and_never_a_source_s_name() {
    let panel = "export const a = (p: object) => <><b {...p} key=\"k\" /></>;\n";
    for (comment, source) in [
        ("/** @jsxImportSource @jsx/ui */", "@jsx/ui"),
        ("/*@jsxImportSource \t @jsx*/", "@jsx"),
        (
            "/**\n * @jsxRuntime classic\n * @jsxImportSource @jsxFrag/ui\n *@jsx h\n */",
            "@jsxFrag/ui",
        ),
        ("//@jsx @jsxRuntime classic", "react"),
        ("/* @jsxImportSource\n @jsxRuntime classic */", "react"),
        ("/* @jsxImportSource \n @jsxRuntime classic */", "react"),
        ("/* see a@jsx or @jsxy h */", "react"),
        (
            "/** @@jsxRuntime classic @@@jsx h a@@jsxFrag F *@@jsxRuntime classic */",
            "react",
        ),
        ("/* @@jsxImportSource @jsx */", "@jsx"),
        (
            "/* @jsx@@jsxImportSource @jsx h @jsxRuntime classic */",
            "react",
        ),
    ] {
        let served = served("a.tsx", &format!("{comment}\n{panel}"));
        assert_eq!(
            served.imports,
            [
                import(source, false, None),
                import(&format!("{source}/jsx-runtime"), false, None),
            ],
            "{comment}"
        );
        assert!(!served.code.contains("React."), "{}", served.code);
    }
}

const EVERY: &str = "const text = \"\u{1f600}\"; import \"./side.js\";\nimport a, * as all from './\\u0061.js';\nimport { b } from \"./side.js\";\nexport { c } from \"./c.js\";\nexport * from \"./d.js\";\nexport * as e from \"./e.js\";\nimport(\"./f.js\").then(() => import(`./g.js`));\nimport((\"./h.js\"));\nimport(`./${a}.js`);\nimport(all.name);\nimport(import(\"./i.js\"));\nimport \"./lone\\ud800.js\";\nexport const used = [b, text];\n";

#[test]
fn every_import_is_listed_where_it_stands() {
    let expected = [
        import("./side.js", false, Some((1, 27))),
        import("./a.js", false, Some((2, 25))),
        import("./side.js", false, Some((3, 19))),
        import("./c.js", false, Some((4, 19))),
        import("./d.js", false, Some((5, 15))),
        import("./e.js", false, Some((6, 20))),
        import("./f.js", true, Some((7, 8))),
        import("./g.js", true, Some((7, 36))),
        import("./h.js", true, Some((8, 9))),
        import("./i.js", true, Some((11, 15))),
        import("./lone\u{fffd}.js", false, Some((12, 8))),
    ];
    for path in ["a.js", "a.mjs", "a.ts", "a.tsx"] {
        assert_eq!(served(path, EVERY).imports, expected, "{path}");
        let marked = format!("\u{feff}{EVERY}");
        assert_eq!(served(path, &marked).imports, expected, "{path}");
    }
}

#[test]
fn every_line_end_of_the_language_starts_one_line() {
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        let source = format!(
            "import \"a\";{end}{end}/* \u{1f600} */ import \"b\"; import \"c\";{end}import(\"d\");"
        );
        for path in ["a.ts", "a.js"] {
            assert_eq!(
                served(path, &source).imports,
                [
                    import("a", false, Some((1, 8))),
                    import("b", false, Some((3, 17))),
                    import("c", false, Some((3, 29))),
                    import("d", true, Some((4, 8))),
                ],
                "{end:?}"
            );
            let broken = problem(path, format!("{source}{end}  const = 1;").as_bytes());
            assert_eq!(broken.place, Some((5, 9)), "{end:?}");
        }
    }
    let mixed = "\n\r\r\n\u{2028}\u{2029}\n\rimport \"a\";";
    assert_eq!(
        served("a.js", mixed).imports,
        [import("a", false, Some((8, 8)))]
    );
}

#[test]
fn an_asserted_specifier_is_a_string_once_its_types_are_gone() {
    assert_eq!(
        served("a.ts", "import(\"./a.ts\" as string);\n").imports,
        [import("./a.ts", true, Some((1, 8)))]
    );
}

#[test]
fn javascript_is_returned_byte_for_byte() {
    for source in [
        "\u{feff}#!/usr/bin/env node\r\n\timport  'a' ;;\r\n// end",
        "/* @jsxRuntime classic */ export default 1",
        "",
    ] {
        assert_eq!(served("a.js", source).code, source);
    }
}

#[test]
fn source_that_is_not_utf_8_has_a_problem_without_a_place() {
    for path in ["a.ts", "a.js"] {
        let found = problem(path, b"export const a = \"\xff\";");
        assert_eq!(
            found.to_value(),
            json!({ "problem": "the file is not valid UTF-8", "file": path })
        );
    }
}

#[test]
fn source_that_does_not_parse_has_a_problem_where_it_stands() {
    for (path, source) in [
        ("dir/a.ts", "const \u{1f600} = 1;\n"),
        (
            "dir/a.tsx",
            "export const a = 1;\nexport const b = <b></i>;\n",
        ),
        ("dir/a.js", "export const a = 1;\nconst b: string = \"\";\n"),
        ("dir/a.js", "export const a = 1;\nconst b = <b />;\n"),
        (
            "dir/a.tsx",
            "export const a = 1;\nexport const b = <b key />;\n",
        ),
    ] {
        let found = problem(path, source.as_bytes());
        assert_eq!(found.file, path);
        assert!(!found.problem.is_empty(), "{source}");
        let line = if source.starts_with("const") { 1 } else { 2 };
        assert_eq!(found.place.map(|(line, _)| line), Some(line), "{found:?}");
    }
    let marked = problem("a.js", "\u{feff}/* \u{1f600} */ let 1;".as_bytes());
    assert_eq!(marked.place, Some((1, 13)));
    let value = marked.to_value();
    assert_eq!(
        (&value["file"], &value["line"], &value["column"]),
        (&json!("a.js"), &json!(1), &json!(13))
    );
}

#[test]
fn what_only_a_script_can_import_or_export_is_a_problem_where_it_stands() {
    for path in ["a.ts", "a.tsx"] {
        let imported = problem(
            path,
            b"export const a = 1;\nimport dep = require(\"./dep.js\");\ndep();\n",
        );
        assert_eq!(imported.place, Some((2, 1)), "{imported:?}");
        assert!(imported.problem.starts_with("Import assignment"));
        let exported = problem(path, b"const a = 1;\n  export = a;\n");
        assert_eq!(exported.place, Some((2, 3)), "{exported:?}");
        assert!(exported.problem.starts_with("Export assignment"));
    }
}

#[test]
fn a_file_nested_too_deep_has_a_problem_and_one_at_the_limit_is_served() {
    let nested = |depth: usize| format!("{}1{}", "()=>{".repeat(depth), "}".repeat(depth));
    let over = problem("a.ts", nested(10_001).as_bytes());
    assert_eq!(
        over,
        ModuleProblem {
            problem: String::from("the file nests brackets more than 10000 deep"),
            file: String::from("a.ts"),
            place: Some((1, 50_001)),
        }
    );
    let code = thread::Builder::new()
        .stack_size(MODULE_STACK)
        .spawn(move || served("a.js", &nested(10_000)).code.len())
        .expect("a thread")
        .join()
        .expect("the module is served");
    assert_eq!(code, 60_001);
    let closed = format!("{}{}", "\"]]\";".repeat(10), "[1];".repeat(20_000));
    assert_eq!(served("a.js", &closed).code, closed);
}

#[test]
fn a_module_is_described_with_places_only_where_the_source_has_them() {
    let made = served("a.tsx", "import(\"./a.js\");\nexport default <b />;\n");
    assert_eq!(
        made.to_value(),
        json!({
            "code": made.code,
            "imports": [
                { "specifier": "./a.js", "dynamic": true, "line": 1, "column": 8 },
                { "specifier": "react/jsx-runtime", "dynamic": false },
            ],
        })
    );
}
