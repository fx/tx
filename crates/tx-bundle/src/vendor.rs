use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt::Write as _,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use reqwest::{
    blocking::{Client, RequestBuilder},
    header::CONTENT_TYPE,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tar::Archive;

pub const RECORD: &str = "react/vendor.json";
const MODULES: &str = "react";
const LICENCE: &str = "LICENSE";
const ADVISORIES: &str = "-/npm/v1/security/advisories/bulk";
const PATIENCE: Duration = Duration::from_secs(60);
const PROBLEMS: u8 = 1;
const FAILED: u8 = 2;
const DECLARED: [Declared; 5] = [
    Declared {
        module: "csstype",
        package: "csstype",
        source: "index.d.ts",
    },
    Declared {
        module: "react",
        package: "@types/react",
        source: "index.d.ts",
    },
    Declared {
        module: "react/jsx-runtime",
        package: "@types/react",
        source: "jsx-runtime.d.ts",
    },
    Declared {
        module: "react-dom",
        package: "@types/react-dom",
        source: "index.d.ts",
    },
    Declared {
        module: "react-dom/client",
        package: "@types/react-dom",
        source: "client.d.ts",
    },
];

struct Declared {
    module: &'static str,
    package: &'static str,
    source: &'static str,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Package {
    name: String,
    version: String,
    integrity: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Module {
    file: String,
    name: String,
    package: String,
    source: String,
    needs: Vec<String>,
    sha256: String,
    exports: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Whole {
    file: String,
    packages: Vec<String>,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Acceptance {
    advisory: String,
    reason: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    packages: Vec<Package>,
    modules: Vec<Module>,
    licence: Whole,
    declarations: Whole,
    accepted: Vec<Acceptance>,
}

#[derive(Deserialize)]
struct Advisory {
    url: String,
    title: String,
    severity: String,
}

type Files = BTreeMap<String, Vec<u8>>;
type Failure = Box<dyn Error>;
type Outcome = Result<Vec<String>, (u8, Vec<String>)>;

fn causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        let _ = write!(text, ": {error}");
        cause = error.source();
    }
    text
}

fn concluded(problems: Vec<String>, settled: String) -> Outcome {
    if problems.is_empty() {
        Ok(vec![settled])
    } else {
        Err((PROBLEMS, problems))
    }
}

fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names: BTreeSet<&str> = names.collect();
    names.into_iter().map(str::to_owned).collect()
}

fn declared() -> Vec<String> {
    distinct(DECLARED.iter().map(|declared| declared.package))
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

fn load(web: &Path) -> Result<Record, String> {
    let path = web.join(RECORD);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let record: Record = serde_json::from_str(&text)
        .map_err(|error| format!("{} is not a vendor record: {error}", path.display()))?;
    match record.repeated() {
        Some(repeated) => Err(format!("{} names the {repeated} twice", path.display())),
        None => Ok(record),
    }
}

fn first_repeated<'a>(names: &[&'a str]) -> Option<&'a str> {
    let mut met = BTreeSet::new();
    names.iter().find(|name| !met.insert(**name)).copied()
}

fn rendered(record: &Record) -> Result<Vec<u8>, Failure> {
    let text = serde_json::to_string_pretty(record)?;
    Ok(format!("{text}\n").into_bytes())
}

impl Record {
    fn repeated(&self) -> Option<String> {
        let packages: Vec<&str> = self.packages.iter().map(|one| one.name.as_str()).collect();
        let modules: Vec<&str> = self.modules.iter().map(|one| one.name.as_str()).collect();
        let mut files: Vec<&str> = self.modules.iter().map(|one| one.file.as_str()).collect();
        files.extend([
            RECORD,
            self.licence.file.as_str(),
            self.declarations.file.as_str(),
        ]);
        [("package", packages), ("module", modules), ("file", files)]
            .iter()
            .find_map(|(kind, names)| Some(format!("{kind} {}", first_repeated(names)?)))
    }

    fn package(&self, name: &str) -> Result<&Package, String> {
        self.packages
            .iter()
            .find(|package| package.name == name)
            .ok_or_else(|| format!("the record names no package {name}"))
    }

    fn prelude(&self, module: &Module) -> Result<String, String> {
        let mut imports = String::new();
        let mut answers = Vec::new();
        for need in &module.needs {
            let needed = self
                .modules
                .iter()
                .find(|candidate| candidate.name == *need)
                .ok_or_else(|| format!("the record names no module {need}"))?;
            let binding = format!("$from_{}", need.replace(['-', '/'], "_"));
            let file = needed.file.rsplit('/').next().unwrap_or_default();
            let _ = writeln!(imports, "import {binding} from \"./{file}\";");
            answers.push(format!("[\"{need}\", {binding}]"));
        }
        Ok(format!(
            "{imports}const module = {{ exports: {{}} }};\nconst exports = module.exports;\nconst require = (name) => {{\n  const found = new Map([{}]).get(name);\n  if (found === undefined) throw new Error(`${{name}} is not vendored`);\n  return found;\n}};\n",
            answers.join(", ")
        ))
    }

    fn licensed(&self) -> Vec<String> {
        distinct(self.modules.iter().map(|module| module.package.as_str()))
    }

    fn heading(&self) -> Result<String, String> {
        let mut packages = Vec::new();
        for name in declared() {
            packages.push(format!("{name} {}", self.package(&name)?.version));
        }
        Ok(format!("/*\nGenerated from {}.\n", packages.join(", ")))
    }
}

fn epilogue(names: &[String]) -> String {
    let mut taken = String::new();
    let mut given = String::new();
    for name in names {
        let _ = writeln!(taken, "  {name}: ${name},");
        let _ = writeln!(given, "  ${name} as {name},");
    }
    format!(
        "\nconst {{\n{taken}}} = module.exports;\nexport {{\n{given}}};\nexport default module.exports;\n"
    )
}

fn exported(code: &str) -> Vec<String> {
    code.lines()
        .filter_map(|line| line.trim_start().strip_prefix("exports."))
        .filter_map(|rest| rest.split_once(" ="))
        .map(|(name, _)| name)
        .filter(|name| {
            name.chars()
                .all(|character| character.is_alphanumeric() || "_$".contains(character))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn required(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for rest in code.split("require(\"").skip(1) {
        let name = rest.split('"').next().unwrap_or_default().to_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn stated(code: &str) -> Option<&str> {
    code.lines()
        .find_map(|line| line.strip_prefix("exports.version = \""))
        .and_then(|rest| rest.strip_suffix("\";"))
}

fn inside(record: &Record, module: &Module, bytes: &[u8]) -> Vec<String> {
    let (prelude, package) = match (record.prelude(module), record.package(&module.package)) {
        (Ok(prelude), Ok(package)) => (prelude, package),
        (Err(problem), _) | (_, Err(problem)) => return vec![problem],
    };
    let mut problems = Vec::new();
    let rest = bytes.strip_prefix(prelude.as_bytes());
    if rest.is_none() {
        problems.push("what comes before npm's code is not what the record gives".to_owned());
    }
    let code = rest
        .unwrap_or(bytes)
        .strip_suffix(epilogue(&module.exports).as_bytes());
    if code.is_none() {
        problems.push("what comes after npm's code is not what the record gives".to_owned());
    }
    let (Some(_), Some(code)) = (rest, code) else {
        return problems;
    };
    if hex(code) != module.sha256 {
        problems.push("npm's code has another digest than the record".to_owned());
    }
    let code = String::from_utf8_lossy(code);
    if exported(&code) != module.exports {
        problems.push("npm's code exports other names than the record".to_owned());
    }
    if required(&code) != module.needs {
        problems.push("npm's code requires other modules than the record".to_owned());
    }
    if let Some(version) = stated(&code)
        && version != package.version
    {
        problems.push(format!(
            "npm's code is {} {version}, but the record says {}; run `mise run vendor:react`",
            package.name, package.version
        ));
    }
    problems
}

fn whole(whole: &Whole, packages: &[String], bytes: &[u8]) -> Vec<String> {
    let mut problems = Vec::new();
    if hex(bytes) != whole.sha256 {
        problems.push("it has another digest than the record".to_owned());
    }
    if whole.packages != packages {
        problems.push("it covers other packages than the record lists for it".to_owned());
    }
    problems
}

fn declarations(record: &Record, bytes: &[u8]) -> Vec<String> {
    let mut problems = whole(&record.declarations, &declared(), bytes);
    match record.heading() {
        Ok(heading) if bytes.starts_with(heading.as_bytes()) => {}
        Ok(_) => problems.push(
            "it was generated from other versions than the record names; run `mise run vendor:react`"
                .to_owned(),
        ),
        Err(problem) => problems.push(problem),
    }
    problems
}

fn judged(web: &Path, file: &str, judge: impl FnOnce(&[u8]) -> Vec<String>) -> Vec<String> {
    let path = web.join(file);
    let problems = match fs::read(&path) {
        Ok(bytes) => judge(&bytes),
        Err(error) => vec![format!("cannot be read: {error}")],
    };
    problems
        .iter()
        .map(|problem| format!("{}: {problem}", path.display()))
        .collect()
}

fn unnamed(web: &Path, record: &Record) -> Result<Vec<String>, Failure> {
    let named: BTreeSet<&Path> = record
        .modules
        .iter()
        .map(|module| module.file.as_str())
        .chain([
            RECORD,
            record.licence.file.as_str(),
            record.declarations.file.as_str(),
        ])
        .map(Path::new)
        .collect();
    let mut present = BTreeSet::new();
    for entry in fs::read_dir(web.join(MODULES))? {
        present.insert(Path::new(MODULES).join(entry?.file_name()));
    }
    Ok(present
        .iter()
        .filter(|file| !named.contains(file.as_path()))
        .map(|file| format!("{}: the record does not name it", web.join(file).display()))
        .collect())
}

fn check(web: &Path) -> Result<Outcome, Failure> {
    let record = load(web)?;
    let mut problems = Vec::new();
    for module in &record.modules {
        problems.extend(judged(web, &module.file, |bytes| {
            inside(&record, module, bytes)
        }));
    }
    problems.extend(judged(web, &record.licence.file, |bytes| {
        whole(&record.licence, &record.licensed(), bytes)
    }));
    problems.extend(judged(web, &record.declarations.file, |bytes| {
        declarations(&record, bytes)
    }));
    problems.extend(unnamed(web, &record)?);
    Ok(concluded(
        problems,
        format!("the files in {} agree with their record", web.display()),
    ))
}

fn client() -> Result<Client, Failure> {
    let client = Client::builder()
        .user_agent(concat!("tx-bundle/", env!("CARGO_PKG_VERSION")))
        .timeout(PATIENCE)
        .build()?;
    Ok(client)
}

fn answered(request: RequestBuilder) -> Result<Vec<u8>, Failure> {
    let body = request.send()?.error_for_status()?.bytes()?;
    Ok(body.to_vec())
}

fn unpacked(archive: &[u8]) -> io::Result<Files> {
    let mut files = Files::new();
    let mut archive = Archive::new(GzDecoder::new(archive));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path: PathBuf = entry.path()?.iter().skip(1).collect();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        files.insert(path.display().to_string(), bytes);
    }
    Ok(files)
}

fn downloaded(client: &Client, registry: &str, package: &Package) -> Result<Files, Failure> {
    let Package {
        name,
        version,
        integrity,
    } = package;
    let basename = name.rsplit('/').next().unwrap_or_default();
    let url = format!("{registry}/{name}/-/{basename}-{version}.tgz");
    let archive = answered(client.get(&url))?;
    let found = format!("sha512-{}", STANDARD.encode(Sha512::digest(&archive)));
    if found != *integrity {
        return Err(format!(
            "{name} {version} has the integrity {found}, but the record says {integrity}"
        )
        .into());
    }
    unpacked(&archive).map_err(|error| format!("cannot unpack {name} {version}: {error}").into())
}

struct Published(BTreeMap<String, Files>);

impl Published {
    fn bytes(&self, package: &str, file: &str) -> Result<&[u8], String> {
        self.0
            .get(package)
            .ok_or_else(|| format!("the record names no package {package}"))?
            .get(file)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{package} holds no {file}"))
    }

    fn text(&self, package: &str, file: &str) -> Result<&str, String> {
        str::from_utf8(self.bytes(package, file)?)
            .map_err(|error| format!("{file} of {package} is not text: {error}"))
    }

    fn licences<'a>(
        &'a self,
        packages: &'a [String],
    ) -> Result<Vec<(&'a str, Vec<&'a str>)>, String> {
        let mut licences: Vec<(&'a str, Vec<&'a str>)> = Vec::new();
        for package in packages {
            let text = self.text(package, LICENCE)?;
            match licences.iter_mut().find(|(known, _)| *known == text) {
                Some((_, sharing)) => sharing.push(package),
                None => licences.push((text, vec![package])),
            }
        }
        Ok(licences)
    }

    fn licence(&self, packages: &[String]) -> Result<Vec<u8>, String> {
        match self.licences(packages)?.as_slice() {
            [(text, _)] => Ok(text.as_bytes().to_vec()),
            _ => Err(format!(
                "{} do not ship one and the same {LICENCE}",
                packages.join(", ")
            )),
        }
    }

    fn declarations(&self, record: &Record) -> Result<Vec<u8>, String> {
        let mut text = record.heading()?;
        for (licence, packages) in self.licences(&declared())? {
            let _ = write!(
                text,
                "\n{}:\n\n{}\n",
                packages.join(", "),
                licence.trim_end()
            );
        }
        text.push_str("*/\n");
        let mut modules = String::new();
        for Declared {
            module,
            package,
            source,
        } in DECLARED
        {
            let declared = self.text(package, source)?;
            for file in declared.lines().filter_map(referenced) {
                text.push_str(self.text(package, file)?);
            }
            let _ = write!(
                modules,
                "declare module \"{module}\" {{\n{}}}\n",
                ambient(declared)
            );
        }
        text.push_str(&modules);
        Ok(text.into_bytes())
    }
}

fn referenced(line: &str) -> Option<&str> {
    line.strip_prefix("/// <reference path=\"")?
        .strip_suffix("\" />")
}

fn ambient(declared: &str) -> String {
    let mut text = String::new();
    for line in declared.lines() {
        if referenced(line).is_some() || line.starts_with("export as namespace ") {
            continue;
        }
        let body = line.trim_start();
        let (indent, _) = line.split_at(line.len() - body.len());
        let (export, body) = match body.strip_prefix("export ") {
            Some(body) => ("export ", body),
            None => ("", body),
        };
        let body = body.strip_prefix("declare ").unwrap_or(body);
        let body = body.replace("from \"./\";", "from \"react\";");
        let _ = writeln!(text, "{indent}{export}{body}");
    }
    text
}

fn place(web: &Path, file: &str, bytes: &[u8]) -> Result<String, String> {
    let path = web.join(file);
    if fs::read(&path).is_ok_and(|present| present == bytes) {
        return Ok(format!("{}: unchanged", path.display()));
    }
    let directory = path.parent().unwrap_or(web);
    fs::create_dir_all(directory)
        .and_then(|()| fs::write(&path, bytes))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(format!("{}: changed", path.display()))
}

fn write(web: &Path, registry: &str) -> Result<Vec<String>, Failure> {
    let mut record = load(web)?;
    let client = client()?;
    let mut published = Published(BTreeMap::new());
    for package in &record.packages {
        let files = downloaded(&client, registry, package)?;
        published.0.insert(package.name.clone(), files);
    }
    for module in &mut record.modules {
        let code = published.text(&module.package, &module.source)?;
        module.needs = required(code);
        module.sha256 = hex(code.as_bytes());
        module.exports = exported(code);
    }
    let mut files = Vec::new();
    for module in &record.modules {
        let prelude = record.prelude(module)?;
        let code = published.text(&module.package, &module.source)?;
        let text = format!("{prelude}{code}{}", epilogue(&module.exports));
        files.push((module.file.clone(), text.into_bytes()));
    }
    record.licence.packages = record.licensed();
    let licence = published.licence(&record.licence.packages)?;
    record.licence.sha256 = hex(&licence);
    files.push((record.licence.file.clone(), licence));
    record.declarations.packages = declared();
    let declarations = published.declarations(&record)?;
    record.declarations.sha256 = hex(&declarations);
    files.push((record.declarations.file.clone(), declarations));
    files.push((RECORD.to_owned(), rendered(&record)?));
    let mut lines = Vec::new();
    for (file, bytes) in &files {
        lines.push(place(web, file, bytes)?);
    }
    Ok(lines)
}

fn asked(registry: &str, record: &Record) -> Result<BTreeMap<String, Vec<Advisory>>, Failure> {
    let versions: BTreeMap<&str, [&str; 1]> = record
        .packages
        .iter()
        .map(|package| (package.name.as_str(), [package.version.as_str()]))
        .collect();
    let url = format!("{registry}/{ADVISORIES}");
    let body = serde_json::to_string(&versions)?;
    let request = client()?
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .body(body);
    let answer = answered(request)?;
    serde_json::from_slice(&answer)
        .map_err(|error| format!("{url} answered something else than advisories: {error}").into())
}

fn advisories(web: &Path, registry: &str) -> Result<Outcome, Failure> {
    let record = load(web)?;
    let unanswered = |reason: String| {
        format!(
            "npm's advisories could not be looked up, so whether there are any is unknown: {reason}"
        )
    };
    let answer = asked(registry, &record).map_err(|error| unanswered(causes(error.as_ref())))?;
    let mut problems = Vec::new();
    let mut met = BTreeSet::new();
    for (name, found) in &answer {
        let version = &record.package(name).map_err(unanswered)?.version;
        for Advisory {
            url,
            title,
            severity,
        } in found
        {
            if record
                .accepted
                .iter()
                .any(|accepted| accepted.advisory == *url)
            {
                met.insert(url.as_str());
            } else {
                let line = format!("{name} {version}: {severity}: {title} ({url})");
                problems.push(line.split(char::is_control).collect::<Vec<_>>().join(" "));
            }
        }
    }
    for Acceptance { advisory, reason } in &record.accepted {
        if reason.trim().is_empty() {
            problems.push(format!("{advisory}: accepted without a reason"));
        }
        if !met.contains(advisory.as_str()) {
            problems.push(format!(
                "{advisory}: accepted, but npm reports it for no recorded version"
            ));
        }
    }
    Ok(concluded(
        problems,
        format!(
            "npm reports no advisory that {} does not accept",
            web.join(RECORD).display()
        ),
    ))
}

pub(crate) fn run(arguments: &[&str]) -> Option<Outcome> {
    let outcome = match arguments {
        ["write", web, registry] => write(Path::new(web), registry).map(Ok),
        ["check", web] => check(Path::new(web)),
        ["advisories", web, registry] => advisories(Path::new(web), registry),
        _ => return None,
    };
    Some(outcome.unwrap_or_else(|error| Err((FAILED, vec![causes(error.as_ref())]))))
}
