use std::{fmt, fs, io, path::Path};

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
    Nothing,
    Title,
    Description,
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_SMART_PUNCTUATION
}

pub fn summary(markdown: &str) -> Result<Summary, String> {
    let mut summary = Summary::default();
    let mut reading = Reading::Nothing;
    for event in Parser::new_ext(markdown, options()) {
        match event {
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            }) if summary.title.is_empty() => reading = Reading::Title,
            Event::Start(Tag::Paragraph) if summary.description.is_empty() => {
                reading = Reading::Description;
            }
            Event::End(TagEnd::Heading(_) | TagEnd::Paragraph) => reading = Reading::Nothing,
            Event::Text(text) | Event::Code(text) => match reading {
                Reading::Title => summary.title.push_str(&text),
                Reading::Description => summary.description.push_str(&text),
                Reading::Nothing => {}
            },
            Event::SoftBreak if reading == Reading::Description => {
                summary.description.push(' ');
            }
            _ => {}
        }
    }
    if summary.title.is_empty() || summary.description.is_empty() {
        return Err(format!(
            "{SOURCE} must open with a level-one heading and a paragraph, which become the page title and description"
        ));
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

pub fn build(site: &Path, out: &Path) -> Result<Vec<String>, String> {
    let source = site.join(SOURCE);
    let markdown = describe(
        fs::read_to_string(&source),
        format_args!("cannot read {}", source.display()),
    )?;
    let page = page(&markdown)?;
    describe(
        fs::create_dir_all(out),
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
        [site, out] => match build(&root.join(site), &root.join(out)) {
            Ok(lines) => (0, lines),
            Err(message) => (1, vec![format!("tx-site: {message}")]),
        },
        _ => (2, vec![USAGE.to_owned()]),
    }
}
