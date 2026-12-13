use std::{
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

pub const USAGE: &str = "usage: tx-site <site> <out>";
pub const SOURCE: &str = "index.md";
pub const PAGE: &str = "index.html";
pub const COPIED: [&str; 3] = ["site.css", "favicon.svg", "CNAME"];

fn describe<T>(result: io::Result<T>, context: fmt::Arguments<'_>) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub title: String,
    pub description: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Opening,
    Title,
    AfterTitle,
    Description,
}

fn incomplete() -> String {
    format!(
        "{SOURCE} must open with a level-one heading and a paragraph, which become the page title and description"
    )
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_SMART_PUNCTUATION
}

pub fn summary(markdown: &str) -> Result<Summary, String> {
    let mut summary = Summary::default();
    let mut reading = Reading::Opening;
    for event in Parser::new_ext(markdown, options()) {
        match (reading, event) {
            (
                Reading::Opening,
                Event::Start(Tag::Heading {
                    level: HeadingLevel::H1,
                    ..
                }),
            ) => reading = Reading::Title,
            (Reading::Opening, _) => {
                return Err(format!(
                    "{SOURCE} must open with its level-one heading, which becomes the page title, with nothing before it"
                ));
            }
            (Reading::Title, Event::End(TagEnd::Heading(_))) => reading = Reading::AfterTitle,
            (Reading::AfterTitle, Event::Start(Tag::Paragraph)) => reading = Reading::Description,
            (Reading::AfterTitle, _) => {
                return Err(format!(
                    "{SOURCE} must follow its level-one heading directly with the paragraph that becomes the page description"
                ));
            }
            (Reading::Description, Event::End(TagEnd::Paragraph)) => break,
            (Reading::Title, Event::Text(text) | Event::Code(text)) => {
                summary.title.push_str(&text);
            }
            (Reading::Description, Event::Text(text) | Event::Code(text)) => {
                summary.description.push_str(&text);
            }
            (Reading::Description, Event::SoftBreak) => summary.description.push(' '),
            _ => {}
        }
    }
    if summary.title.is_empty() || summary.description.is_empty() {
        return Err(incomplete());
    }
    Ok(summary)
}

#[must_use]
pub fn attribute(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

pub fn page(markdown: &str) -> Result<String, String> {
    let summary = summary(markdown)?;
    let mut content = String::new();
    html::push_html(&mut content, Parser::new_ext(markdown, options()));
    Ok(format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<meta name=\"description\" content=\"{description}\">\n<meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{description}\">\n<link rel=\"icon\" type=\"image/svg+xml\" href=\"favicon.svg\">\n<link rel=\"stylesheet\" href=\"site.css\">\n</head>\n<body>\n<main>\n{content}</main>\n</body>\n</html>\n",
        title = attribute(&summary.title),
        description = attribute(&summary.description),
    ))
}

#[must_use]
pub fn contained(path: &Path) -> bool {
    path.components().next().is_some()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub fn confined(root: &Path, out: &Path) -> Result<PathBuf, String> {
    if !contained(out) {
        return Err(format!(
            "the output directory {} must be a relative path below the working directory, because every build replaces it",
            out.display()
        ));
    }
    let base = describe(
        fs::canonicalize(root),
        format_args!("cannot resolve the working directory {}", root.display()),
    )?;
    let mut existing = base.clone();
    let mut problem = None;
    for component in out.components() {
        let prefix = existing.join(component);
        let Ok(metadata) = fs::symlink_metadata(&prefix) else {
            break;
        };
        if metadata.file_type().is_symlink() {
            problem = Some(format!("{} is a symbolic link", prefix.display()));
            break;
        }
        if !metadata.is_dir() {
            problem = Some(format!("{} is not a directory", prefix.display()));
            break;
        }
        existing = prefix;
    }
    let resolved = fs::canonicalize(&existing).ok();
    let escaped = (resolved.as_ref() != Some(&existing))
        .then_some(format!("{} resolves elsewhere", existing.display()));
    if let Some(problem) = problem.or(escaped) {
        return Err(format!("refusing to replace {}: {problem}", out.display()));
    }
    Ok(base.join(out))
}

fn clear(site: &Path, root: &Path, out: &Path) -> Result<PathBuf, String> {
    let target = confined(root, out)?;
    if fs::symlink_metadata(&target).is_err() {
        return Ok(target);
    }
    if fs::canonicalize(site)
        .ok()
        .is_none_or(|site| site.starts_with(&target))
    {
        return Err(format!(
            "refusing to replace {}: it holds the site sources",
            out.display()
        ));
    }
    describe(
        fs::remove_dir_all(&target),
        format_args!("cannot clear {}", target.display()),
    )?;
    Ok(target)
}

pub fn build(site: &Path, root: &Path, out: &Path) -> Result<Vec<String>, String> {
    let source = site.join(SOURCE);
    let markdown = describe(
        fs::read_to_string(&source),
        format_args!("cannot read {}", source.display()),
    )?;
    let page = page(&markdown)?;
    let out = clear(site, root, out)?;
    describe(
        fs::create_dir_all(&out),
        format_args!("cannot create {}", out.display()),
    )?;
    describe(
        fs::write(out.join(PAGE), page),
        format_args!("cannot write {}", out.join(PAGE).display()),
    )?;
    for name in COPIED {
        describe(
            fs::copy(site.join(name), out.join(name)),
            format_args!("cannot copy {}", site.join(name).display()),
        )?;
    }
    Ok(vec![format!("built the site in {}", out.display())])
}

#[must_use]
pub fn run(arguments: &[String], root: &Path) -> (u8, Vec<String>) {
    match arguments {
        [site, out] => match build(&root.join(site), root, Path::new(out)) {
            Ok(lines) => (0, lines),
            Err(message) => (1, vec![format!("tx-site: {message}")]),
        },
        _ => (2, vec![USAGE.to_owned()]),
    }
}
