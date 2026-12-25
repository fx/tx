use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::ChildStdout,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use base64::Engine as _;
use sha2::{Digest, Sha256};

use crate::support::{PATIENCE, Running, Sandbox, git, standard};

pub const CLOSED: &str = "default-src 'none'; frame-ancestors 'none'";
const LAST_WORDS: Duration = Duration::from_secs(5);
pub const IMPORT_MAP: &str = "<script type=\"importmap\">";
const WEB: &str = r#"{"name": "web", "entry": "./plugins/web/index.ts", "capabilities": {"listen": true, "marketplaces": true, "fetch": true, "storage": true, "memory": 256}}"#;

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn read(stream: &mut TcpStream) -> Self {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).expect("a whole reply");
        let end = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap_or_else(|| {
                let came = String::from_utf8_lossy(&bytes);
                panic!("the reply ended before its head did, after {came:?}")
            });
        let head = String::from_utf8(bytes[..end].to_vec()).expect("a head of text");
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|status| status.parse().ok())
            .expect("a status");
        let headers = lines
            .map(|line| line.split_once(": ").expect("a header"))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        Self {
            status,
            headers,
            body: bytes[end + 4..].to_vec(),
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(found, _)| found == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("a body of text")
    }

    pub fn script(&self, tag: &str) -> String {
        let text = self.text();
        let (_, rest) = text.split_once(tag).expect("the script's tag");
        let (script, _) = rest.split_once("</script>").expect("the script's end");
        script.to_owned()
    }

    pub fn map_hash(&self) -> String {
        let digest = Sha256::digest(self.script(IMPORT_MAP));
        base64::engine::general_purpose::STANDARD.encode(digest)
    }
}

pub struct Web {
    pub sandbox: Sandbox,
    pub address: String,
    child: Running,
    printed: BufReader<ChildStdout>,
}

impl Web {
    pub fn start(sandbox: Sandbox, options: &[&str]) -> Self {
        let mut args = vec!["web"];
        args.extend_from_slice(options);
        let mut child = sandbox.spawn(&args);
        let mut printed = BufReader::new(child.stdout.take().expect("the output"));
        let child = Running(Some(child));
        let mut line = String::new();
        printed.read_line(&mut line).expect("a line");
        let address = line
            .strip_prefix("open http://")
            .and_then(|rest| rest.strip_suffix("/ in a browser; stop with Ctrl-C\n"))
            .unwrap_or_else(|| panic!("no address in {line:?}"))
            .to_owned();
        Self {
            sandbox,
            address,
            child,
            printed,
        }
    }

    pub fn local(sandbox: Sandbox) -> Self {
        Self::start(sandbox, &["--listen", "127.0.0.1:0"])
    }

    pub fn opened(&self, head: &str, body: &[u8]) -> TcpStream {
        let mut stream = TcpStream::connect(&self.address).expect("the server accepts");
        stream.set_read_timeout(Some(PATIENCE)).expect("a bound");
        stream
            .write_all(format!("{head}\r\nConnection: close\r\n\r\n").as_bytes())
            .expect("the request is sent");
        stream.write_all(body).expect("the body is sent");
        stream
    }

    fn sent(&self, head: &str) -> Reply {
        self.answered(head, b"")
    }

    pub fn answered(&self, head: &str, body: &[u8]) -> Reply {
        let reply = Reply::read(&mut self.opened(head, body));
        for (name, value) in [
            ("cross-origin-resource-policy", "same-origin"),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "no-referrer"),
        ] {
            assert_eq!(reply.header(name), Some(value), "{head}: {reply:?}");
        }
        let shared = |(name, _): &(String, String)| name.starts_with("access-control-");
        assert!(!reply.headers.iter().any(shared), "{head}: {reply:?}");
        reply
    }

    pub fn raw(&self, head: &str) -> Reply {
        let reply = self.sent(head);
        let policy = reply.header("content-security-policy");
        assert_eq!(policy, Some(CLOSED), "{head}: {reply:?}");
        reply
    }

    pub fn face(&self, head: &str) -> Reply {
        let reply = self.sent(head);
        let policy = reply.header("content-security-policy");
        assert!(policy.is_some(), "{head}: {reply:?}");
        assert_eq!(
            policy == Some(CLOSED),
            reply.status != 200,
            "{head}: {reply:?}"
        );
        reply
    }

    fn asking(&self, target: &str) -> String {
        format!("GET {target} HTTP/1.1\r\nHost: {}", self.address)
    }

    pub fn page(&self, target: &str) -> Reply {
        self.face(&self.asking(target))
    }

    pub fn get(&self, target: &str) -> Reply {
        self.raw(&self.asking(target))
    }

    pub fn until(&self, target: &str, wanted: impl Fn(&Reply) -> bool) -> Reply {
        let started = Instant::now();
        loop {
            let reply = self.sent(&self.asking(target));
            if wanted(&reply) {
                return reply;
            }
            assert!(started.elapsed() < PATIENCE, "{target}: {reply:?}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn complaint(&mut self) -> String {
        let child = self.child.0.as_mut().expect("the server runs");
        let mut errors = child.stderr.take().expect("the errors");
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut line = Vec::new();
            let mut byte = [0];
            while line.last() != Some(&b'\n') && errors.read_exact(&mut byte).is_ok() {
                line.extend(byte);
            }
            drop(sender.send((line, errors)));
        });
        let (line, errors) = receiver.recv_timeout(PATIENCE).expect("a line of errors");
        child.stderr = Some(errors);
        String::from_utf8(line).expect("errors of text")
    }

    pub fn stopped(mut self) -> String {
        let mut child = self.child.0.take().expect("the server runs");
        child.kill().expect("the server is stopped");
        let mut rest = String::new();
        self.printed.read_to_string(&mut rest).expect("the rest");
        assert_eq!(rest, "");
        let output = child.wait_with_output().expect("the server ends");
        String::from_utf8(output.stderr).expect("errors of text")
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        if thread::panicking()
            && let Some(mut child) = self.child.0.take()
        {
            let started = Instant::now();
            while started.elapsed() < LAST_WORDS && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(10));
            }
            drop(child.kill());
            let mut printed = Vec::new();
            drop(self.printed.read_to_end(&mut printed));
            let printed = String::from_utf8_lossy(&printed);
            let output = child.wait_with_output();
            eprintln!("tx web printed {printed:?} and ended with {output:?}");
        }
    }
}

pub fn copied(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("a directory");
    for entry in fs::read_dir(from).expect("the plugin's files") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copied(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("a copy");
        }
    }
}

pub fn committed(root: &Path) -> String {
    git(root, &["init", "--quiet", "--initial-branch=main"]);
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "-m", "change"]);
    git(root, &["rev-parse", "HEAD"])
}

pub fn vendored() -> PathBuf {
    standard().join("plugins/web")
}

impl Sandbox {
    pub fn cloned(&self, name: &str, plugins: &str, files: &[(&str, &str)]) -> String {
        committed(&self.marketplace(name, plugins, files))
    }

    pub fn with_web() -> (Self, String) {
        let sandbox = Self::new();
        let root = sandbox.marketplace("standard", WEB, &[]);
        copied(&vendored(), &root.join("plugins/web"));
        let commit = committed(&root);
        sandbox.approved("standard");
        (sandbox, commit)
    }
}
