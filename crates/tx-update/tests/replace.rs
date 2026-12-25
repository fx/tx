use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs, io,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

use async_signal::{Signal, Signals};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tx_market::git::{Environment, SystemGit};
use tx_update::{Build, Context, Programs, Releases, SystemPrograms};

static SERIAL: Mutex<()> = Mutex::new(());

const PUBLISHED: &str = "#!/bin/sh\necho 'tx 3.3.0'\n";

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

type Routes = Arc<Mutex<BTreeMap<String, (String, usize, Vec<u8>)>>>;

struct Rig {
    root: TempDir,
    origin: String,
    routes: Routes,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let origin = format!("http://{}", listener.local_addr().expect("an address"));
        let routes: Routes = Arc::default();
        let requests: Arc<Mutex<Vec<String>>> = Arc::default();
        let (served, recorded) = (Arc::clone(&routes), Arc::clone(&requests));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut head = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push(line.trim_end().to_owned());
                }
                let path = head
                    .first()
                    .and_then(|line| line.split(' ').nth(1))
                    .unwrap_or_default()
                    .to_owned();
                recorded.lock().expect("the log").push(head.join("\n"));
                let (status, length, body) = served
                    .lock()
                    .expect("the routes")
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| ("404 Not Found".to_owned(), 7, b"missing".to_vec()));
                let mut reply = format!(
                    "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n"
                )
                .into_bytes();
                reply.extend(body);
                drop((&stream).write_all(&reply));
            }
        });
        let rig = Self {
            root: tempfile::tempdir().expect("a temporary directory"),
            origin,
            routes,
            requests,
        };
        fs::create_dir_all(rig.path("bin")).expect("a bin directory");
        fs::create_dir_all(rig.path("data/tx/marketplaces")).expect("a store");
        fs::write(rig.location(), "old").expect("an installed executable");
        rig.release(&["SHA256SUMS", "tx-linux-x64"]);
        rig.serve("/download/tx-linux-x64", PUBLISHED.as_bytes());
        rig.sums(&format!(
            "{}  tx-linux-arm64\n{} *tx-linux-x64\n",
            hex(b"other"),
            hex(PUBLISHED.as_bytes())
        ));
        rig
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    fn location(&self) -> PathBuf {
        self.path("bin/tx")
    }

    fn serve(&self, path: &str, body: &[u8]) {
        self.declare(path, body.len(), body);
    }

    fn declare(&self, path: &str, length: usize, body: &[u8]) {
        self.routes.lock().expect("the routes").insert(
            path.to_owned(),
            ("200 OK".to_owned(), length, body.to_vec()),
        );
    }

    fn redirect(&self, path: &str, location: &str) {
        self.routes.lock().expect("the routes").insert(
            path.to_owned(),
            (format!("302 Found\r\nlocation: {location}"), 0, Vec::new()),
        );
    }

    fn assets(&self, assets: &[(&str, &str)]) {
        let assets: Vec<String> = assets
            .iter()
            .map(|(name, url)| format!(r#"{{"name": "{name}", "browser_download_url": "{url}"}}"#))
            .collect();
        self.serve(
            "/releases/latest",
            format!(
                r#"{{"tag_name": "v3.3.0", "assets": [{}]}}"#,
                assets.join(", ")
            )
            .as_bytes(),
        );
    }

    fn sums(&self, text: &str) {
        self.serve("/download/SHA256SUMS", text.as_bytes());
    }

    fn release(&self, assets: &[&str]) {
        let assets: Vec<String> = assets
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name": "{name}", "browser_download_url": "{}/download/{name}"}}"#,
                    self.origin
                )
            })
            .collect();
        self.serve(
            "/releases/latest",
            format!(
                r#"{{"tag_name": "v3.3.0", "assets": [{}]}}"#,
                assets.join(", ")
            )
            .as_bytes(),
        );
    }

    fn update(&self, programs: &dyn Programs, location: &Path) -> (u8, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut context = Context {
            environment: Environment::default()
                .with("XDG_DATA_HOME", self.path("data"))
                .with("GH_TOKEN", "placeholder-token"),
            releases: Releases {
                url: format!("{}/releases/latest", self.origin),
                authenticated: false,
                loopback: true,
            },
            git: &SystemGit,
            programs,
            build: Build {
                version: "3.2.0".to_owned(),
                release: true,
                platform: "linux-x64".to_owned(),
            },
            location: Ok(location.to_path_buf()),
            out: &mut out,
            err: &mut err,
        };
        let code = tx_update::run(&[OsString::from("tx")], &mut context);
        (
            code,
            String::from_utf8(out).expect("UTF-8"),
            String::from_utf8(err).expect("UTF-8"),
        )
    }

    fn leftovers(&self) -> Vec<String> {
        fs::read_dir(self.path("bin"))
            .expect("the bin directory")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect()
    }

    fn untouched(&self) {
        assert_eq!(fs::read(self.location()).expect("the executable"), b"old");
        assert_eq!(self.leftovers(), Vec::<String>::new());
    }

    fn failure(&self, expected: &str) {
        let (code, _, err) = self.update(&SystemPrograms, &self.location());
        assert_eq!(code, 1, "{err}");
        assert!(err.starts_with(&format!("tx: tx: {expected}")), "{err}");
        self.untouched();
    }
}

#[test]
fn a_verified_download_replaces_the_executable_in_one_step() {
    let _serial = serial();
    let rig = Rig::new();
    let (code, out, err) = rig.update(&SystemPrograms, &rig.location());
    assert_eq!(code, 0, "{err}");
    assert!(
        out.ends_with(&format!(
            "tx: updated; {} now reports tx 3.3.0\n",
            rig.location().display()
        )),
        "{out}"
    );
    assert_eq!(
        fs::read_to_string(rig.location()).expect("the executable"),
        PUBLISHED
    );
    assert_eq!(rig.leftovers(), Vec::<String>::new());
    let requests = rig.requests.lock().expect("the log").clone();
    assert_eq!(requests.len(), 3);
    for download in &requests {
        assert!(
            !download.to_ascii_lowercase().contains("authorization"),
            "{download}"
        );
        assert!(!download.contains("tx-web"), "{download}");
    }
}

#[test]
fn a_checksum_mismatch_replaces_nothing() {
    let _serial = serial();
    let rig = Rig::new();
    let wrong = hex(b"something else");
    rig.sums(&format!("{wrong}  tx-linux-x64\n"));
    rig.failure(&format!(
        "the downloaded tx-linux-x64 does not match its published checksum: SHA256SUMS lists {wrong}, the download hashes to {}",
        hex(PUBLISHED.as_bytes())
    ));
}

#[test]
fn a_download_that_is_cut_off_replaces_nothing() {
    let _serial = serial();
    let rig = Rig::new();
    let path = "/download/tx-linux-x64";
    rig.declare(path, PUBLISHED.len() + 1, PUBLISHED.as_bytes());
    rig.failure(&format!("cannot download {}{path}: ", rig.origin));
}

#[test]
fn a_download_that_cannot_be_written_replaces_nothing() {
    let _serial = serial();
    if env::var_os("TX_TEST_FILE_LIMIT").is_some() {
        let rig = Rig::new();
        let body = vec![b'x'; 64 * 1024];
        rig.serve("/download/tx-linux-x64", &body);
        rig.sums(&format!("{}  tx-linux-x64\n", hex(&body)));
        let _signals = Signals::new([Signal::Xfsz]).expect("a signal handler");
        let limit = getrlimit(Resource::Fsize);
        let lowered = Rlimit {
            current: Some(4096),
            maximum: limit.maximum,
        };
        setrlimit(Resource::Fsize, lowered).expect("a lower limit");
        rig.failure("cannot write the new executable: File too large");
        setrlimit(Resource::Fsize, limit).expect("the old limit");
        return;
    }
    let limited = Command::new(env::current_exe().expect("this program"))
        .args([
            "--exact",
            "a_download_that_cannot_be_written_replaces_nothing",
        ])
        .env("TX_TEST_FILE_LIMIT", "1")
        .output()
        .expect("another process");
    let out = String::from_utf8_lossy(&limited.stdout);
    assert!(limited.status.success(), "{out}");
    assert!(out.contains("1 passed"), "{out}");
}

#[test]
fn a_staged_executable_reporting_the_wrong_version_replaces_nothing() {
    let _serial = serial();
    let rig = Rig::new();
    let wrong = "#!/bin/sh\necho 'tx 3.2.9'\n";
    rig.serve("/download/tx-linux-x64", wrong.as_bytes());
    rig.sums(&format!("{}  tx-linux-x64\n", hex(wrong.as_bytes())));
    rig.failure(
        "the downloaded tx-linux-x64 reports \"tx 3.2.9\" rather than \"tx 3.3.0\"; nothing was replaced",
    );
    let failing = "#!/bin/sh\nexit 3\n";
    rig.serve("/download/tx-linux-x64", failing.as_bytes());
    rig.sums(&format!("{}  tx-linux-x64\n", hex(failing.as_bytes())));
    let (code, _, err) = rig.update(&SystemPrograms, &rig.location());
    assert_eq!(code, 1);
    assert!(err.contains(" exited with exit status: 3"), "{err}");
    rig.untouched();
}

#[test]
fn an_unwritable_location_is_reported_without_escalating() {
    let _serial = serial();
    let rig = Rig::new();
    let bin = rig.path("bin");
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o500)).expect("read-only");
    let (code, _, err) = rig.update(&SystemPrograms, &rig.location());
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).expect("writable");
    assert_eq!(code, 1, "{err}");
    assert!(
        err.starts_with(&format!(
            "tx: tx: cannot write the new executable beside {}; tx does not acquire privileges, so run the update as a user who can write to {}: ",
            rig.location().display(),
            bin.display()
        )),
        "{err}"
    );
    rig.untouched();
}

#[test]
fn missing_or_unlisted_assets_replace_nothing() {
    let _serial = serial();
    let rig = Rig::new();
    rig.release(&["tx-linux-x64"]);
    rig.failure("release v3.3.0 publishes no SHA256SUMS");
    rig.release(&["SHA256SUMS"]);
    rig.failure("release v3.3.0 publishes no tx-linux-x64");
    rig.sums(&format!("{}  tx-linux-arm64\nmalformed\n", hex(b"other")));
    rig.failure("the SHA256SUMS of release v3.3.0 lists no tx-linux-x64");
    rig.routes
        .lock()
        .expect("the routes")
        .remove("/download/SHA256SUMS");
    rig.failure(&format!(
        "{}/download/SHA256SUMS answered 404 Not Found",
        rig.origin
    ));
    rig.sums(&format!("{}  tx-linux-x64\n", hex(PUBLISHED.as_bytes())));
    rig.release(&["SHA256SUMS", "tx-linux-x64"]);
    rig.routes
        .lock()
        .expect("the routes")
        .remove("/download/tx-linux-x64");
    rig.failure(&format!(
        "{}/download/tx-linux-x64 answered 404 Not Found",
        rig.origin
    ));
}

#[test]
fn a_location_that_cannot_be_replaced_is_reported() {
    let _serial = serial();
    let rig = Rig::new();
    let directory = rig.path("bin/tx-directory");
    fs::create_dir_all(directory.join("inside")).expect("a directory in the way");
    let (code, _, err) = rig.update(&SystemPrograms, &directory);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.starts_with(&format!(
            "tx: tx: cannot move the new executable onto {}: ",
            directory.display()
        )),
        "{err}"
    );
    assert_eq!(rig.leftovers(), Vec::<String>::new());
}

struct Refusing<'a> {
    refused: &'a dyn Fn(&OsStr) -> bool,
}

impl Programs for Refusing<'_> {
    fn run(
        &self,
        program: &OsStr,
        arguments: &[&OsStr],
        environment: &Environment,
    ) -> io::Result<Output> {
        if (self.refused)(program) {
            return Err(io::Error::other("refused"));
        }
        SystemPrograms.run(program, arguments, environment)
    }
}

#[test]
fn an_unreadable_version_is_never_named() {
    let _serial = serial();
    let rig = Rig::new();
    let location = rig.location();
    let installed = location.clone().into_os_string();
    let after = Refusing {
        refused: &|program| program == installed.as_os_str(),
    };
    let (code, out, err) = rig.update(&after, &location);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.ends_with(&format!(
            "tx: replaced {}, but its version could not be read: {} could not be run: refused\n",
            location.display(),
            location.display()
        )),
        "{out}"
    );
    fs::write(&location, "old").expect("restored");
    let staged = Refusing {
        refused: &|program| program.to_string_lossy().contains(".tx-update-"),
    };
    let (code, _, err) = rig.update(&staged, &location);
    assert_eq!(code, 1);
    assert!(err.contains(" could not be run: refused"), "{err}");
    rig.untouched();
}

#[test]
fn a_download_or_a_redirect_over_plain_http_replaces_nothing() {
    let _serial = serial();
    let rig = Rig::new();
    let sums = format!("{}/download/SHA256SUMS", rig.origin);
    let insecure = "http://192.0.2.1/download/tx-linux-x64";
    rig.assets(&[("SHA256SUMS", &sums), ("tx-linux-x64", insecure)]);
    rig.failure(&format!(
        "refused {insecure}: tx retrieves releases over HTTPS only"
    ));
    rig.release(&["SHA256SUMS", "tx-linux-x64"]);
    rig.redirect(
        "/download/tx-linux-x64",
        "http://192.0.2.1/download/tx-linux-x64",
    );
    rig.failure(&format!(
        "cannot reach {}/download/tx-linux-x64",
        rig.origin
    ));
    rig.redirect("/download/SHA256SUMS", "http://192.0.2.1/SHA256SUMS");
    rig.failure(&format!("cannot reach {sums}"));
    let requests = rig.requests.lock().expect("the log").clone();
    assert!(
        requests
            .iter()
            .all(|request| request.contains("Host: 127.0.0.1")
                || request.to_ascii_lowercase().contains("host: 127.0.0.1")),
        "{requests:?}"
    );
}
