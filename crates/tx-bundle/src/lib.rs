mod vendor;

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};

pub const USAGE: &str = "usage: tx-bundle assemble <bindings> <web> <bundle> | tx-bundle size <bundle> <baseline> [--record] | tx-bundle vendor write <web> <registry> | tx-bundle vendor check <web> | tx-bundle vendor advisories <web> <registry>";
pub const PAGE: &str = "index.html";
pub const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; connect-src *; base-uri 'none'; form-action 'none'; object-src 'none'";
const BINDINGS: [&str; 2] = ["tx_web.js", "tx_web_bg.wasm"];
const PAGE_FILES: [&str; 2] = ["start.js", "tx.css"];
const UNPUBLISHED: &str = ".nojekyll";
const GROWTH_PERCENT: u64 = 10;

#[must_use]
pub fn page() -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>tx</title>\n<link rel=\"stylesheet\" href=\"tx.css\">\n<script type=\"module\" src=\"start.js\"></script>\n</head>\n<body></body>\n</html>\n"
    )
}

fn place(to: &Path, contents: io::Result<Vec<u8>>) -> Result<(), String> {
    contents
        .and_then(|bytes| fs::write(to, bytes))
        .map_err(|error| format!("cannot write {}: {error}", to.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let contents = fs::read(from).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot read {}: {error}", from.display()),
        )
    });
    place(to, contents)
}

pub fn assemble(bindings: &Path, web: &Path, bundle: &Path) -> Result<(), String> {
    if bundle.exists() {
        fs::remove_dir_all(bundle)
            .map_err(|error| format!("cannot clear {}: {error}", bundle.display()))?;
    }
    fs::create_dir_all(bundle)
        .map_err(|error| format!("cannot create {}: {error}", bundle.display()))?;
    for name in BINDINGS {
        copy(&bindings.join(name), &bundle.join(name))?;
    }
    for name in PAGE_FILES {
        copy(&web.join(name), &bundle.join(name))?;
    }
    place(&bundle.join(PAGE), Ok(page().into_bytes()))?;
    place(&bundle.join(UNPUBLISHED), Ok(Vec::new()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub raw: u64,
    pub compressed: u64,
}

fn compressed(bytes: &[u8]) -> io::Result<u64> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(bytes)?;
    let compressed = encoder.finish()?;
    Ok(u64::try_from(compressed.len()).unwrap_or(u64::MAX))
}

pub fn measure(bundle: &Path) -> Result<Sizes, String> {
    let unreadable = |error: io::Error| format!("cannot measure {}: {error}", bundle.display());
    let mut entries = fs::read_dir(bundle)
        .map_err(unreadable)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(unreadable)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let mut sizes = Sizes::default();
    for entry in entries {
        let bytes = fs::read(entry.path()).map_err(unreadable)?;
        sizes.raw += u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        sizes.compressed += compressed(&bytes).map_err(unreadable)?;
    }
    Ok(sizes)
}

fn baseline(path: &Path) -> Result<u64, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read the size baseline {}: {error}", path.display()))?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|recorded| recorded.get("compressed")?.as_u64())
        .ok_or_else(|| {
            format!(
                "the size baseline {} records no compressed size",
                path.display()
            )
        })
}

#[must_use]
pub fn allowance(baseline: u64) -> u64 {
    baseline + baseline * GROWTH_PERCENT / 100
}

fn report(sizes: Sizes, recorded: u64) -> Vec<String> {
    vec![
        String::from("| | bytes |"),
        String::from("| --- | ---: |"),
        format!("| raw | {} |", sizes.raw),
        format!("| compressed | {} |", sizes.compressed),
        format!("| compressed baseline | {recorded} |"),
        format!("| compressed allowance | {} |", allowance(recorded)),
    ]
}

fn summarise(summary: Option<&Path>, lines: &[String]) -> Result<(), String> {
    let Some(summary) = summary else {
        return Ok(());
    };
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(summary)
        .and_then(|mut file| writeln!(file, "### Web bundle size\n\n{}\n", lines.join("\n")))
        .map_err(|error| format!("cannot write the step summary: {error}"))
}

fn size(
    bundle: &Path,
    recorded: &Path,
    record: bool,
    summary: Option<&Path>,
) -> Result<Vec<String>, (u8, Vec<String>)> {
    let failed = |message: String| (2, vec![message]);
    let sizes = measure(bundle).map_err(failed)?;
    if record {
        let text = format!("{}\n", json!({ "compressed": sizes.compressed }));
        fs::write(recorded, text).map_err(|error| {
            failed(format!(
                "cannot record the size baseline {}: {error}",
                recorded.display()
            ))
        })?;
    }
    let base = baseline(recorded).map_err(failed)?;
    let mut lines = report(sizes, base);
    summarise(summary, &lines).map_err(failed)?;
    if sizes.compressed > allowance(base) {
        lines.push(format!(
            "the compressed bundle grew more than {GROWTH_PERCENT}% over its baseline; shrink it, or record a new baseline with --record and say why in the pull request"
        ));
        return Err((1, lines));
    }
    Ok(lines)
}

#[must_use]
pub fn run(arguments: &[String], summary: Option<&Path>) -> (u8, Vec<String>) {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match arguments.as_slice() {
        ["assemble", bindings, web, bundle] => {
            assemble(Path::new(bindings), Path::new(web), Path::new(bundle))
                .map(|()| vec![format!("assembled the web bundle in {bundle}")])
                .map_err(|message| (2, vec![message]))
        }
        ["size", bundle, recorded] => size(Path::new(bundle), Path::new(recorded), false, summary),
        ["size", bundle, recorded, "--record"] => {
            size(Path::new(bundle), Path::new(recorded), true, summary)
        }
        ["vendor", arguments @ ..] => {
            vendor::run(arguments).unwrap_or_else(|| Err((2, vec![USAGE.to_owned()])))
        }
        _ => Err((2, vec![USAGE.to_owned()])),
    };
    match outcome {
        Ok(lines) => (0, lines),
        Err((code, lines)) => (code, lines),
    }
}
