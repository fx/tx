use std::{
    collections::BTreeMap,
    fmt, fs,
    io::ErrorKind,
    net::SocketAddr,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Map, Value};

use crate::{
    grammar::trim,
    name::{RESERVED, is_name},
    range::Range,
    version::Version,
};

pub const MANIFEST: &str = ".tx/config.json";
pub const MEMORY_DEFAULT: u64 = 64;
pub const MEMORY_CEILING: u64 = 1024;
pub const RESPONSE_DEFAULT: u64 = 4;
pub const RESPONSE_CEILING: u64 = 256;
pub const STORAGE_VALUE_DEFAULT: u64 = 4;
pub const STORAGE_TOTAL_DEFAULT: u64 = 64;
const STORAGE_VALUE_CEILING: u64 = 128;
const STORAGE_TOTAL_CEILING: u64 = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Option<Version>,
    pub tx: Option<Requirement>,
    pub versions: Vec<Release>,
    pub plugins: Vec<Plugin>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub version: Option<Version>,
    pub tx: Option<Requirement>,
    pub versions: Vec<Release>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub commit: String,
    pub tx: Requirement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub text: String,
    pub range: Range,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origins {
    Listed(Vec<String>),
    Any,
}

impl Default for Origins {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

impl Origins {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Listed(listed) if listed.is_empty())
    }

    #[must_use]
    pub fn contains(&self, origin: &str) -> bool {
        match self {
            Self::Listed(listed) => listed.iter().any(|listed| listed == origin),
            Self::Any => true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a manifest capability declared as true and approved on its own"
)]
pub struct Capabilities {
    pub clipboard: bool,
    pub browse: bool,
    pub storage: bool,
    pub storage_value: Option<u64>,
    pub storage_total: Option<u64>,
    pub fetch: Origins,
    pub listen: Origins,
    pub images: Origins,
    pub exec: Vec<String>,
    pub audio: bool,
    pub plugins: bool,
    pub marketplaces: bool,
    pub memory: Option<u64>,
    pub response: Option<u64>,
}

impl Capabilities {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use]
    pub fn memory(&self) -> u64 {
        self.memory.unwrap_or(MEMORY_DEFAULT)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub name: String,
    pub requirement: Requirement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub module: String,
    pub styles: Vec<String>,
    pub types: Option<String>,
    pub sandbox: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub name: String,
    pub entry: Option<String>,
    pub web: Option<Module>,
    pub description: Option<String>,
    pub home: bool,
    pub capabilities: Capabilities,
    pub provides: Option<Version>,
    pub uses: Vec<Use>,
    pub web_uses: Vec<Use>,
}

fn directory(path: &str) -> PathBuf {
    let mut directory = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => directory.push(part),
            Component::ParentDir => {
                directory.pop();
            }
            _ => {}
        }
    }
    directory.pop();
    directory
}

impl Plugin {
    #[must_use]
    pub fn files(&self) -> Vec<(String, &str)> {
        let mut files = Vec::new();
        if let Some(entry) = &self.entry {
            files.push((String::from("entry"), entry.as_str()));
        }
        if let Some(web) = &self.web {
            files.push((String::from("web.module"), web.module.as_str()));
            for (index, style) in web.styles.iter().enumerate() {
                files.push((format!("web.styles[{index}]"), style.as_str()));
            }
            if let Some(types) = &web.types {
                files.push((String::from("web.types"), types.as_str()));
            }
        }
        files
    }

    #[must_use]
    pub fn entry_directory(&self) -> Option<PathBuf> {
        self.entry.as_deref().map(directory)
    }

    #[must_use]
    pub fn directories(&self) -> Vec<PathBuf> {
        self.files()
            .into_iter()
            .map(|(_, path)| directory(path))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    Missing,
    Content(String),
    Path(String),
    Unread { problem: String, cause: String },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(formatter, "no manifest at {MANIFEST}"),
            Self::Content(message) | Self::Path(message) => {
                write!(formatter, "invalid manifest {MANIFEST}: {message}")
            }
            Self::Unread { problem, cause } => {
                write!(formatter, "invalid manifest {MANIFEST}: {problem}: {cause}")
            }
        }
    }
}

impl ManifestError {
    #[must_use]
    pub fn told(&self) -> String {
        match self {
            Self::Unread { problem, .. } => Self::Path(problem.clone()).to_string(),
            _ => self.to_string(),
        }
    }
}

type Check<T> = Result<T, String>;

fn string<'a>(value: &'a Value, field: &str, expected: &str) -> Check<&'a str> {
    value
        .as_str()
        .ok_or_else(|| format!("{field}: must be {expected}"))
}

fn version(value: &Value, field: &str) -> Check<Version> {
    let expected = "a semantic version without a `v` prefix";
    Version::parse(string(value, field, expected)?)
        .ok_or_else(|| format!("{field}: must be {expected}"))
}

fn requirement(value: &Value, field: &str) -> Check<Requirement> {
    let expected = "a version range";
    let text = string(value, field, expected)?;
    match Range::parse(text) {
        Ok(range) if !trim(text).is_empty() => Ok(Requirement {
            text: text.to_owned(),
            range,
        }),
        _ => Err(format!("{field}: must be {expected}")),
    }
}

pub(crate) fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn versions(value: &Value) -> Check<Vec<Release>> {
    let elements = value
        .as_array()
        .ok_or_else(|| "versions: must be an array".to_owned())?;
    let mut seen: Vec<Release> = Vec::new();
    for (index, element) in elements.iter().enumerate() {
        let field = format!("versions[{index}]");
        let object = element
            .as_object()
            .ok_or_else(|| format!("{field}: must be an object"))?;
        let parsed = version(
            object.get("version").unwrap_or(&Value::Null),
            &format!("{field}.version"),
        )?;
        let reference = object
            .get("ref")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !is_commit(reference) {
            return Err(format!(
                "{field}.ref: must be a full commit name in lowercase hexadecimal"
            ));
        }
        let tx = requirement(
            object.get("tx").unwrap_or(&Value::Null),
            &format!("{field}.tx"),
        )?;
        if let Some(earlier) = seen
            .iter()
            .position(|earlier| earlier.version.precedence(&parsed).is_eq())
        {
            return Err(format!(
                "{field}.version: {parsed} repeats the version of versions[{earlier}]"
            ));
        }
        seen.push(Release {
            version: parsed,
            commit: reference.to_owned(),
            tx,
        });
    }
    Ok(seen)
}

static ORIGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?|\[[0-9A-Fa-f:.]+\])(?::([0-9]{1,5}))?$",
    )
    .expect("the origin pattern compiles")
});

fn is_origin(text: &str) -> bool {
    ORIGIN.captures(text).is_some_and(|captures| {
        captures
            .get(1)
            .is_none_or(|port| port.as_str().parse::<u16>().is_ok_and(|port| port > 0))
    })
}

fn is_secure_origin(text: &str) -> bool {
    text.starts_with("https://") && is_origin(text)
}

pub(crate) fn address(text: &str) -> Option<SocketAddr> {
    text.parse().ok().filter(|_| !text.contains('%'))
}

fn is_program(text: &str) -> bool {
    !text.is_empty() && !text.contains(['/', '\\', '\0'])
}

fn flag(value: &Value, field: &str) -> Check<bool> {
    if value == &Value::Bool(true) {
        Ok(true)
    } else {
        Err(format!("{field}: must be true"))
    }
}

fn list(value: &Value, field: &str, valid: fn(&str) -> bool, expected: &str) -> Check<Vec<String>> {
    let elements = value
        .as_array()
        .filter(|elements| !elements.is_empty())
        .ok_or_else(|| format!("{field}: must be a non-empty array of {expected}"))?;
    let mut items = Vec::new();
    for (index, element) in elements.iter().enumerate() {
        match element.as_str() {
            Some(item) if valid(item) => items.push(item.to_owned()),
            _ => return Err(format!("{field}[{index}]: must be {expected}")),
        }
    }
    Ok(items)
}

fn origins(value: &Value, field: &str, valid: fn(&str) -> bool, expected: &str) -> Check<Origins> {
    match value {
        Value::Bool(true) => Ok(Origins::Any),
        Value::Array(elements) if !elements.is_empty() => {
            list(value, field, valid, expected).map(Origins::Listed)
        }
        _ => Err(format!(
            "{field}: must be true or a non-empty array of {expected}"
        )),
    }
}

fn mebibytes(value: &Value, field: &str, ceiling: u64) -> Check<u64> {
    value
        .as_u64()
        .filter(|amount| (1..=ceiling).contains(amount))
        .ok_or_else(|| format!("{field}: must be a whole number of MiB from 1 to {ceiling}"))
}

fn storage(value: &Value, field: &str, capabilities: &mut Capabilities) -> Check<()> {
    if value == &Value::Bool(true) {
        capabilities.storage = true;
        return Ok(());
    }
    let members = value
        .as_object()
        .ok_or_else(|| format!("{field}: must be true or an object"))?;
    for (name, member) in members {
        let field = format!("{field}.{name}");
        match name.as_str() {
            "value" => {
                capabilities.storage_value =
                    Some(mebibytes(member, &field, STORAGE_VALUE_CEILING)?);
            }
            "total" => {
                capabilities.storage_total =
                    Some(mebibytes(member, &field, STORAGE_TOTAL_CEILING)?);
            }
            _ => return Err(format!("{field}: is not a storage bound this tx knows")),
        }
    }
    let total = capabilities.storage_total.unwrap_or(STORAGE_TOTAL_DEFAULT);
    let limit = capabilities.storage_value.unwrap_or(STORAGE_VALUE_DEFAULT);
    if limit >= total {
        return Err(format!(
            "{field}.value: must be less than {field}.total ({total} MiB) so the key also fits"
        ));
    }
    capabilities.storage = true;
    Ok(())
}

pub(crate) fn capabilities(value: &Value, field: &str) -> Check<Capabilities> {
    let members = value
        .as_object()
        .ok_or_else(|| format!("{field}: must be an object"))?;
    let mut capabilities = Capabilities::default();
    for (name, member) in members {
        let field = format!("{field}.{name}");
        match name.as_str() {
            "clipboard" => capabilities.clipboard = flag(member, &field)?,
            "browse" => capabilities.browse = flag(member, &field)?,
            "storage" => storage(member, &field, &mut capabilities)?,
            "audio" => capabilities.audio = flag(member, &field)?,
            "plugins" => capabilities.plugins = flag(member, &field)?,
            "marketplaces" => capabilities.marketplaces = flag(member, &field)?,
            "fetch" => {
                capabilities.fetch = origins(
                    member,
                    &field,
                    is_origin,
                    "http or https origins with nothing after the host and port",
                )?;
            }
            "images" => {
                capabilities.images = origins(
                    member,
                    &field,
                    is_secure_origin,
                    "https origins with nothing after the host and port",
                )?;
            }
            "listen" => {
                capabilities.listen = origins(
                    member,
                    &field,
                    |text| address(text).is_some_and(|address| address.port() > 0),
                    "addresses, each an IP address and a port from 1 to 65535",
                )?;
            }
            "exec" => {
                capabilities.exec = list(
                    member,
                    &field,
                    is_program,
                    "program names without a path separator",
                )?;
            }
            "memory" => capabilities.memory = Some(mebibytes(member, &field, MEMORY_CEILING)?),
            "response" => {
                capabilities.response = Some(mebibytes(member, &field, RESPONSE_CEILING)?);
            }
            _ => return Err(format!("{field}: is not a capability this tx knows")),
        }
    }
    let quarter = capabilities.memory() / 4;
    if capabilities
        .response
        .is_some_and(|response| response > quarter)
    {
        return Err(format!(
            "{field}.response: must be at most a quarter of the plugin's memory, {quarter} MiB"
        ));
    }
    Ok(capabilities)
}

fn provides(value: &Value, field: &str) -> Check<Version> {
    let members = value
        .as_object()
        .ok_or_else(|| format!("{field}: must be an object carrying a version"))?;
    if let Some(name) = members.keys().find(|name| *name != "version") {
        return Err(format!(
            "{field}.{name}: is not a member of provides this tx knows"
        ));
    }
    version(
        members.get("version").unwrap_or(&Value::Null),
        &format!("{field}.version"),
    )
}

fn uses(value: &Value, field: &str, own: &str) -> Check<Vec<Use>> {
    let members = value
        .as_object()
        .filter(|members| !members.is_empty())
        .ok_or_else(|| {
            format!("{field}: must be a non-empty object of plugin names and version ranges")
        })?;
    let mut used = Vec::new();
    for (name, range) in members {
        let field = format!("{field}.{name}");
        if !is_name(name) {
            return Err(format!("{field}: {name:?} is not a plugin name"));
        }
        if name == own {
            return Err(format!("{field}: a plugin cannot use itself"));
        }
        used.push(Use {
            name: name.clone(),
            requirement: requirement(range, &field)?,
        });
    }
    Ok(used)
}

fn web_uses(value: &Value, field: &str, own: &str, web: bool, run: &[Use]) -> Check<Vec<Use>> {
    if !web {
        return Err(format!(
            "{field}: needs a web, the browser module it is for"
        ));
    }
    let used = uses(value, field, own)?;
    match used
        .iter()
        .find(|used| run.iter().any(|other| other.name == used.name))
    {
        Some(Use { name, .. }) => Err(format!(
            "{field}.{name}: is already in uses, which counts for the browser module too"
        )),
        None => Ok(used),
    }
}

fn is_contained(path: &str) -> bool {
    if path.is_empty() || path.contains('\0') {
        return false;
    }
    let mut depth = 0usize;
    for component in Path::new(path).components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => match depth.checked_sub(1) {
                Some(shallower) => depth = shallower,
                None => return false,
            },
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

const CONTAINED: &str = "a non-empty relative path inside the marketplace";

fn contained(value: &Value, field: &str) -> Check<String> {
    value
        .as_str()
        .filter(|path| is_contained(path))
        .map(str::to_owned)
        .ok_or_else(|| format!("{field}: must be {CONTAINED}"))
}

fn web(value: &Value, field: &str) -> Check<Module> {
    let mut module = Module {
        module: String::new(),
        styles: Vec::new(),
        types: None,
        sandbox: false,
    };
    let members = match value {
        Value::String(_) => {
            module.module = contained(value, field)?;
            return Ok(module);
        }
        Value::Object(members) => members,
        _ => {
            return Err(format!(
                "{field}: must be a path or an object carrying a module"
            ));
        }
    };
    module.module = contained(
        members.get("module").unwrap_or(&Value::Null),
        &format!("{field}.module"),
    )?;
    for (name, member) in members {
        let field = format!("{field}.{name}");
        match name.as_str() {
            "module" => {}
            "styles" => module.styles = list(member, &field, is_contained, CONTAINED)?,
            "types" => module.types = Some(contained(member, &field)?),
            "sandbox" => {
                module.sandbox = member
                    .as_bool()
                    .ok_or_else(|| format!("{field}: must be a boolean"))?;
            }
            _ => return Err(format!("{field}: is not a member of web this tx knows")),
        }
    }
    Ok(module)
}

fn plugin(element: &Value, index: usize, names: &mut BTreeMap<String, usize>) -> Check<Plugin> {
    let field = format!("plugins[{index}]");
    let object = element
        .as_object()
        .ok_or_else(|| format!("{field}: must be an object"))?;
    if object.contains_key("package") {
        let label = object
            .get("name")
            .and_then(Value::as_str)
            .map_or(String::new(), |name| format!(" ({name})"));
        return Err(format!(
            "{field}{label}: targets an earlier major version of tx; tx 3 installs no packages, so a plugin declares no `package`"
        ));
    }
    let name = string(
        object.get("name").unwrap_or(&Value::Null),
        &format!("{field}.name"),
        "a plugin name",
    )?;
    if !is_name(name) {
        return Err(format!(
            "{field}.name: {name:?} must begin with an ASCII letter or digit and continue with ASCII letters, digits, '.', '_' or '-'"
        ));
    }
    if RESERVED.contains(&name) {
        return Err(format!(
            "{field}.name: {name:?} is reserved for a command of tx"
        ));
    }
    if let Some(earlier) = names.insert(name.to_owned(), index) {
        return Err(format!(
            "{field}.name: {name:?} is already declared by plugins[{earlier}]"
        ));
    }
    let entry = match object.get("entry") {
        Some(value) => Some(contained(value, &format!("{field}.entry"))?),
        None => None,
    };
    let web = match object.get("web") {
        Some(value) => Some(web(value, &format!("{field}.web"))?),
        None => None,
    };
    if entry.is_none() && web.is_none() {
        return Err(format!("{field}: must carry an entry, a web, or both"));
    }
    let description = match object.get("description") {
        Some(value) => Some(string(value, &format!("{field}.description"), "a string")?.to_owned()),
        None => None,
    };
    let home = match object.get("home") {
        Some(Value::Bool(home)) => *home,
        Some(_) => return Err(format!("{field}.home: must be a boolean")),
        None => false,
    };
    let capabilities = match object.get("capabilities") {
        Some(value) => capabilities(value, &format!("{field}.capabilities"))?,
        None => Capabilities::default(),
    };
    let provides = match object.get("provides") {
        Some(value) => Some(provides(value, &format!("{field}.provides"))?),
        None => None,
    };
    let uses = match object.get("uses") {
        Some(value) => uses(value, &format!("{field}.uses"), name)?,
        None => Vec::new(),
    };
    let web_uses = match object.get("webUses") {
        Some(value) => web_uses(
            value,
            &format!("{field}.webUses"),
            name,
            web.is_some(),
            &uses,
        )?,
        None => Vec::new(),
    };
    Ok(Plugin {
        name: name.to_owned(),
        entry,
        web,
        description,
        home,
        capabilities,
        provides,
        uses,
        web_uses,
    })
}

fn declaration(object: &Map<String, Value>) -> Check<Declaration> {
    let version = match object.get("version") {
        Some(value) => Some(version(value, "version")?),
        None => None,
    };
    let tx = match object.get("tx") {
        Some(value) => Some(requirement(value, "tx")?),
        None => None,
    };
    let versions = match object.get("versions") {
        Some(value) => versions(value)?,
        None => Vec::new(),
    };
    Ok(Declaration {
        version,
        tx,
        versions,
    })
}

fn complete(object: &Map<String, Value>) -> Check<Manifest> {
    let Declaration {
        version,
        tx,
        versions,
    } = declaration(object)?;
    let elements = object
        .get("plugins")
        .and_then(Value::as_array)
        .filter(|elements| !elements.is_empty())
        .ok_or_else(|| "plugins: must be a non-empty array".to_owned())?;
    let mut names = BTreeMap::new();
    let plugins = elements
        .iter()
        .enumerate()
        .map(|(index, element)| plugin(element, index, &mut names))
        .collect::<Check<Vec<_>>>()?;
    Ok(Manifest {
        version,
        tx,
        versions,
        plugins,
    })
}

fn object(text: &[u8]) -> Check<Map<String, Value>> {
    match serde_json::from_slice(text) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err("must be a JSON object".to_owned()),
        Err(error) => Err(format!("not valid JSON: {error}")),
    }
}

impl Declaration {
    pub fn parse(text: &[u8]) -> Result<Self, ManifestError> {
        object(text)
            .and_then(|object| declaration(&object))
            .map_err(ManifestError::Content)
    }
}

impl Manifest {
    pub fn parse(text: &[u8]) -> Result<Self, ManifestError> {
        object(text)
            .and_then(|object| complete(&object))
            .map_err(ManifestError::Content)
    }

    pub fn read(root: &Path) -> Result<Self, ManifestError> {
        let resolved_root = resolve_root(root)?;
        let path = root.join(MANIFEST);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(ManifestError::Missing);
            }
            _ => {}
        }
        let resolved = resolve_file(&resolved_root, &path, MANIFEST)?;
        let text = fs::read(&resolved)
            .map_err(|error| unread(&format!("{MANIFEST} cannot be read"), &error))?;
        Self::parse(&text)
    }

    pub fn check_files(&self, root: &Path) -> Result<(), ManifestError> {
        let resolved_root = resolve_root(root)?;
        for (field, path) in self.files() {
            resolve_file(&resolved_root, &resolved_root.join(path), &field)?;
        }
        Ok(())
    }

    pub(crate) fn files(&self) -> Vec<(String, &str)> {
        let mut files = Vec::new();
        for (index, plugin) in self.plugins.iter().enumerate() {
            for (field, path) in plugin.files() {
                files.push((format!("plugins[{index}].{field} {path:?}"), path));
            }
        }
        files
    }

    pub fn load(root: &Path) -> Result<Self, ManifestError> {
        let manifest = Self::read(root)?;
        manifest.check_files(root)?;
        Ok(manifest)
    }
}

fn unread(problem: &str, cause: &dyn fmt::Display) -> ManifestError {
    ManifestError::Unread {
        problem: problem.to_owned(),
        cause: cause.to_string(),
    }
}

fn resolve_root(root: &Path) -> Result<PathBuf, ManifestError> {
    fs::canonicalize(root).map_err(|error| {
        unread(
            "the marketplace directory cannot be resolved",
            &format_args!("{}: {error}", root.display()),
        )
    })
}

fn resolve_file(root: &Path, path: &Path, field: &str) -> Result<PathBuf, ManifestError> {
    let resolved = fs::canonicalize(path)
        .map_err(|error| unread(&format!("{field}: does not resolve to a file"), &error))?;
    if !resolved.starts_with(root) {
        return Err(ManifestError::Path(format!(
            "{field}: resolves outside the marketplace"
        )));
    }
    if !resolved.is_file() {
        return Err(ManifestError::Path(format!(
            "{field}: is not a regular file"
        )));
    }
    Ok(resolved)
}
