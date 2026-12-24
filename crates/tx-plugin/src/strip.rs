use std::{
    collections::HashMap,
    panic::{self, UnwindSafe},
    path::Path,
};

use oxc::{
    allocator::{Allocator, ArenaVec, ReplaceWith},
    ast::{
        ast::{
            ArrayExpressionElement, BindingIdentifier, Expression, IdentifierReference,
            ImportExpression, Program,
        },
        builder::AstBuilder,
    },
    ast_visit::{Visit, VisitMut, walk_mut},
    codegen::{Codegen, CodegenOptions},
    diagnostics::Diagnostics,
    parser::Parser,
    semantic::{Scoping, SemanticBuilder},
    span::{GetSpan, SourceType, Span},
    str::JSStr,
    transformer::{TransformOptions, Transformer},
    transformer_plugins::ModuleRunnerTransform,
};
use oxc_sourcemap::SourceMap;

use crate::failure::{Cause, Failure, Position, shortened};

const HOOKS: &str = "__vite_ssr_";
const LINE_ENDS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    TypeScript,
    JavaScript,
}

impl Language {
    pub fn of(name: &str) -> Option<Self> {
        match Path::new(name).extension()?.to_str()? {
            "ts" | "mts" => Some(Self::TypeScript),
            "js" | "mjs" => Some(Self::JavaScript),
            _ => None,
        }
    }
}

pub struct Stripped {
    pub code: String,
    map: SourceMap<'static>,
    requests: HashMap<String, Position>,
    name: String,
    pub imports: Vec<String>,
    pub dynamic: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    #[cfg(not(target_family = "wasm"))]
    Module,
    Runner,
}

pub(crate) fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

pub(crate) struct Lines<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(
                source
                    .match_indices(LINE_ENDS)
                    .map(|(index, end)| (end, index + end.len()))
                    .filter(|&(end, next)| end != "\r" || !source[next..].starts_with('\n'))
                    .map(|(_, next)| next),
            )
            .collect();
        Self { source, starts }
    }

    pub(crate) fn line(&self, offset: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|start| *start <= offset);
        (line, self.starts[line - 1])
    }

    pub(crate) fn units(&self, from: usize, to: usize) -> usize {
        self.source
            .get(from..to)
            .unwrap_or_default()
            .encode_utf16()
            .count()
    }

    pub(crate) fn position(&self, file: &str, offset: u32) -> Position {
        let offset = (offset as usize).min(self.source.len());
        let (line, start) = self.line(offset);
        Position {
            file: file.to_owned(),
            line: number(line),
            column: number(self.units(start, offset) + 1),
        }
    }

    pub(crate) fn report(&self, file: &str, diagnostics: &Diagnostics) -> Option<Failure> {
        let diagnostic = diagnostics.first()?;
        let label = diagnostic.labels.first();
        Some(
            Failure::new(Cause::Load, shortened(&diagnostic.message))
                .at(label.map(|label| self.position(file, label.offset()))),
        )
    }
}

pub(crate) fn contained<T>(
    name: &str,
    work: impl FnOnce() -> Result<T, Failure> + UnwindSafe,
) -> Result<T, Failure> {
    panic::catch_unwind(work).unwrap_or_else(|_| {
        Err(Failure::new(
            Cause::Load,
            format!("cannot load {name}: the TypeScript transformer failed on it"),
        ))
    })
}

#[derive(Default)]
struct Reserved {
    first: Option<(u32, String)>,
}

impl Reserved {
    fn note(&mut self, span: Span, name: &str) {
        let earlier = self.first.as_ref().is_none_or(|(at, _)| span.start < *at);
        if name.starts_with(HOOKS) && earlier {
            self.first = Some((span.start, name.to_owned()));
        }
    }
}

impl<'a> Visit<'a> for Reserved {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.note(it.span, &it.name);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.note(it.span, &it.name);
    }
}

fn reserved(name: &str, lines: &Lines<'_>, program: &Program<'_>) -> Result<(), Failure> {
    let mut found = Reserved::default();
    found.visit_program(program);
    found.first.map_or(Ok(()), |(offset, hook)| {
        Err(Failure::new(
            Cause::Load,
            format!("cannot load {name}: the name {hook} is reserved by the host on the web"),
        )
        .at(Some(lines.position(name, offset))))
    })
}

struct Computed<'a> {
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for Computed<'a> {
    fn visit_import_expression(&mut self, it: &mut ImportExpression<'a>) {
        walk_mut::walk_import_expression(self, it);
        let span = it.source.span();
        let builder = &self.builder;
        let cooked = match &it.source {
            Expression::StringLiteral(_) => return,
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                template.quasis.first().and_then(|quasi| quasi.value.cooked)
            }
            _ => None,
        };
        it.source.replace_with(|source| {
            if let Some(value) = cooked {
                return Expression::new_string_literal(span, value, None, builder);
            }
            let element = ArrayExpressionElement::from(source);
            Expression::new_array_expression(
                span,
                ArenaVec::from_value_in(element, builder),
                builder,
            )
        });
    }
}

fn specifiers<'a>(requested: impl IntoIterator<Item = JSStr<'a>>) -> Vec<String> {
    let mut named: Vec<String> = requested
        .into_iter()
        .filter_map(JSStr::as_str)
        .map(str::to_owned)
        .collect();
    named.sort();
    named
}

#[cfg(not(target_family = "wasm"))]
pub fn strip(name: &str, source: &str, language: Language) -> Result<Stripped, Failure> {
    contained(name, || transform(name, source, language, Form::Module))
}

pub fn strip_for_runner(name: &str, source: &str, language: Language) -> Result<Stripped, Failure> {
    contained(name, || transform(name, source, language, Form::Runner))
}

fn transform(
    name: &str,
    source: &str,
    language: Language,
    form: Form,
) -> Result<Stripped, Failure> {
    let allocator = Allocator::default();
    let source_type = match language {
        Language::TypeScript => SourceType::ts(),
        Language::JavaScript => SourceType::mjs(),
    };
    let lines = Lines::new(source);
    let parsed = Parser::new(&allocator, source, source_type).parse();
    lines
        .report(name, &parsed.diagnostics)
        .map_or(Ok(()), Err)?;
    let requests = parsed
        .module_record
        .requested_modules
        .iter()
        .filter_map(|(specifier, requests)| {
            let first = requests.first()?;
            Some((
                specifier.to_string(),
                lines.position(name, first.span.start),
            ))
        })
        .collect();
    let mut program = parsed.program;
    if form == Form::Runner {
        reserved(name, &lines, &program)?;
    }
    let options = TransformOptions::default();
    let scoping = transformed(name, &lines, &options, &allocator, &mut program)?;
    let (imports, dynamic) = if form == Form::Runner {
        Computed {
            builder: AstBuilder::new(&allocator),
        }
        .visit_program(&mut program);
        let (imports, dynamic) =
            ModuleRunnerTransform::new().transform(&allocator, &mut program, scoping);
        (specifiers(imports), specifiers(dynamic))
    } else {
        (Vec::new(), Vec::new())
    };
    let generated = Codegen::new()
        .with_options(CodegenOptions {
            source_map_path: Some(name.into()),
            ..CodegenOptions::default()
        })
        .build(&program);
    Ok(Stripped {
        code: generated.code,
        map: generated.map.unwrap_or_default().into_owned(),
        requests,
        name: name.to_owned(),
        imports,
        dynamic,
    })
}

pub(crate) fn transformed<'a>(
    name: &str,
    lines: &Lines<'_>,
    options: &TransformOptions,
    allocator: &'a Allocator,
    program: &mut Program<'a>,
) -> Result<Scoping, Failure> {
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(program)
        .semantic
        .into_scoping();
    let done =
        Transformer::new(allocator, Path::new(name), options).build_with_scoping(scoping, program);
    lines
        .report(name, &done.diagnostics)
        .map_or(Ok(done.scoping), Err)
}

impl Stripped {
    #[must_use]
    pub fn original(&self, line: u32, column: u32) -> Option<Position> {
        let map = &self.map;
        let found = panic::catch_unwind(|| {
            let table = map.generate_lookup_table();
            map.lookup_token_approx(&table, line.checked_sub(1)?, column.saturating_sub(1))
                .map(|token| (token.get_src_line(), token.get_src_col()))
        });
        let (source_line, source_column) = found.ok().flatten()?;
        Some(Position {
            file: self.name.clone(),
            line: source_line.saturating_add(1),
            column: source_column.saturating_add(1),
        })
    }

    #[must_use]
    pub fn request(&self, specifier: &str) -> Option<Position> {
        self.requests.get(specifier).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::contained;
    use crate::failure::{Cause, Failure};

    #[test]
    fn a_panic_while_stripping_is_a_load_failure_of_that_module() {
        let failure = contained::<()>("lib.ts", || panic!("a transformer defect"))
            .expect_err("the panic is contained");
        assert_eq!(
            failure,
            Failure::new(
                Cause::Load,
                "cannot load lib.ts: the TypeScript transformer failed on it"
            )
        );
    }
}
