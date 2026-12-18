use std::{
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use tempfile::TempDir;

const RECORDER: &str = env!("CARGO_BIN_EXE_tx-lint-record");
const ROOT: &str = "0";
const USER: &str = "1000";
const NOTHING: &str = "";

const APT: &str = "gcc g++ libc6-dev pkg-config libfontconfig-dev libfreetype-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libasound2-dev";
const DNF: &str = "gcc gcc-c++ pkgconf-pkg-config fontconfig-devel freetype-devel libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel alsa-lib-devel";
const ZYPPER: &str = "gcc gcc-c++ pkg-config fontconfig-devel freetype2-devel libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel alsa-lib-devel";
const PACMAN: &str =
    "gcc pkgconf fontconfig freetype2 libxcb libxkbcommon libxkbcommon-x11 alsa-lib";
const XBPS: &str =
    "gcc pkg-config fontconfig-devel freetype-devel libxcb-devel libxkbcommon-devel alsa-lib-devel";
const EMERGE: &str = "dev-util/pkgconf media-libs/fontconfig media-libs/freetype x11-libs/libxcb x11-libs/libxkbcommon media-libs/alsa-lib";

const MANAGERS: [&str; 7] = [
    "apt-get",
    "dnf",
    "yum",
    "zypper",
    "pacman",
    "xbps-install",
    "emerge",
];

struct Host {
    directory: TempDir,
}

struct Run {
    success: bool,
    log: String,
    errors: String,
}

fn bash() -> PathBuf {
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("bash"))
        .find(|candidate| candidate.is_file())
        .expect("bash is on PATH")
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../script/linux")
}

impl Host {
    fn with(programs: &[&str]) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let host = Self { directory };
        fs::create_dir(host.bin()).expect("the program directory is created");
        for name in ["id", "env"].iter().chain(programs) {
            symlink(RECORDER, host.bin().join(name)).expect("the recorder is linked");
        }
        host
    }

    fn bin(&self) -> PathBuf {
        self.directory.path().join("bin")
    }

    fn log(&self) -> PathBuf {
        self.directory.path().join("log")
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", self.bin())
            .env("TX_RECORD_LOG", self.log())
            .envs(env::var_os("LLVM_PROFILE_FILE").map(|profile| ("LLVM_PROFILE_FILE", profile)));
        command
    }

    fn finish(&self, output: &Output) -> Run {
        let log = fs::read_to_string(self.log()).unwrap_or_default();
        Run {
            success: output.status.success(),
            log: log.replace(&format!("{}/", self.bin().display()), ""),
            errors: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn run(&self, user: &str, failing: &str) -> Run {
        let output = self
            .command(&bash())
            .arg(script())
            .env("TX_RECORD_UID", user)
            .env("TX_RECORD_FAIL", failing)
            .output()
            .expect("bash runs the script");
        self.finish(&output)
    }
}

fn lines(lines: &[String]) -> String {
    lines
        .iter()
        .flat_map(|line| [line.as_str(), "\n"])
        .collect()
}

fn escalated(escalator: Option<&str>, chain: &[String]) -> Vec<String> {
    escalator
        .into_iter()
        .zip(chain.first())
        .map(|(escalator, first)| format!("{escalator} {first}"))
        .chain(chain.iter().cloned())
        .collect()
}

fn apt_get(escalator: Option<&str>) -> String {
    let mut recorded = vec!["id -u".to_owned()];
    for arguments in [
        "update".to_owned(),
        format!("install -y --no-install-recommends {APT}"),
    ] {
        let command = format!("apt-get {arguments}");
        recorded.extend(escalated(
            escalator,
            &[
                format!("env DEBIAN_FRONTEND=noninteractive {command}"),
                format!("DEBIAN_FRONTEND=noninteractive {command}"),
            ],
        ));
    }
    lines(&recorded)
}

#[test]
fn apt_get_comes_first_and_runs_noninteractively_through_sudo() {
    let mut programs = vec!["sudo", "doas"];
    programs.extend(MANAGERS);
    let run = Host::with(&programs).run(USER, NOTHING);
    assert!(run.success, "{}", run.errors);
    assert_eq!(run.log, apt_get(Some("sudo")));
}

#[test]
fn doas_escalates_when_there_is_no_sudo() {
    let run = Host::with(&["doas", "apt-get"]).run(USER, NOTHING);
    assert!(run.success, "{}", run.errors);
    assert_eq!(run.log, apt_get(Some("doas")));
}

#[test]
fn nothing_escalates_without_sudo_or_doas() {
    let run = Host::with(&["apt-get"]).run(USER, NOTHING);
    assert!(run.success, "{}", run.errors);
    assert_eq!(run.log, apt_get(None));
}

#[test]
fn root_runs_the_package_manager_itself() {
    let run = Host::with(&["sudo", "doas", "apt-get"]).run(ROOT, NOTHING);
    assert!(run.success, "{}", run.errors);
    assert_eq!(run.log, apt_get(None));
}

#[test]
fn each_family_installs_its_packages_with_the_first_manager_found() {
    let families = [
        format!("dnf install -y {DNF}"),
        format!("yum install -y {DNF}"),
        format!("zypper install -y {ZYPPER}"),
        format!("pacman -Syu --needed --noconfirm {PACMAN}"),
        format!("xbps-install -Syu {XBPS}"),
        format!("emerge -u {EMERGE}"),
    ];
    for (first, command) in families.iter().enumerate() {
        let mut programs = vec!["sudo"];
        programs.extend(&MANAGERS[first + 1..]);
        let run = Host::with(&programs).run(USER, NOTHING);
        assert!(run.success, "{command}: {}", run.errors);
        let mut recorded = vec!["id -u".to_owned()];
        recorded.extend(escalated(Some("sudo"), std::slice::from_ref(command)));
        assert_eq!(run.log, lines(&recorded), "{command}");
    }
}

#[test]
fn a_failing_step_fails_the_script() {
    let run = Host::with(&["sudo", "apt-get"]).run(USER, "apt-get");
    assert!(!run.success);
    let update = "apt-get update";
    let mut recorded = vec!["id -u".to_owned()];
    recorded.extend(escalated(
        Some("sudo"),
        &[
            format!("env DEBIAN_FRONTEND=noninteractive {update}"),
            format!("DEBIAN_FRONTEND=noninteractive {update}"),
        ],
    ));
    assert_eq!(run.log, lines(&recorded));
}

#[test]
fn without_a_package_manager_the_script_fails_with_a_message() {
    let run = Host::with(&["sudo", "doas"]).run(USER, NOTHING);
    assert!(!run.success);
    assert_eq!(run.log, "id -u\n");
    assert_eq!(
        run.errors,
        "script/linux: no supported package manager found; looked for apt-get, dnf, yum, zypper, pacman, xbps-install and emerge\n"
    );
}

#[test]
fn the_recorder_fails_when_it_cannot_record() {
    let host = Host::with(&["apt-get"]);
    let output = host
        .command(&host.bin().join("apt-get"))
        .env_remove("TX_RECORD_LOG")
        .output()
        .expect("the recorder runs");
    assert!(!host.finish(&output).success);
}
