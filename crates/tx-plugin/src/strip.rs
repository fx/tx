use std::{collections::HashMap, path::Path};

use oxc::{
    allocator::Allocator,
    codegen::{Codegen, CodegenOptions},
    diagnostics::Diagnostics,
    parser::Parser,
    semantic::SemanticBuilder,
    span::{LabeledSpan, SourceType},
    transformer::{TransformOptions, Transformer},
};
use oxc_sourcemap::SourceMap;

use crate::failure::{Cause, Failure, Position};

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
            Failure::new(Cause::Load, diagnostic.message.to_string())
                .at(Some(self.position(file, offset))),
        )
    }
}

pub fn strip(name: &str, source: &str, language: Language) -> Result<Stripped, Failure> {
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
    })
}

impl Stripped {
    #[must_use]
    pub fn original(&self, line: u32, column: u32) -> Option<Position> {
        let table = self.map.generate_lookup_table();
        let token =
            self.map
                .lookup_token_approx(&table, line.checked_sub(1)?, column.saturating_sub(1))?;
        Some(Position {
            file: self.name.clone(),
            line: token.get_src_line() + 1,
            column: token.get_src_col() + 1,
        })
    }

    #[must_use]
    pub fn request(&self, specifier: &str) -> Option<Position> {
        self.requests.get(specifier).cloned()
    }
}
