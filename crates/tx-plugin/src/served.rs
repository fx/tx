use std::path::Path;

use oxc::{
    allocator::Allocator,
    ast::ast::{
        ExportAllDeclaration, ExportFromDeclaration, Expression, ImportDeclaration,
        ImportExpression, Program,
    },
    ast_visit::{Visit, walk},
    codegen::Codegen,
    parser::Parser,
    span::{GetSpan, SourceType, Span},
    str::JSStr,
    transformer::{Module, TransformOptions},
};
use serde_json::{Map, Value};

use crate::{
    failure::{Cause, Failure},
    strip::{Lines, contained, transformed},
};

pub const MODULE_STACK: usize = 256 * 1024 * 1024;
const NESTING: usize = 10_000;
const MARK: char = '\u{feff}';
const SOURCE: &str = "@jsxImportSource";
const PRAGMA: &str = "@jsx";
const CHOOSERS: [&str; 3] = ["@jsx", "@jsxFrag", "@jsxRuntime"];
const SPACES: [char; 6] = [' ', '\t', '\r', '\n', '\u{b}', '\u{c}'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    TypeScript,
    Jsx,
    JavaScript,
}

impl Dialect {
    #[must_use]
    pub fn of(path: &str) -> Option<Self> {
        match Path::new(path).extension()?.to_str()? {
            "ts" | "mts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Jsx),
            "js" | "mjs" => Some(Self::JavaScript),
            _ => None,
        }
    }

    fn source_type(self) -> SourceType {
        match self {
            Self::TypeScript => SourceType::ts().with_module(true),
            Self::Jsx => SourceType::tsx().with_module(true),
            Self::JavaScript => SourceType::mjs(),
        }
    }
}

type Place = (u32, u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleImport {
    pub specifier: String,
    pub dynamic: bool,
    pub place: Option<Place>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub code: String,
    pub imports: Vec<ModuleImport>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleProblem {
    pub problem: String,
    pub file: String,
    pub place: Option<Place>,
}

fn object<const N: usize>(members: [(&str, Value); N], place: Option<Place>) -> Value {
    let placed = place.map(|(line, column)| [("line", line.into()), ("column", column.into())]);
    let members: Map<String, Value> = members
        .into_iter()
        .chain(placed.into_iter().flatten())
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    Value::Object(members)
}

impl Served {
    #[must_use]
    pub fn to_value(&self) -> Value {
        let imports: Vec<Value> = self
            .imports
            .iter()
            .map(|import| {
                let members = [
                    ("specifier", import.specifier.as_str().into()),
                    ("dynamic", import.dynamic.into()),
                ];
                object(members, import.place)
            })
            .collect();
        object(
            [
                ("code", self.code.as_str().into()),
                ("imports", imports.into()),
            ],
            None,
        )
    }
}

impl ModuleProblem {
    #[must_use]
    pub fn to_value(&self) -> Value {
        let members = [
            ("problem", self.problem.as_str().into()),
            ("file", self.file.as_str().into()),
        ];
        object(members, self.place)
    }
}

#[derive(Default)]
struct Imports {
    found: Vec<(Span, String, bool)>,
}

impl Imports {
    fn note(&mut self, span: Span, specifier: JSStr<'_>, dynamic: bool) {
        let units: Vec<u16> = specifier.encode_utf16().collect();
        self.found
            .push((span, String::from_utf16_lossy(&units), dynamic));
    }

    fn placed(mut self, source: &str) -> Vec<ModuleImport> {
        self.found
            .sort_by_key(|(span, ..)| (span.is_empty(), span.start));
        let (mut at, mut line, mut column) = (0, 1, 1);
        self.found
            .into_iter()
            .map(|(span, specifier, dynamic)| ModuleImport {
                specifier,
                dynamic,
                place: (!span.is_empty()).then(|| {
                    let between = Span::new(at, span.start).source_text(source);
                    at = span.start;
                    for unit in between.encode_utf16() {
                        column += 1;
                        if unit == u16::from(b'\n') {
                            (line, column) = (line + 1, 1);
                        }
                    }
                    (line, column)
                }),
            })
            .collect()
    }
}

impl<'a> Visit<'a> for Imports {
    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.note(it.source.span, it.source.value, false);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        self.note(it.source.span, it.source.value, false);
    }

    fn visit_export_all_declaration(&mut self, it: &ExportAllDeclaration<'a>) {
        self.note(it.source.span, it.source.value, false);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        let source = it.source.without_parentheses();
        let named = match source {
            Expression::StringLiteral(literal) => Some(literal.value),
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                template.quasis.first().and_then(|quasi| quasi.value.cooked)
            }
            _ => None,
        };
        if let Some(specifier) = named {
            self.note(source.span(), specifier, true);
        }
        walk::walk_import_expression(self, it);
    }
}

fn overnested(source: &str) -> Option<usize> {
    let mut depth = 0_usize;
    source.bytes().position(|byte| {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth > NESTING
    })
}

fn directive(word: &str) -> Option<usize> {
    word.match_indices(PRAGMA)
        .map(|(at, _)| at)
        .find(|&at| word[..at].is_empty() || word[..at].ends_with(['*', '@']))
}

fn choosers(comment: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut offset = 0;
    let mut value = false;
    for piece in comment.split_inclusive(SPACES) {
        let word = piece.trim_end_matches(SPACES);
        let at = directive(word).unwrap_or(word.len());
        let name = &word[at..];
        if !value && CHOOSERS.contains(&name) {
            found.push(offset + at);
        }
        value = piece.ends_with([' ', '\t'])
            && if value {
                word.is_empty()
            } else {
                name == SOURCE
            };
        offset += piece.len();
    }
    found
}

fn automatic(source: &str, program: &Program<'_>) -> String {
    let mut hidden = source.to_owned();
    let end = program.body.first().map_or(0, |first| first.span().start);
    for comment in &program.comments {
        let span = comment.content_span();
        if span.start >= end {
            break;
        }
        for at in choosers(span.source_text(source)) {
            let at = span.start as usize + at;
            hidden.replace_range(at..=at, " ");
        }
    }
    hidden
}

pub fn module(path: &str, bytes: &[u8], dialect: Dialect) -> Result<Served, ModuleProblem> {
    contained(path, || served(path, bytes, dialect)).map_err(|failure| ModuleProblem {
        problem: failure.message,
        file: path.to_owned(),
        place: failure
            .position
            .map(|position| (position.line, position.column)),
    })
}

fn served(path: &str, bytes: &[u8], dialect: Dialect) -> Result<Served, Failure> {
    let Ok(written) = str::from_utf8(bytes) else {
        return Err(Failure::new(Cause::Load, "the file is not valid UTF-8"));
    };
    let source = written.strip_prefix(MARK).unwrap_or(written);
    let lines = Lines::new(source);
    if let Some(offset) = overnested(source) {
        let offset = u32::try_from(offset).unwrap_or(u32::MAX);
        return Err(Failure::new(
            Cause::Load,
            format!("the file nests brackets more than {NESTING} deep"),
        )
        .at(Some(lines.position(path, offset))));
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, dialect.source_type()).parse();
    lines
        .report(path, &parsed.diagnostics)
        .map_or(Ok(()), Err)?;
    let mut program = parsed.program;
    let mut imports = Imports::default();
    if dialect == Dialect::JavaScript {
        imports.visit_program(&program);
        return Ok(Served {
            code: written.to_owned(),
            imports: imports.placed(source),
        });
    }
    program.source_text = allocator.alloc_str(&automatic(source, &program));
    let mut options = TransformOptions::default();
    options.typescript.jsx_pragma = "".into();
    options.typescript.jsx_pragma_frag = "".into();
    options.env.module = Module::Esm;
    transformed(path, &lines, &options, &allocator, &mut program)?;
    imports.visit_program(&program);
    Ok(Served {
        code: Codegen::new().build(&program).code,
        imports: imports.placed(source),
    })
}
