use std::{
    collections::HashMap,
    panic::{self, UnwindSafe},
    path::Path,
};

use oxc::{
    allocator::Allocator,
    codegen::{Codegen, CodegenOptions},
    diagnostics::Diagnostics,
    parser::Parser,
    semantic::SemanticBuilder,
    span::{LabeledSpan, SourceType},
    str::JSStr,
    transformer::{TransformOptions, Transformer},
    transformer_plugins::ModuleRunnerTransform,
};
use oxc_sourcemap::SourceMap;

use crate::failure::{Cause, Failure, Position, shortened};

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

struct Lines<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(index, _)| index + 1))
            .collect();
        Self { source, starts }
    }

    fn position(&self, file: &str, offset: u32) -> Position {
        let offset = (offset as usize).min(self.source.len());
        let line = self.starts.partition_point(|start| *start <= offset);
        let start = self
            .starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        let column = self
            .source
            .get(start..offset)
            .unwrap_or_default()
            .encode_utf16()
            .count();
        Position {
            file: file.to_owned(),
            line: u32::try_from(line).unwrap_or(u32::MAX),
            column: u32::try_from(column + 1).unwrap_or(u32::MAX),
        }
    }

    fn report(&self, file: &str, diagnostics: &Diagnostics) -> Option<Failure> {
        let diagnostic = diagnostics.first()?;
        let offset = diagnostic.labels.first().map_or(0, LabeledSpan::offset);
        Some(
            Failure::new(Cause::Load, shortened(&diagnostic.message))
                .at(Some(self.position(file, offset))),
        )
    }
}

fn contained<T>(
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
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(&program)
        .semantic
        .into_scoping();
    let options = TransformOptions::default();
    let transformed = Transformer::new(&allocator, Path::new(name), &options)
        .build_with_scoping(scoping, &mut program);
    lines
        .report(name, &transformed.diagnostics)
        .map_or(Ok(()), Err)?;
    let (imports, dynamic) = if form == Form::Runner {
        let (imports, dynamic) =
            ModuleRunnerTransform::new().transform(&allocator, &mut program, transformed.scoping);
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
