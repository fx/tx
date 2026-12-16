use std::{
    cell::RefCell,
    env,
    ffi::OsStr,
    fs,
    io::Write as _,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    rc::Rc,
    time::Duration,
};

use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use tempfile::TempDir;
use tx_release::{
    ASSETS, Arch, DECLARATIONS, DEMO, DIGEST_SUFFIX, Drive, Driven, OPENING, PACKAGE_FILES,
    PATIENCE, SETTLED, SOCKET, SUMS, USAGE, VERSION, agree, agreed, appeared, archive_name,
    checked_desktop, desktop, digest, driven, entries, finished, invoke, invoked, manifest_version,
    native, opening, package, packed, quitted, release_version, run, seal, stamped, sums, verify,
    within,
};

const USAGE_TEXT: &str = "usage: tx [<plugin> [arguments...]]\n\nhost commands:\n  marketplace  add, list\n  update       update tx\n";

struct Place(TempDir);

impl Place {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("a temporary directory"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        fs::write(&path, contents).expect("the file is written");
        path
    }

    fn executable(&self, name: &str, arch: Arch) -> PathBuf {
        self.write(name, &header(arch))
    }

    fn repository(&self, version: &str) -> &Self {
        self.write(
            "package.json",
            json!({ "name": "@fx/tx", "version": version })
                .to_string()
                .as_bytes(),
        );
        self.write("README.md", b"# tx\n");
        self.write("LICENSE", b"MIT\n");
        self.write(DECLARATIONS, b"declare const tx: Tx;\n");
        self
    }

    fn run(&self, arguments: &[&str], requested: Option<&str>) -> (u8, Vec<String>) {
        let arguments: Vec<String> = arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect();
        run(&arguments, self.0.path(), requested)
    }
}

fn tgz(files: &[(&str, &[u8])], mtime: u64) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (name, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(mtime);
        header.set_cksum();
        builder
            .append_data(&mut header, format!("package/{name}"), *contents)
            .expect("an entry");
    }
    builder
        .into_inner()
        .expect("the archive")
        .finish()
        .expect("the compressed archive")
}

fn published_files(executable: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("LICENSE", b"MIT\n".to_vec()),
        ("README.md", b"# tx\n".to_vec()),
        ("bin/tx", executable.to_vec()),
        ("package.json", b"{}".to_vec()),
        ("tx.d.ts", b"declare const tx: Tx;\n".to_vec()),
    ]
}

fn archived(files: &[(&'static str, Vec<u8>)], mtime: u64) -> Vec<u8> {
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, contents)| (*name, contents.as_slice()))
        .collect();
    tgz(&borrowed, mtime)
}

fn header(arch: Arch) -> Vec<u8> {
    let machine: u16 = match arch {
        Arch::X64 => 62,
        Arch::Arm64 => 183,
    };
    let mut header = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
    header.resize(18, 0);
    header.extend_from_slice(&machine.to_le_bytes());
    header.extend_from_slice(&[1, 0, 0, 0]);
    header
}

fn answering(version: &[u8], usage: &[u8]) -> impl FnMut(&str) -> Result<Vec<u8>, String> {
    let version = version.to_vec();
    let usage = usage.to_vec();
    move |argument| match argument {
        "--version" => Ok(version.clone()),
        _ => Ok(usage.clone()),
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

fn this_executable() -> PathBuf {
    env::current_exe().expect("the test executable")
}

#[test]
fn architectures_are_named_as_the_release_names_them() {
    assert_eq!(Arch::named("x86_64"), Some(Arch::X64));
    assert_eq!(Arch::named("aarch64"), Some(Arch::Arm64));
    assert_eq!(Arch::named("riscv64"), None);
    assert_eq!(Arch::machine(62), Some(Arch::X64));
    assert_eq!(Arch::machine(183), Some(Arch::Arm64));
    assert_eq!(Arch::machine(3), None);
    assert_eq!(Arch::X64.asset(), "tx-linux-x64");
    assert_eq!(Arch::Arm64.asset(), "tx-linux-arm64");
    assert_eq!(ASSETS, ["tx-linux-x64", "tx-linux-arm64", "tx-web.tar.gz"]);
}

#[test]
fn an_executable_is_known_by_its_elf_header() {
    assert_eq!(Arch::of_header(&header(Arch::X64)), Ok(Arch::X64));
    assert_eq!(Arch::of_header(&header(Arch::Arm64)), Ok(Arch::Arm64));
    let not_elf = Err("not a 64-bit little-endian ELF executable".to_owned());
    assert_eq!(Arch::of_header(b"#!/bin/sh\n"), not_elf);
    assert_eq!(Arch::of_header(b"\x7fELF"), not_elf);
    let mut narrow = header(Arch::X64);
    narrow[4] = 1;
    assert_eq!(Arch::of_header(&narrow), not_elf);
    assert_eq!(
        Arch::of_header(&header(Arch::X64)[..12]),
        Err("the ELF header is cut short".to_owned())
    );
    let mut other = header(Arch::X64);
    other[18] = 3;
    assert_eq!(
        Arch::of_header(&other),
        Err("built for ELF machine 3, which tx does not release".to_owned())
    );
    assert_eq!(
        Arch::of_file(&this_executable()),
        Ok(Arch::host().expect("a released architecture"))
    );
    let place = Place::new();
    let script = place.write("script", b"#!/bin/sh\n");
    assert!(
        Arch::of_file(&script)
            .expect_err("a script")
            .ends_with("not a 64-bit little-endian ELF executable")
    );
    assert!(
        Arch::of_file(&place.path("missing"))
            .expect_err("no file")
            .starts_with("cannot read ")
    );
}

#[test]
fn the_release_version_is_the_workspace_version() {
    assert_eq!(release_version(None), Ok(VERSION));
    assert_eq!(release_version(Some("")), Ok(VERSION));
    assert_eq!(release_version(Some(VERSION)), Ok(VERSION));
    assert_eq!(
        release_version(Some("99.0.0")),
        Err(format!(
            "the release is 99.0.0, but the Rust workspace is {VERSION}; the release tooling writes one version everywhere"
        ))
    );
}

#[test]
fn an_executable_runs_only_on_its_own_architecture() {
    assert_eq!(native(Arch::X64, Some(Arch::X64)), Ok(()));
    assert_eq!(
        native(Arch::Arm64, Some(Arch::X64)),
        Err("tx-linux-arm64 cannot be run natively on this x64 machine; build and check each executable on a runner of its own architecture".to_owned())
    );
    assert!(
        native(Arch::X64, None)
            .expect_err("an unreleased host")
            .starts_with("tx-linux-x64 cannot be run natively on this ")
    );
}

#[test]
fn an_invocation_runs_with_nothing_but_an_empty_home() {
    let place = Place::new();
    let printed = invoke(&this_executable(), "--help", place.0.path(), PATIENCE)
        .expect("libtest prints its usage");
    assert!(String::from_utf8_lossy(&printed).contains("--list"));
    let failed = invoke(
        &this_executable(),
        "--no-such-option",
        place.0.path(),
        PATIENCE,
    )
    .expect_err("an unknown option");
    assert!(failed.contains("--no-such-option failed with "), "{failed}");
    let missing = invoke(
        &place.path("missing"),
        "--version",
        place.0.path(),
        PATIENCE,
    )
    .expect_err("no executable");
    assert!(missing.starts_with("cannot run "), "{missing}");
}

#[test]
fn an_executable_must_report_the_version_and_print_root_usage() {
    let version = format!("tx {VERSION}\n");
    assert_eq!(
        verify(
            VERSION,
            &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes())
        ),
        Ok(())
    );
    assert_eq!(
        verify(
            VERSION,
            &mut answering(b"tx 0.0.1\n", USAGE_TEXT.as_bytes())
        ),
        Err(format!("--version reported \"tx 0.0.1\", not tx {VERSION}"))
    );
    let unlisted = USAGE_TEXT.replace("  update", "  upgrade");
    assert_eq!(
        verify(VERSION, &mut answering(version.as_bytes(), unlisted.as_bytes())),
        Err("--help printed no root usage listing the host commands: \"usage: tx [<plugin> [arguments...]]\"".to_owned())
    );
    assert_eq!(
        verify(
            VERSION,
            &mut answering(
                version.as_bytes(),
                b"Usage: other\n  marketplace x\n  update y\n"
            )
        ),
        Err("--help printed no root usage listing the host commands: \"Usage: other\"".to_owned())
    );
    assert_eq!(
        verify(VERSION, &mut |_| Err("refused".to_owned())),
        Err("refused".to_owned())
    );
    let mut asked = Vec::new();
    let refused_help = verify(VERSION, &mut |argument| {
        asked.push(argument.to_owned());
        if argument == "--version" {
            Ok(version.clone().into_bytes())
        } else {
            Err("no usage".to_owned())
        }
    });
    assert_eq!(refused_help, Err("no usage".to_owned()));
    assert_eq!(asked, ["--version", "--help"]);
}

#[test]
fn a_checked_executable_is_placed_under_its_asset_name() {
    let version = format!("tx {VERSION}\n");
    for arch in [Arch::X64, Arch::Arm64] {
        let place = Place::new();
        let built = place.executable("target/tx", arch);
        let lines = checked_desktop(
            &built,
            &place.path("dist"),
            VERSION,
            Some(arch),
            &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes()),
            &mut || Ok(()),
        )
        .expect("the executable passes");
        let asset = place.path("dist").join(arch.asset());
        assert_eq!(fs::read(&asset).expect("the asset"), header(arch));
        assert_eq!(mode(&asset), 0o755);
        assert_eq!(
            lines,
            [format!(
                "{} reports tx {VERSION}, prints root usage and, driven, shows the demonstration's opening screen and quits natively; placed at {}",
                arch.asset(),
                asset.display()
            )]
        );
    }
}

#[test]
fn an_executable_that_fails_a_check_is_not_placed() {
    let place = Place::new();
    let built = place.executable("target/tx", Arch::Arm64);
    let version = format!("tx {VERSION}\n");
    let foreign = checked_desktop(
        &built,
        &place.path("dist"),
        VERSION,
        Some(Arch::X64),
        &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes()),
        &mut || Ok(()),
    );
    assert!(
        foreign
            .expect_err("a foreign executable")
            .contains("cannot be run natively")
    );
    let wrong = checked_desktop(
        &built,
        &place.path("dist"),
        VERSION,
        Some(Arch::Arm64),
        &mut answering(b"tx 0.0.1\n", USAGE_TEXT.as_bytes()),
        &mut || Ok(()),
    );
    assert!(
        wrong
            .expect_err("a wrong version")
            .starts_with("--version reported")
    );
    assert!(!place.path("dist").exists());
    let unreadable = checked_desktop(
        &place.path("missing"),
        &place.path("dist"),
        VERSION,
        Some(Arch::Arm64),
        &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes()),
        &mut || Ok(()),
    );
    assert!(
        unreadable
            .expect_err("no executable")
            .starts_with("cannot read ")
    );
    place.write("blocked", b"a file where the dist directory goes");
    let blocked = checked_desktop(
        &built,
        &place.path("blocked"),
        VERSION,
        Some(Arch::Arm64),
        &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes()),
        &mut || Ok(()),
    );
    assert!(
        blocked
            .expect_err("an unwritable dist")
            .starts_with("cannot copy ")
    );
    let undriven = checked_desktop(
        &built,
        &place.path("dist"),
        VERSION,
        Some(Arch::Arm64),
        &mut answering(version.as_bytes(), USAGE_TEXT.as_bytes()),
        &mut || Err("the opening screen never showed".to_owned()),
    );
    assert_eq!(undriven, Err("the opening screen never showed".to_owned()));
    assert!(!place.path("dist").exists());
}

#[test]
fn the_desktop_check_runs_the_executable_itself() {
    let place = Place::new();
    let refused = desktop(
        &this_executable(),
        &place.path("dist"),
        VERSION,
        &place.path("demo"),
    )
    .expect_err("libtest is not tx");
    assert!(refused.contains("--version"), "{refused}");
    assert!(!place.path("dist").exists());
}

#[test]
fn the_declarations_are_stamped_with_the_version() {
    assert_eq!(
        stamped("declare const tx: Tx;\n", "3.0.0"),
        "declare const tx: Tx;\n\ntype TxApiVersion = \"3.0.0\";\n"
    );
    assert_eq!(
        manifest_version(r#"{"version": "3.0.0"}"#),
        Some("3.0.0".to_owned())
    );
    assert_eq!(manifest_version(r#"{"version": 3}"#), None);
    assert_eq!(manifest_version("{}"), None);
    assert_eq!(manifest_version("not json"), None);
}

#[test]
fn the_package_is_staged_with_the_x64_executable_and_the_stamped_declarations() {
    let place = Place::new();
    place.repository(VERSION);
    let built = place.executable("dist/tx-linux-x64", Arch::X64);
    let staging = place.path("target/package");
    for _ in 0..2 {
        assert_eq!(
            package(place.0.path(), &built, &staging, VERSION),
            Ok(vec![format!(
                "staged @fx/tx {VERSION} in {}",
                staging.display()
            )])
        );
    }
    for name in PACKAGE_FILES {
        assert!(staging.join(name).is_file(), "{name}");
    }
    assert_eq!(
        fs::read_dir(&staging)
            .expect("the staging directory")
            .count(),
        5
    );
    assert_eq!(
        fs::read_to_string(staging.join("tx.d.ts")).expect("the declarations"),
        stamped("declare const tx: Tx;\n", VERSION)
    );
    assert_eq!(
        fs::read(staging.join("bin/tx")).expect("the executable"),
        header(Arch::X64)
    );
    assert_eq!(mode(&staging.join("bin/tx")), 0o755);
    assert_eq!(
        fs::read_to_string(staging.join("package.json")).expect("the manifest"),
        fs::read_to_string(place.path("package.json")).expect("the source manifest")
    );
}

#[test]
fn a_package_that_would_disagree_is_not_staged() {
    let place = Place::new();
    place.repository("0.0.1");
    let built = place.executable("dist/tx-linux-x64", Arch::X64);
    let foreign = place.executable("dist/tx-linux-arm64", Arch::Arm64);
    let staging = place.path("staging");
    assert_eq!(
        package(place.0.path(), &foreign, &staging, VERSION),
        Err("the package carries the x64 executable, not tx-linux-arm64".to_owned())
    );
    assert_eq!(
        package(place.0.path(), &built, &staging, VERSION),
        Err(format!(
            "package.json declares version \"0.0.1\", not {VERSION}"
        ))
    );
    place.write("package.json", b"{}");
    assert_eq!(
        package(place.0.path(), &built, &staging, VERSION),
        Err(format!("package.json declares version \"\", not {VERSION}"))
    );
    place.repository(VERSION);
    fs::remove_file(place.path("README.md")).expect("the readme is removed");
    assert!(
        package(place.0.path(), &built, &staging, VERSION)
            .expect_err("no readme")
            .starts_with("cannot read ")
    );
    assert!(!staging.exists());
    place.repository(VERSION);
    place.write("blocked", b"a file where the staging directory goes");
    assert!(
        package(place.0.path(), &built, &place.path("blocked"), VERSION)
            .expect_err("a file")
            .starts_with("cannot clear ")
    );
    assert!(
        package(
            place.0.path(),
            &built,
            &place.path("blocked/staging"),
            VERSION
        )
        .expect_err("under a file")
        .starts_with("cannot create ")
    );
    assert!(
        package(place.0.path(), &place.path("missing"), &staging, VERSION)
            .expect_err("no executable")
            .starts_with("cannot read ")
    );
}

fn report(name: &str, version: &str, filename: &str, files: &[&str]) -> String {
    let files: Vec<_> = files
        .iter()
        .map(|path| json!({ "path": path, "size": 1 }))
        .collect();
    json!([{ "name": name, "version": version, "filename": filename, "files": files }]).to_string()
}

#[test]
fn the_packed_archive_holds_exactly_the_package_files() {
    let filename = format!("fx-tx-{VERSION}.tgz");
    let mut shuffled = PACKAGE_FILES.to_vec();
    shuffled.reverse();
    assert_eq!(
        packed(&report("@fx/tx", VERSION, &filename, &shuffled), VERSION),
        Ok(vec![format!(
            "{filename} holds LICENSE, README.md, bin/tx, package.json, tx.d.ts"
        )])
    );
    let mut extra = PACKAGE_FILES.to_vec();
    extra.push("plugins/config/contract.ts");
    assert_eq!(
        packed(&report("@fx/other", "0.0.1", "other.tgz", &extra), VERSION),
        Err(format!(
            "the package name is \"@fx/other\", not @fx/tx; the package version is \"0.0.1\", not {VERSION}; the package filename is \"other.tgz\", not {filename}; the package holds {:?}, not {PACKAGE_FILES:?}",
            {
                let mut sorted = extra.clone();
                sorted.sort_unstable();
                sorted
            }
        ))
    );
    let bare = json!([{ "name": "@fx/tx", "version": VERSION, "filename": filename }]).to_string();
    assert_eq!(
        packed(&bare, VERSION),
        Err(format!("the package holds [], not {PACKAGE_FILES:?}"))
    );
    assert_eq!(
        packed("[]", VERSION),
        Err("the npm pack report lists no package".to_owned())
    );
    assert_eq!(
        packed("npm ERR!", VERSION),
        Err("the npm pack report is not JSON".to_owned())
    );
}

#[test]
fn the_checksums_cover_the_three_release_assets() {
    assert_eq!(
        digest(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        digest(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let place = Place::new();
    place.executable("dist/tx-linux-x64", Arch::X64);
    place.executable("dist/tx-linux-arm64", Arch::Arm64);
    place.write("dist/tx-web.tar.gz", b"bundle");
    place.write("dist/fx-tx-3.0.0.tgz", b"not listed");
    let lines = sums(&place.path("dist")).expect("the checksums");
    let expected = vec![
        format!("{}  tx-linux-x64", digest(&header(Arch::X64))),
        format!("{}  tx-linux-arm64", digest(&header(Arch::Arm64))),
        format!("{}  tx-web.tar.gz", digest(b"bundle")),
    ];
    assert_eq!(lines, expected);
    assert_eq!(
        fs::read_to_string(place.path("dist").join(SUMS)).expect("SHA256SUMS"),
        format!("{}\n", expected.join("\n"))
    );
    fs::remove_file(place.path("dist/tx-web.tar.gz")).expect("the bundle is removed");
    assert!(
        sums(&place.path("dist"))
            .expect_err("a missing asset")
            .starts_with("cannot read the release asset ")
    );
}

#[test]
fn the_checksums_refuse_an_executable_named_for_another_architecture() {
    let place = Place::new();
    place.executable("dist/tx-linux-x64", Arch::X64);
    place.executable("dist/tx-linux-arm64", Arch::X64);
    place.write("dist/tx-web.tar.gz", b"bundle");
    let problem = sums(&place.path("dist")).expect_err("a mislabelled executable");
    assert!(
        problem.ends_with("tx-linux-arm64 holds an executable built for x64"),
        "{problem}"
    );
    assert!(!place.path("dist").join(SUMS).exists());
    fs::remove_file(place.path("dist/tx-linux-x64")).expect("the executable is removed");
    assert!(
        sums(&place.path("dist"))
            .expect_err("a missing executable")
            .starts_with("cannot read ")
    );
}

#[test]
fn the_checked_archive_carries_its_digest() {
    let place = Place::new();
    let filename = archive_name(VERSION);
    assert_eq!(filename, format!("fx-tx-{VERSION}.tgz"));
    assert!(
        seal(&place.path("dist"), VERSION)
            .expect_err("no archive")
            .starts_with("cannot read ")
    );
    place.write(&format!("dist/{filename}"), b"archive");
    let line = format!("{}  {filename}", digest(b"archive"));
    assert_eq!(seal(&place.path("dist"), VERSION), Ok(vec![line.clone()]));
    assert_eq!(
        fs::read_to_string(place.path(&format!("dist/{filename}{DIGEST_SUFFIX}")))
            .expect("the digest file"),
        format!("{line}\n")
    );
}

#[test]
fn a_published_package_agrees_with_an_identical_build_whatever_its_archive_bytes() {
    let executable = header(Arch::X64);
    let files = published_files(&executable);
    let published = archived(&files, 0);
    let mut reordered = files.clone();
    reordered.reverse();
    let staged = archived(&reordered, 499_162_500);
    assert_ne!(published, staged);
    let read = entries(&published, "the published package").expect("the entries");
    assert_eq!(
        read.keys().map(String::as_str).collect::<Vec<_>>(),
        PACKAGE_FILES
    );
    assert_eq!(
        agree(&published, &staged, &executable, VERSION),
        Ok(vec![format!(
            "the published @fx/tx {VERSION} holds this build's files, and its bin/tx is tx-linux-x64"
        )])
    );
}

#[test]
fn a_published_package_that_differs_from_this_build_stops_the_upload() {
    let executable = header(Arch::X64);
    let files = published_files(&executable);
    let published = archived(&files, 0);
    let mut rebuilt = files.clone();
    rebuilt[2].1.push(0);
    rebuilt[4].1 = b"declare const tx: Other;\n".to_vec();
    rebuilt.push(("extra.txt", b"extra".to_vec()));
    let problem = agree(&published, &archived(&rebuilt, 0), &rebuilt[2].1, VERSION)
        .expect_err("a different build");
    assert!(
        problem.starts_with(&format!(
            "the published @fx/tx {VERSION} differs from this build in bin/tx, extra.txt, tx.d.ts, bin/tx against tx-linux-x64; "
        )),
        "{problem}"
    );
    assert!(problem.contains("nothing is uploaded"), "{problem}");
    let problem = agree(&published, &published, b"another executable", VERSION)
        .expect_err("an asset that is not the packaged executable");
    assert!(
        problem.contains("differs from this build in bin/tx against tx-linux-x64;"),
        "{problem}"
    );
}

#[test]
fn an_archive_that_cannot_be_read_is_refused() {
    let mut truncated = tgz(&[("bin/tx", b"executable")], 0);
    truncated.truncate(truncated.len() / 2);
    for broken in [b"not an archive".to_vec(), truncated] {
        let problem = agree(&broken, &broken, b"", VERSION).expect_err("a broken archive");
        assert!(
            problem
                .starts_with("the published package is not a readable gzip-compressed tar archive"),
            "{problem}"
        );
    }
    let good = tgz(&[("bin/tx", b"executable")], 0);
    let problem = agree(&good, b"garbage", b"executable", VERSION).expect_err("a broken staging");
    assert!(
        problem.starts_with("the staged package is not a readable"),
        "{problem}"
    );
}

#[test]
fn agreement_reads_the_published_and_staged_archives_and_the_executable() {
    let place = Place::new();
    let filename = archive_name(VERSION);
    let executable = header(Arch::X64);
    let files = published_files(&executable);
    assert!(
        agreed(&place.path("published"), &place.path("dist"), VERSION)
            .expect_err("nothing to read")
            .starts_with("cannot read ")
    );
    place.write(&format!("published/{filename}"), &archived(&files, 0));
    place.write(&format!("dist/{filename}"), &archived(&files, 7));
    place.write("dist/tx-linux-x64", &executable);
    assert!(agreed(&place.path("published"), &place.path("dist"), VERSION).is_ok());
    let (code, _) = place.run(&["agree", "published", "dist"], None);
    assert_eq!(code, 0);
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(place.path("dist/tx-linux-x64"))
        .expect("the executable");
    file.write_all(b"rebuilt").expect("the executable changes");
    let (code, lines) = place.run(&["agree", "published", "dist"], None);
    assert_eq!(code, 1);
    assert!(
        lines[0].contains("bin/tx against tx-linux-x64"),
        "{lines:?}"
    );
}

#[test]
fn each_command_reports_through_its_exit_code() {
    let place = Place::new();
    assert_eq!(place.run(&[], None), (2, vec![USAGE.to_owned()]));
    assert_eq!(place.run(&["publish"], None), (2, vec![USAGE.to_owned()]));
    let (code, lines) = place.run(&["sums", "dist"], Some("99.0.0"));
    assert_eq!(code, 1);
    assert!(
        lines[0].starts_with("tx-release: the release is 99.0.0"),
        "{lines:?}"
    );
    let (code, lines) = place.run(&["desktop", "missing", "dist"], None);
    assert_eq!(
        (code, lines[0].starts_with("tx-release: cannot read ")),
        (1, true),
        "{lines:?}"
    );
    let (code, lines) = place.run(&["package", "missing", "staging"], Some(VERSION));
    assert_eq!(
        (code, lines[0].starts_with("tx-release: cannot read ")),
        (1, true),
        "{lines:?}"
    );
    let (code, lines) = place.run(&["packed", "pack.json", "dist"], None);
    assert_eq!(
        (code, lines[0].starts_with("tx-release: cannot read ")),
        (1, true),
        "{lines:?}"
    );
    let filename = format!("fx-tx-{VERSION}.tgz");
    place.write(
        "pack.json",
        report("@fx/tx", VERSION, &filename, &PACKAGE_FILES).as_bytes(),
    );
    assert_eq!(place.run(&["packed", "pack.json", "dist"], None).0, 1);
    place.write(&format!("dist/{filename}"), b"archive");
    let (code, lines) = place.run(&["packed", "pack.json", "dist"], None);
    assert_eq!((code, lines.len()), (0, 2), "{lines:?}");
    let (code, lines) = place.run(&["agree", "published", "dist"], None);
    assert_eq!(
        (code, lines[0].starts_with("tx-release: cannot read ")),
        (1, true),
        "{lines:?}"
    );
    let (code, _) = place.run(&["sums", "dist"], None);
    assert_eq!(code, 1);
    place.executable("dist/tx-linux-x64", Arch::X64);
    place.executable("dist/tx-linux-arm64", Arch::Arm64);
    place.write("dist/tx-web.tar.gz", b"asset");
    let (code, lines) = place.run(&["sums", "dist"], None);
    assert_eq!((code, lines.len()), (0, 3));
}

#[test]
fn the_binary_runs_the_tool() {
    let output = finished(
        Command::new(env!("CARGO_BIN_EXE_tx-release")).env_remove("TX_RELEASE_VERSION"),
        PATIENCE,
        "tx-release",
    )
    .expect("the binary runs");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{USAGE}\n")
    );
}

#[test]
fn the_package_manifest_carries_the_workspace_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest = fs::read_to_string(root.join("package.json")).expect("package.json");
    assert_eq!(manifest_version(&manifest).as_deref(), Some(VERSION));
    assert!(root.join(DECLARATIONS).is_file());
}

#[derive(Default)]
struct Scripted {
    calls: Rc<RefCell<Vec<String>>>,
    failing: &'static str,
    screen: &'static str,
}

impl Scripted {
    fn step(&self, name: &str) -> Result<(), String> {
        let failed = name.starts_with(self.failing) && !self.failing.is_empty();
        self.calls.borrow_mut().push(name.to_owned());
        if failed {
            return Err(format!("{name} failed"));
        }
        Ok(())
    }
}

impl Drive for Scripted {
    fn add(&mut self, demo: &Path) -> Result<(), String> {
        self.step(&format!("add {}", demo.display()))
    }

    fn serve(&mut self) -> Result<(), String> {
        self.step("serve")
    }

    fn send(&mut self, command: &[&str]) -> Result<String, String> {
        self.step(&format!("send {}", command.join(" ")))?;
        Ok(self.screen.to_owned())
    }

    fn ended(&mut self) -> Result<(), String> {
        self.step("ended")
    }
}

const SHOWN: &str = "demo\n> [x] describe a screen as a tree of nodes\n80x24\n";

#[test]
fn the_driven_check_adds_the_demonstration_serves_it_waits_for_its_screen_and_quits() {
    assert_eq!(DEMO, "plugins/demo");
    assert_eq!(SETTLED, ["wait", "250", "30000"]);
    let mut scripted = Scripted {
        screen: SHOWN,
        ..Scripted::default()
    };
    assert_eq!(
        driven(&mut scripted, Path::new("/checkout/plugins/demo")),
        Ok(())
    );
    assert_eq!(
        *scripted.calls.borrow(),
        [
            "add /checkout/plugins/demo",
            "serve",
            "send wait 250 30000",
            "send quit",
            "ended"
        ]
    );
}

#[test]
fn a_driven_run_that_fails_at_any_step_stops_there() {
    for (failing, steps) in [
        ("add", 1),
        ("serve", 2),
        ("send wait", 3),
        ("send quit", 4),
        ("ended", 5),
    ] {
        let mut scripted = Scripted {
            failing,
            screen: SHOWN,
            ..Scripted::default()
        };
        let failed = driven(&mut scripted, Path::new("demo")).expect_err("a failing step");
        assert!(failed.starts_with(failing), "{failed}");
        assert_eq!(scripted.calls.borrow().len(), steps, "{failing}");
    }
    let mut blank = Scripted {
        screen: "tx: demo failed: broken\n",
        ..Scripted::default()
    };
    let failed = driven(&mut blank, Path::new("demo")).expect_err("the wrong screen");
    assert!(failed.contains("did not show"), "{failed}");
    assert_eq!(blank.calls.borrow().len(), 3);
}

#[test]
fn the_opening_screen_is_known_by_its_first_item() {
    assert_eq!(OPENING, "> [x] describe a screen as a tree of nodes");
    assert_eq!(opening(SHOWN), Ok(()));
    assert_eq!(
        opening("busy\n"),
        Err(format!(
            "driven, the demonstration's opening screen did not show {OPENING:?}: \"busy\\n\""
        ))
    );
}

#[test]
fn a_wait_ends_once_its_probe_holds_or_its_patience_runs_out() {
    assert!(within(Duration::ZERO, &mut || true));
    let mut tries = 0;
    let held = within(Duration::from_secs(10), &mut || {
        tries += 1;
        tries == 3
    });
    assert!(held);
    assert_eq!(tries, 3);
    let mut tries = 0;
    let held = within(Duration::from_millis(30), &mut || {
        tries += 1;
        false
    });
    assert!(!held);
    assert!(tries >= 2, "{tries}");
}

#[test]
fn the_socket_must_appear_while_the_server_runs() {
    let socket = Path::new("/home/tx.sock");
    assert_eq!(appeared(Some(None), socket, "log"), Ok(()));
    assert_eq!(
        appeared(Some(Some(ExitStatus::from_raw(1 << 8))), socket, "unknown plugin"),
        Err("tx drive serve exited with exit status: 1 before /home/tx.sock appeared: unknown plugin".to_owned())
    );
    assert_eq!(
        appeared(None, socket, ""),
        Err("tx drive serve did not create /home/tx.sock in time: ".to_owned())
    );
}

#[test]
fn quitting_must_exit_zero_and_take_the_socket_away() {
    let socket = Path::new("/home/tx.sock");
    let success = ExitStatus::from_raw(0);
    assert_eq!(quitted(Some(success), false, socket, ""), Ok(()));
    assert_eq!(
        quitted(None, true, socket, "still running"),
        Err("tx drive serve did not exit after quit: still running".to_owned())
    );
    assert_eq!(
        quitted(Some(ExitStatus::from_raw(1 << 8)), false, socket, "stopped"),
        Err("tx drive serve exited with exit status: 1 after quit: stopped".to_owned())
    );
    assert_eq!(
        quitted(Some(success), true, socket, ""),
        Err("tx drive serve left /home/tx.sock behind after quit".to_owned())
    );
}

#[test]
fn an_invocation_names_every_argument_when_it_fails() {
    let place = Place::new();
    let failed = invoked(
        &this_executable(),
        &[OsStr::new("--no-such-option"), OsStr::new("demo")],
        place.0.path(),
        PATIENCE,
    )
    .expect_err("an unknown option");
    assert!(
        failed.contains(" --no-such-option demo failed with "),
        "{failed}"
    );
}

fn tool() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_tx-release"))
}

#[test]
fn an_executable_that_is_not_tx_fails_each_driven_step() {
    let place = Place::new();
    let home = place.0.path();
    let tool = tool();
    let mut refused = Driven::new(&tool, home, Duration::from_secs(10));
    let added = refused
        .add(&place.path("demo"))
        .expect_err("tx-release adds no marketplace");
    assert!(added.contains(" marketplace add --approve "), "{added}");
    let mut usage = Driven::new(&tool, home, Duration::from_secs(10));
    let served = usage.serve().expect_err("tx-release serves nothing");
    assert!(
        served.starts_with(&format!(
            "tx drive serve exited with exit status: 2 before {} appeared: ",
            place.path(SOCKET).display()
        )),
        "{served}"
    );
    let sent = usage.send(&["quit"]).expect_err("tx-release sends nothing");
    assert!(sent.contains(" drive send "), "{sent}");
    let ended = usage.ended().expect_err("tx-release did not quit");
    assert!(
        ended.starts_with("tx drive serve exited with exit status: 2 after quit: "),
        "{ended}"
    );
    let mut never = Driven::new(&tool, home, Duration::from_secs(10));
    assert!(never.serve().is_err());
    drop(never);
    let mut unserved = Driven::new(&tool, home, Duration::ZERO);
    assert_eq!(
        unserved.ended(),
        Err("tx drive serve did not exit after quit: ".to_owned())
    );
    let absent = place.path("missing");
    let mut missing = Driven::new(&absent, home, Duration::ZERO);
    assert!(
        missing
            .serve()
            .expect_err("no executable")
            .starts_with("cannot run ")
    );
    let nowhere = place.path("absent");
    let mut unlogged = Driven::new(&tool, &nowhere, Duration::ZERO);
    assert!(
        unlogged
            .serve()
            .expect_err("no home")
            .starts_with("cannot create ")
    );
}

const SHORT: Duration = Duration::from_millis(100);

fn stall() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_tx-release-stall"))
}

#[test]
fn the_stand_in_finishes_when_given_the_time() {
    let ran = finished(
        &mut Command::new(stall()),
        Duration::from_secs(30),
        "the stand-in",
    )
    .expect("the stand-in finishes");
    assert!(ran.status.success());
    assert!(ran.stdout.is_empty() && ran.stderr.is_empty());
}

#[test]
fn an_invocation_that_does_not_finish_in_time_is_stopped() {
    let place = Place::new();
    let stalled =
        invoke(&stall(), "--version", place.0.path(), SHORT).expect_err("the version never comes");
    assert_eq!(
        stalled,
        format!(
            "{} --version did not finish within 0.1 seconds",
            stall().display()
        )
    );
    let stalled = invoke(&stall(), "--help", place.0.path(), SHORT).expect_err("no usage");
    assert!(
        stalled.ends_with(" --help did not finish within 0.1 seconds"),
        "{stalled}"
    );
    let unkept = finished(&mut Command::new(place.path("missing")), SHORT, "nothing")
        .expect_err("no executable");
    assert!(unkept.starts_with("cannot run nothing: "), "{unkept}");
}

#[test]
fn each_driven_step_that_does_not_finish_in_time_is_stopped() {
    let place = Place::new();
    let home = place.0.path();
    let stall = stall();
    let mut stalled = Driven::new(&stall, home, SHORT);
    let added = stalled
        .add(&place.path("demo"))
        .expect_err("the marketplace never installs");
    assert_eq!(
        added,
        format!(
            "{} marketplace add --approve {} did not finish within 0.1 seconds",
            stall.display(),
            place.path("demo").display()
        )
    );
    let served = stalled.serve().expect_err("the socket never appears");
    assert_eq!(
        served,
        format!(
            "tx drive serve did not create {} in time: ",
            place.path(SOCKET).display()
        )
    );
    let sent = stalled.send(&SETTLED).expect_err("the screen never comes");
    assert!(
        sent.contains(" drive send ")
            && sent.ends_with(" wait 250 30000 did not finish within 0.1 seconds"),
        "{sent}"
    );
    let ended = stalled.ended().expect_err("the server never exits");
    assert_eq!(ended, "tx drive serve did not exit after quit: ");
    drop(stalled);
}
