use std::{
    collections::BTreeMap,
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

pub const USAGE: &str = "usage: tx-site <site> <repository> <out>";
pub const SOURCE: &str = "index.md";
pub const PAGE: &str = "index.html";
pub const COPIED: [&str; 3] = ["site.css", "favicon.svg", "CNAME"];
pub const REPOSITORY: &str = "https://github.com/fx/tx";
pub const BRANCH: &str = "main";
pub const GUIDE: &str = "docs/manual/plugins.md";
pub const SPECS: &str = "docs/specs";
pub const SPEC: &str = "index.md";
pub const LLMS: &str = "llms.txt";
pub const LLMS_FULL: &str = "llms-full.txt";
const LINKS: usize = 40;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub anchor: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub path: String,
    pub title: String,
}

fn level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[must_use]
pub fn anchor(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric() || matches!(character, ' ' | '-' | '_'))
        .flat_map(char::to_lowercase)
        .map(|character| if character == ' ' { '-' } else { character })
        .collect()
}

#[must_use]
pub fn headings(markdown: &str) -> Vec<Heading> {
    let mut found: Vec<Heading> = Vec::new();
    let mut open: Option<(u8, String)> = None;
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { level: at, .. }) => {
                open = Some((level(at), String::new()));
            }
            Event::Text(more) | Event::Code(more) => {
                if let Some((_, text)) = &mut open {
                    text.push_str(&more);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                let (level, text) = open.take().unwrap_or_default();
                let base = anchor(&text);
                let count = seen.entry(base.clone()).or_default();
                let anchor = match *count {
                    0 => base,
                    repeated => format!("{base}-{repeated}"),
                };
                *count += 1;
                found.push(Heading {
                    level,
                    text,
                    anchor,
                });
            }
            _ => {}
        }
    }
    found
}

#[must_use]
pub fn llms(summary: &Summary, guide: &str, specs: &[Spec]) -> String {
    let mut lines = vec![
        format!("# {}", summary.title),
        String::new(),
        format!("> {}", summary.description),
        String::new(),
    ];
    let found = headings(guide);
    let title = found
        .iter()
        .find(|heading| heading.level == 1)
        .map_or(GUIDE, |heading| heading.text.as_str());
    lines.push(format!("## {title}"));
    lines.push(String::new());
    lines.push(format!("- [{title}]({REPOSITORY}/raw/{BRANCH}/{GUIDE})"));
    lines.extend(
        found
            .iter()
            .filter(|heading| heading.level == 2)
            .map(|heading| {
                format!(
                    "- [{}]({REPOSITORY}/blob/{BRANCH}/{GUIDE}#{})",
                    heading.text, heading.anchor
                )
            }),
    );
    lines.push(format!("- [{LLMS_FULL}]({LLMS_FULL})"));
    if !specs.is_empty() {
        lines.push(String::new());
        lines.push("## Specs".to_owned());
        lines.push(String::new());
        lines.extend(specs.iter().map(|spec| {
            format!(
                "- [{}]({REPOSITORY}/raw/{BRANCH}/{})",
                spec.title, spec.path
            )
        }));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn titled(path: &Path) -> Result<String, String> {
    let markdown = describe(
        fs::read_to_string(path),
        format_args!("cannot read {}", path.display()),
    )?;
    headings(&markdown)
        .into_iter()
        .find(|heading| heading.level == 1)
        .map(|heading| heading.text)
        .filter(|title| !title.is_empty())
        .ok_or_else(|| {
            format!(
                "{} must have a level-one heading, its title",
                path.display()
            )
        })
}

pub fn specs(repository: &Path) -> Result<Vec<Spec>, String> {
    let directory = repository.join(SPECS);
    let entries = describe(
        fs::read_dir(&directory),
        format_args!("cannot read {}", directory.display()),
    )?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = describe(
            entry,
            format_args!("cannot read an entry of {}", directory.display()),
        )?;
        let path = entry.path();
        let metadata = describe(
            fs::metadata(&path),
            format_args!("cannot read {}", path.display()),
        )?;
        if metadata.is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort_unstable();
    names
        .into_iter()
        .map(|name| {
            let path = format!("{SPECS}/{name}/{SPEC}");
            titled(&repository.join(&path)).map(|title| Spec { path, title })
        })
        .collect()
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

fn parts(path: &Path) -> Vec<PathBuf> {
    path.components()
        .filter(|component| *component != Component::CurDir)
        .rev()
        .map(|component| PathBuf::from(component.as_os_str()))
        .collect()
}

fn passed(input: &Path) -> io::Result<Vec<PathBuf>> {
    let mut passed = vec![input.to_path_buf()];
    let mut pending = parts(input);
    let mut current = PathBuf::new();
    let mut links = 0;
    while let Some(part) = pending.pop() {
        if part.as_os_str() == ".." {
            current.pop();
            continue;
        }
        let next = current.join(&part);
        passed.push(next.clone());
        if fs::symlink_metadata(&next)?.file_type().is_symlink() {
            links += 1;
            if links > LINKS {
                return Err(io::Error::other("too many symbolic links"));
            }
            pending.extend(parts(&fs::read_link(&next)?));
        } else {
            current = next;
        }
    }
    Ok(passed)
}

fn clear(inputs: &[PathBuf], root: &Path, out: &Path) -> Result<PathBuf, String> {
    let target = confined(root, out)?;
    if fs::symlink_metadata(&target).is_err() {
        return Ok(target);
    }
    let given = root.join(out);
    for input in inputs {
        let passed = describe(
            passed(input),
            format_args!(
                "refusing to replace {}: cannot resolve {}",
                out.display(),
                input.display()
            ),
        )?;
        if let Some(inside) = passed
            .iter()
            .find(|path| path.starts_with(&target) || path.starts_with(&given))
        {
            return Err(format!(
                "refusing to replace {}: reading {} passes through {}, which is or lies inside it",
                out.display(),
                input.display(),
                inside.display()
            ));
        }
    }
    describe(
        fs::remove_dir_all(&target),
        format_args!("cannot clear {}", target.display()),
    )?;
    Ok(target)
}

pub fn build(
    site: &Path,
    repository: &Path,
    root: &Path,
    out: &Path,
) -> Result<Vec<String>, String> {
    let source = site.join(SOURCE);
    let markdown = describe(
        fs::read_to_string(&source),
        format_args!("cannot read {}", source.display()),
    )?;
    let page = page(&markdown)?;
    let guide_path = repository.join(GUIDE);
    let guide = describe(
        fs::read_to_string(&guide_path),
        format_args!("cannot read {}", guide_path.display()),
    )?;
    let specs = specs(repository)?;
    let index = llms(&summary(&markdown)?, &guide, &specs);
    let inputs: Vec<PathBuf> = [
        repository.to_path_buf(),
        site.to_path_buf(),
        source,
        guide_path,
        repository.join(SPECS),
    ]
    .into_iter()
    .chain(COPIED.iter().map(|name| site.join(name)))
    .chain(specs.iter().map(|spec| repository.join(&spec.path)))
    .collect();
    let out = clear(&inputs, root, out)?;
    describe(
        fs::create_dir_all(&out),
        format_args!("cannot create {}", out.display()),
    )?;
    describe(
        fs::write(out.join(PAGE), page),
        format_args!("cannot write {}", out.join(PAGE).display()),
    )?;
    for (name, text) in [(LLMS, index.as_str()), (LLMS_FULL, guide.as_str())] {
        describe(
            fs::write(out.join(name), text),
            format_args!("cannot write {}", out.join(name).display()),
        )?;
    }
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
        [site, repository, out] => match build(
            &root.join(site),
            &root.join(repository),
            root,
            Path::new(out),
        ) {
            Ok(lines) => (0, lines),
            Err(message) => (1, vec![format!("tx-site: {message}")]),
        },
        _ => (2, vec![USAGE.to_owned()]),
    }
}
