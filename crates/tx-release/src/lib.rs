use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fmt::{self, Write as _},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use flate2::read::GzDecoder;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tar::Archive;

pub const USAGE: &str = "usage: tx-release desktop <executable> <dist> | tx-release package <executable> <staging> | tx-release packed <report> <dist> | tx-release agree <published> <dist> | tx-release sums <dist>";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ASSETS: [&str; 3] = ["tx-linux-x64", "tx-linux-arm64", "tx-web.tar.gz"];
pub const SUMS: &str = "SHA256SUMS";
pub const PACKAGE: &str = "@fx/tx";
pub const PACKAGE_FILES: [&str; 5] = ["LICENSE", "README.md", "bin/tx", "package.json", "tx.d.ts"];
pub const DECLARATIONS: &str = "plugins/api/tx.d.ts";
pub const DIGEST_SUFFIX: &str = ".sha256";
pub const DEMO: &str = "plugins/demo";
pub const OPENING: &str = "> [x] describe a screen as a tree of nodes";
pub const SOCKET: &str = "tx.sock";
pub const SERVED_LOG: &str = "served.log";
pub const PATIENCE: Duration = Duration::from_secs(60);
pub const SETTLED: [&str; 3] = ["wait", "250", "30000"];
const STEP: Duration = Duration::from_millis(10);
const EXECUTABLE_MODE: u32 = 0o755;
const ELF_HEADER: u64 = 20;
const MACHINE_X64: u16 = 62;
const MACHINE_ARM64: u16 = 183;

fn describe<T>(result: io::Result<T>, context: fmt::Arguments<'_>) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

impl Arch {
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "x86_64" => Some(Self::X64),
            "aarch64" => Some(Self::Arm64),
            _ => None,
        }
    }

    #[must_use]
    pub fn machine(machine: u16) -> Option<Self> {
        match machine {
            MACHINE_X64 => Some(Self::X64),
            MACHINE_ARM64 => Some(Self::Arm64),
            _ => None,
        }
    }

    #[must_use]
    pub fn host() -> Option<Self> {
        Self::named(std::env::consts::ARCH)
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
        }
    }

    #[must_use]
    pub fn asset(self) -> String {
        format!("tx-linux-{}", self.name())
    }

    pub fn of_header(header: &[u8]) -> Result<Self, String> {
        let Some(&[0x7f, b'E', b'L', b'F', 2, 1, ..]) = header.get(..6) else {
            return Err("not a 64-bit little-endian ELF executable".to_owned());
        };
        let Some(&[low, high]) = header.get(18..20) else {
            return Err("the ELF header is cut short".to_owned());
        };
        let machine = u16::from_le_bytes([low, high]);
        match Self::machine(machine) {
            Some(arch) => Ok(arch),
            None => Err(format!(
                "built for ELF machine {machine}, which tx does not release"
            )),
        }
    }

    pub fn of_file(path: &Path) -> Result<Self, String> {
        let mut header = Vec::new();
        let read = File::open(path).and_then(|file| file.take(ELF_HEADER).read_to_end(&mut header));
        describe(read, format_args!("cannot read {}", path.display()))?;
        match Self::of_header(&header) {
            Ok(arch) => Ok(arch),
            Err(problem) => Err(format!("{}: {problem}", path.display())),
        }
    }
}

pub fn release_version(requested: Option<&str>) -> Result<&'static str, String> {
    match requested {
        Some(requested) if !requested.is_empty() && requested != VERSION => Err(format!(
            "the release is {requested}, but the Rust workspace is {VERSION}; the release tooling writes one version everywhere"
        )),
        _ => Ok(VERSION),
    }
}

pub fn native(built: Arch, host: Option<Arch>) -> Result<(), String> {
    if host == Some(built) {
        return Ok(());
    }
    let host = match host {
        Some(host) => host.name(),
        None => std::env::consts::ARCH,
    };
    Err(format!(
        "{} cannot be run natively on this {host} machine; build and check each executable on a runner of its own architecture",
        built.asset()
    ))
}

fn command(executable: &Path, home: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_STATE_HOME", home.join("state"))
        .current_dir(home)
        .stdin(Stdio::null());
    command
}

fn drained(mut file: File) -> Vec<u8> {
    let mut bytes = Vec::new();
    drop(
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.read_to_end(&mut bytes)),
    );
    bytes
}

fn kept<T>(result: io::Result<T>, what: &str) -> Result<T, String> {
    describe(result, format_args!("cannot keep the output of {what}"))
}

pub fn finished(command: &mut Command, patience: Duration, what: &str) -> Result<Output, String> {
    let out = kept(tempfile::tempfile(), what)?;
    let err = kept(tempfile::tempfile(), what)?;
    command
        .stdout(kept(out.try_clone(), what)?)
        .stderr(kept(err.try_clone(), what)?);
    let mut child = describe(command.spawn(), format_args!("cannot run {what}"))?;
    let mut status = None;
    within(patience, &mut || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    let Some(status) = status else {
        drop(child.kill());
        drop(child.wait());
        return Err(format!(
            "{what} did not finish within {} seconds",
            patience.as_secs_f64()
        ));
    };
    Ok(Output {
        status,
        stdout: drained(out),
        stderr: drained(err),
    })
}

pub fn invoked(
    executable: &Path,
    arguments: &[&OsStr],
    home: &Path,
    patience: Duration,
) -> Result<Vec<u8>, String> {
    let shown: Vec<_> = arguments
        .iter()
        .map(|argument| argument.to_string_lossy())
        .collect();
    let what = format!("{} {}", executable.display(), shown.join(" "));
    let output = finished(command(executable, home).args(arguments), patience, &what)?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(format!(
        "{what} failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

pub fn invoke(
    executable: &Path,
    argument: &str,
    home: &Path,
    patience: Duration,
) -> Result<Vec<u8>, String> {
    invoked(executable, &[OsStr::new(argument)], home, patience)
}

pub fn within(patience: Duration, probe: &mut dyn FnMut() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if probe() {
            return true;
        }
        if started.elapsed() >= patience {
            return false;
        }
        thread::sleep(STEP);
    }
}

pub trait Drive {
    fn add(&mut self, demo: &Path) -> Result<(), String>;
    fn serve(&mut self) -> Result<(), String>;
    fn send(&mut self, command: &[&str]) -> Result<String, String>;
    fn ended(&mut self) -> Result<(), String>;
}

pub fn opening(screen: &str) -> Result<(), String> {
    if screen.lines().any(|line| line.contains(OPENING)) {
        return Ok(());
    }
    Err(format!(
        "driven, the demonstration's opening screen did not show {OPENING:?}: {screen:?}"
    ))
}

pub fn driven(drive: &mut dyn Drive, demo: &Path) -> Result<(), String> {
    drive.add(demo)?;
    drive.serve()?;
    opening(&drive.send(&SETTLED)?)?;
    drive.send(&["quit"])?;
    drive.ended()
}

pub fn appeared(
    outcome: Option<Option<ExitStatus>>,
    socket: &Path,
    log: &str,
) -> Result<(), String> {
    match outcome {
        Some(None) => Ok(()),
        Some(Some(status)) => Err(format!(
            "tx drive serve exited with {status} before {} appeared: {log}",
            socket.display()
        )),
        None => Err(format!(
            "tx drive serve did not create {} in time: {log}",
            socket.display()
        )),
    }
}

pub fn quitted(
    status: Option<ExitStatus>,
    left: bool,
    socket: &Path,
    log: &str,
) -> Result<(), String> {
    match status {
        None => Err(format!("tx drive serve did not exit after quit: {log}")),
        Some(status) if !status.success() => Err(format!(
            "tx drive serve exited with {status} after quit: {log}"
        )),
        Some(_) if left => Err(format!(
            "tx drive serve left {} behind after quit",
            socket.display()
        )),
        Some(_) => Ok(()),
    }
}

pub struct Driven<'a> {
    executable: &'a Path,
    home: &'a Path,
    socket: PathBuf,
    patience: Duration,
    child: Option<Child>,
}

impl<'a> Driven<'a> {
    #[must_use]
    pub fn new(executable: &'a Path, home: &'a Path, patience: Duration) -> Self {
        Self {
            executable,
            home,
            socket: home.join(SOCKET),
            patience,
            child: None,
        }
    }

    fn log(&self) -> String {
        fs::read_to_string(self.home.join(SERVED_LOG))
            .unwrap_or_default()
            .trim()
            .to_owned()
    }
}

impl Drive for Driven<'_> {
    fn add(&mut self, demo: &Path) -> Result<(), String> {
        let arguments = [
            OsStr::new("marketplace"),
            OsStr::new("add"),
            OsStr::new("--approve"),
            demo.as_os_str(),
        ];
        invoked(self.executable, &arguments, self.home, self.patience).map(drop)
    }

    fn serve(&mut self) -> Result<(), String> {
        let path = self.home.join(SERVED_LOG);
        let log = describe(
            File::create(&path),
            format_args!("cannot create {}", path.display()),
        )?;
        let spawned = command(self.executable, self.home)
            .args([OsStr::new("drive"), OsStr::new("serve")])
            .arg(&self.socket)
            .arg("demo")
            .stdout(Stdio::null())
            .stderr(log)
            .spawn();
        let child = describe(
            spawned,
            format_args!("cannot run {}", self.executable.display()),
        )?;
        let socket = &self.socket;
        let child = self.child.insert(child);
        let mut exited = None;
        let decided = within(self.patience, &mut || {
            if fs::symlink_metadata(socket).is_ok() {
                return true;
            }
            exited = child.try_wait().ok().flatten();
            exited.is_some()
        });
        appeared(decided.then_some(exited), socket, &self.log())
    }

    fn send(&mut self, command: &[&str]) -> Result<String, String> {
        let mut arguments = vec![
            OsStr::new("drive"),
            OsStr::new("send"),
            self.socket.as_os_str(),
        ];
        arguments.extend(command.iter().map(OsStr::new));
        let printed = invoked(self.executable, &arguments, self.home, self.patience)?;
        Ok(String::from_utf8_lossy(&printed).into_owned())
    }

    fn ended(&mut self) -> Result<(), String> {
        let mut status = None;
        if let Some(child) = self.child.as_mut() {
            within(self.patience, &mut || {
                status = child.try_wait().ok().flatten();
                status.is_some()
            });
        }
        if status.is_some() {
            self.child = None;
        }
        let left = fs::symlink_metadata(&self.socket).is_ok();
        quitted(status, left, &self.socket, &self.log())
    }
}

impl Drop for Driven<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.kill());
            drop(child.wait());
        }
    }
}

pub fn verify(
    version: &str,
    run: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let reported = String::from_utf8_lossy(&run("--version")?).into_owned();
    if reported != format!("tx {version}\n") {
        return Err(format!(
            "--version reported {:?}, not tx {version}",
            reported.trim_end()
        ));
    }
    let usage = String::from_utf8_lossy(&run("--help")?).into_owned();
    let listed = usage.contains("\n  marketplace ") && usage.contains("\n  update ");
    if !usage.starts_with("usage: tx") || !listed {
        return Err(format!(
            "--help printed no root usage listing the host commands: {:?}",
            usage.lines().next().unwrap_or_default()
        ));
    }
    Ok(())
}

fn place(from: &Path, to: &Path) -> Result<(), String> {
    let copied = to
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::copy(from, to))
        .and_then(|_| fs::set_permissions(to, fs::Permissions::from_mode(EXECUTABLE_MODE)));
    describe(
        copied,
        format_args!("cannot copy {} to {}", from.display(), to.display()),
    )
}

pub fn checked_desktop(
    executable: &Path,
    dist: &Path,
    version: &str,
    host: Option<Arch>,
    run: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
    drive: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<String>, String> {
    let built = Arch::of_file(executable)?;
    native(built, host)?;
    verify(version, run)?;
    drive()?;
    let asset = dist.join(built.asset());
    place(executable, &asset)?;
    Ok(vec![format!(
        "{} reports tx {version}, prints root usage and, driven, shows the demonstration's opening screen and quits natively; placed at {}",
        built.asset(),
        asset.display()
    )])
}

pub fn desktop(
    executable: &Path,
    dist: &Path,
    version: &str,
    demo: &Path,
) -> Result<Vec<String>, String> {
    let home = describe(
        tempfile::tempdir(),
        format_args!("cannot create an empty home directory"),
    )?;
    checked_desktop(
        executable,
        dist,
        version,
        Arch::host(),
        &mut |argument| invoke(executable, argument, home.path(), PATIENCE),
        &mut || driven(&mut Driven::new(executable, home.path(), PATIENCE), demo),
    )
}

fn read(path: &Path) -> Result<String, String> {
    describe(
        fs::read_to_string(path),
        format_args!("cannot read {}", path.display()),
    )
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    describe(
        fs::read(path),
        format_args!("cannot read {}", path.display()),
    )
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    describe(
        fs::write(path, text),
        format_args!("cannot write {}", path.display()),
    )
}

#[must_use]
pub fn manifest_version(text: &str) -> Option<String> {
    let manifest: Value = serde_json::from_str(text).ok()?;
    Some(manifest.get("version")?.as_str()?.to_owned())
}

#[must_use]
pub fn stamped(declarations: &str, version: &str) -> String {
    format!("{declarations}\ntype TxApiVersion = \"{version}\";\n")
}

fn clear(directory: &Path) -> Result<(), String> {
    if directory.exists() {
        describe(
            fs::remove_dir_all(directory),
            format_args!("cannot clear {}", directory.display()),
        )?;
    }
    describe(
        fs::create_dir_all(directory),
        format_args!("cannot create {}", directory.display()),
    )
}

pub fn package(
    root: &Path,
    executable: &Path,
    staging: &Path,
    version: &str,
) -> Result<Vec<String>, String> {
    let built = Arch::of_file(executable)?;
    if built != Arch::X64 {
        return Err(format!(
            "the package carries the x64 executable, not {}",
            built.asset()
        ));
    }
    let manifest = read(&root.join("package.json"))?;
    let declared = manifest_version(&manifest).unwrap_or_default();
    if declared != version {
        return Err(format!(
            "package.json declares version {declared:?}, not {version}"
        ));
    }
    let readme = read(&root.join("README.md"))?;
    let licence = read(&root.join("LICENSE"))?;
    let declarations = read(&root.join(DECLARATIONS))?;
    clear(staging)?;
    write(&staging.join("package.json"), &manifest)?;
    write(&staging.join("README.md"), &readme)?;
    write(&staging.join("LICENSE"), &licence)?;
    write(&staging.join("tx.d.ts"), &stamped(&declarations, version))?;
    place(executable, &staging.join("bin/tx"))?;
    Ok(vec![format!(
        "staged {PACKAGE} {version} in {}",
        staging.display()
    )])
}

fn field<'a>(entry: &'a Value, name: &str) -> &'a str {
    entry.get(name).and_then(Value::as_str).unwrap_or_default()
}

#[must_use]
pub fn archive_name(version: &str) -> String {
    format!("fx-tx-{version}.tgz")
}

pub fn packed(report: &str, version: &str) -> Result<Vec<String>, String> {
    let Ok(report) = serde_json::from_str::<Value>(report) else {
        return Err("the npm pack report is not JSON".to_owned());
    };
    let Some(entry) = report.get(0) else {
        return Err("the npm pack report lists no package".to_owned());
    };
    let filename = archive_name(version);
    let listed = entry.get("files").and_then(Value::as_array);
    let mut files: Vec<&str> = listed
        .into_iter()
        .flatten()
        .map(|file| field(file, "path"))
        .collect();
    files.sort_unstable();
    let mut problems = Vec::new();
    for (name, wanted) in [
        ("name", PACKAGE),
        ("version", version),
        ("filename", filename.as_str()),
    ] {
        let found = field(entry, name);
        if found != wanted {
            problems.push(format!("the package {name} is {found:?}, not {wanted}"));
        }
    }
    if files != PACKAGE_FILES {
        problems.push(format!(
            "the package holds {files:?}, not {PACKAGE_FILES:?}"
        ));
    }
    if problems.is_empty() {
        return Ok(vec![format!(
            "{filename} holds {}",
            PACKAGE_FILES.join(", ")
        )]);
    }
    Err(problems.join("; "))
}

#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in Sha256::digest(bytes) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn sums(dist: &Path) -> Result<Vec<String>, String> {
    for arch in [Arch::X64, Arch::Arm64] {
        let path = dist.join(arch.asset());
        let built = Arch::of_file(&path)?;
        if built != arch {
            return Err(format!(
                "{} holds an executable built for {}",
                path.display(),
                built.name()
            ));
        }
    }
    let mut listing = String::new();
    for asset in ASSETS {
        let path = dist.join(asset);
        let bytes = describe(
            fs::read(&path),
            format_args!("cannot read the release asset {}", path.display()),
        )?;
        let _ = writeln!(listing, "{}  {asset}", digest(&bytes));
    }
    write(&dist.join(SUMS), &listing)?;
    Ok(listing.lines().map(str::to_owned).collect())
}

pub fn seal(dist: &Path, version: &str) -> Result<Vec<String>, String> {
    let filename = archive_name(version);
    let line = format!("{}  {filename}", digest(&bytes(&dist.join(&filename))?));
    write(
        &dist.join(format!("{filename}{DIGEST_SUFFIX}")),
        &format!("{line}\n"),
    )?;
    Ok(vec![line])
}

pub fn entries(archive: &[u8], label: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let context = format!("{label} is not a readable gzip-compressed tar archive");
    let mut archive = Archive::new(GzDecoder::new(archive));
    let mut files = BTreeMap::new();
    for entry in describe(archive.entries(), format_args!("{context}"))? {
        let mut entry = describe(entry, format_args!("{context}"))?;
        let path = describe(entry.path(), format_args!("{context}"))?
            .to_string_lossy()
            .into_owned();
        let mut contents = Vec::new();
        describe(entry.read_to_end(&mut contents), format_args!("{context}"))?;
        let name = path.strip_prefix("package/").unwrap_or(&path).to_owned();
        files.insert(name, contents);
    }
    Ok(files)
}

pub fn agree(
    published: &[u8],
    staged: &[u8],
    executable: &[u8],
    version: &str,
) -> Result<Vec<String>, String> {
    let published = entries(published, "the published package")?;
    let staged = entries(staged, "the staged package")?;
    let names: BTreeSet<&String> = published.keys().chain(staged.keys()).collect();
    let mut differing: Vec<String> = names
        .into_iter()
        .filter(|name| published.get(*name) != staged.get(*name))
        .cloned()
        .collect();
    if published.get("bin/tx").map(Vec::as_slice) != Some(executable) {
        differing.push(format!("bin/tx against {}", Arch::X64.asset()));
    }
    if differing.is_empty() {
        return Ok(vec![format!(
            "the published {PACKAGE} {version} holds this build's files, and its bin/tx is {}",
            Arch::X64.asset()
        )]);
    }
    Err(format!(
        "the published {PACKAGE} {version} differs from this build in {}; a published version is never overwritten and builds are not reproducible, so nothing is uploaded and the package and the release assets cannot disagree",
        differing.join(", ")
    ))
}

pub fn agreed(published: &Path, dist: &Path, version: &str) -> Result<Vec<String>, String> {
    let filename = archive_name(version);
    agree(
        &bytes(&published.join(&filename))?,
        &bytes(&dist.join(&filename))?,
        &bytes(&dist.join(Arch::X64.asset()))?,
        version,
    )
}

fn dispatch(arguments: &[&str], root: &Path, version: &str) -> Result<Vec<String>, String> {
    match arguments {
        ["desktop", executable, dist] => desktop(
            &root.join(executable),
            &root.join(dist),
            version,
            &root.join(DEMO),
        ),
        ["package", executable, staging] => {
            package(root, &root.join(executable), &root.join(staging), version)
        }
        ["packed", report, dist] => {
            let mut lines = packed(&read(&root.join(report))?, version)?;
            lines.extend(seal(&root.join(dist), version)?);
            Ok(lines)
        }
        ["agree", published, dist] => agreed(&root.join(published), &root.join(dist), version),
        ["sums", dist] => sums(&root.join(dist)),
        _ => Err(USAGE.to_owned()),
    }
}

#[must_use]
pub fn run(arguments: &[String], root: &Path, requested: Option<&str>) -> (u8, Vec<String>) {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match release_version(requested) {
        Ok(version) => dispatch(&arguments, root, version),
        Err(problem) => Err(problem),
    };
    match outcome {
        Ok(lines) => (0, lines),
        Err(message) if message == USAGE => (2, vec![message]),
        Err(message) => (1, vec![format!("tx-release: {message}")]),
    }
}
