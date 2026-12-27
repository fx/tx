use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use base64::Engine as _;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::socket::Socket;

const ACTIVE_PORT: &str = "DevToolsActivePort";
const STDERR: &str = "browser-stderr.log";
const STDERR_LINES: usize = 20;
const STARTUP: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(50);
const CRASHED: &str = "Inspector.targetCrashed";
const WITHOUT_WEBGPU: &str = "delete Navigator.prototype.gpu;";
const RESOLVED: &str =
    "--host-resolver-rules=MAP pictures.example.com ~NOTFOUND, MAP faces.example.com 127.0.0.1";
pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graphics {
    WebGpu,
    WebGl2,
}

impl Graphics {
    pub fn name(self) -> &'static str {
        match self {
            Self::WebGpu => "WebGPU",
            Self::WebGl2 => "WebGL 2",
        }
    }

    pub fn backend(self) -> &'static str {
        match self {
            Self::WebGpu => "BrowserWebGpu",
            Self::WebGl2 => "Gl",
        }
    }
}

pub struct Browser {
    pub graphics: Graphics,
    child: Child,
    socket: Socket,
    next: u64,
    pub events: Vec<Value>,
    crashed: Vec<String>,
    _profile: TempDir,
}

impl Drop for Browser {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

fn runs_as_root() -> bool {
    fs::read_to_string("/proc/self/status").is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("Uid:"))
            .and_then(|ids| ids.split_whitespace().next())
            == Some("0")
    })
}

fn active_port(profile: &Path, child: &mut Child) -> Result<(u16, String), String> {
    let started = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(profile.join(ACTIVE_PORT))
            && let Some((port, path)) = text.split_once('\n')
            && let Ok(port) = port.trim().parse()
            && !path.trim().is_empty()
        {
            return Ok((port, path.trim().to_owned()));
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "the browser did not open its debugging port: it exited with {status}"
            ));
        }
        if started.elapsed() > STARTUP {
            return Err(format!(
                "the browser did not open its debugging port within {} s",
                STARTUP.as_secs()
            ));
        }
        thread::sleep(STEP);
    }
}

fn crashed(event: &Value) -> Option<&str> {
    if event["method"].as_str() == Some(CRASHED) {
        event["sessionId"].as_str()
    } else {
        None
    }
}

fn last_lines(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let tail = &lines[lines.len().saturating_sub(STDERR_LINES)..];
    if tail.is_empty() {
        return String::from("; it wrote nothing to standard error");
    }
    format!(
        "; the last lines it wrote to standard error:\n{}",
        tail.join("\n")
    )
}

impl Browser {
    pub fn launch(executable: &Path, graphics: Graphics, trusted: &str) -> Result<Self, String> {
        let profile = tempfile::tempdir().map_err(|error| error.to_string())?;
        let stderr = profile.path().join(STDERR);
        let errors = File::create(&stderr)
            .map_err(|error| format!("cannot create {}: {error}", stderr.display()))?;
        let mut command = Command::new(executable);
        command
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg(format!("--ignore-certificate-errors-spki-list={trusted}"))
            .arg(RESOLVED)
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-dev-shm-usage",
                "--hide-scrollbars",
                "--mute-audio",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(errors);
        if graphics == Graphics::WebGpu {
            command.arg("--enable-unsafe-webgpu");
        }
        if runs_as_root() {
            command.arg("--no-sandbox");
        }
        let mut child = command
            .arg("about:blank")
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
        let connected = active_port(profile.path(), &mut child).and_then(|(port, path)| {
            Socket::connect(port, &path).map_err(|error| error.to_string())
        });
        match connected {
            Ok(socket) => Ok(Self {
                graphics,
                child,
                socket,
                next: 0,
                events: Vec::new(),
                crashed: Vec::new(),
                _profile: profile,
            }),
            Err(error) => {
                drop(child.kill());
                drop(child.wait());
                Err(format!("{error}{}", last_lines(&stderr)))
            }
        }
    }

    pub fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: &Value,
    ) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = Value::from(session);
        }
        self.socket
            .send(&message.to_string())
            .map_err(|error| format!("{method}: {error}"))?;
        loop {
            if session.is_some_and(|session| self.crashed.iter().any(|crashed| crashed == session))
            {
                return Err(format!("{method}: the page crashed"));
            }
            let text = self
                .socket
                .receive()
                .map_err(|error| format!("{method}: {error}"))?;
            let answer: Value =
                serde_json::from_str(&text).map_err(|error| format!("{method}: {error}"))?;
            if answer.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(error) = answer.get("error") {
                    return Err(format!("{method}: {error}"));
                }
                return Ok(answer.get("result").cloned().unwrap_or(Value::Null));
            }
            if let Some(session) = crashed(&answer) {
                self.crashed.push(session.to_owned());
            }
            self.events.push(answer);
        }
    }

    pub fn open(&mut self, url: &str, height: u32, prepared: &[&str]) -> Result<String, String> {
        self.scaled(url, height, 1.0, prepared)
    }

    pub fn scaled(
        &mut self,
        url: &str,
        height: u32,
        scale: f64,
        prepared: &[&str],
    ) -> Result<String, String> {
        let target = self.call(
            None,
            "Target.createTarget",
            &json!({ "url": "about:blank" }),
        )?;
        let target = target["targetId"].as_str().unwrap_or_default().to_owned();
        let attached = self.call(
            None,
            "Target.attachToTarget",
            &json!({ "targetId": target, "flatten": true }),
        )?;
        let session = attached["sessionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let page = Some(session.as_str());
        self.call(page, "Runtime.enable", &json!({}))?;
        self.call(page, "Log.enable", &json!({}))?;
        self.call(page, "Page.enable", &json!({}))?;
        self.call(
            page,
            "Emulation.setFocusEmulationEnabled",
            &json!({ "enabled": true }),
        )?;
        self.call(
            page,
            "Emulation.setDeviceMetricsOverride",
            &json!({ "width": WIDTH, "height": height, "deviceScaleFactor": scale, "mobile": false }),
        )?;
        if self.graphics == Graphics::WebGl2 {
            self.call(
                page,
                "Page.addScriptToEvaluateOnNewDocument",
                &json!({ "source": WITHOUT_WEBGPU }),
            )?;
        }
        for source in prepared {
            self.call(
                page,
                "Page.addScriptToEvaluateOnNewDocument",
                &json!({ "source": source }),
            )?;
        }
        self.call(page, "Page.navigate", &json!({ "url": url }))?;
        Ok(session)
    }

    pub fn evaluate(&mut self, session: &str, expression: &str) -> Result<Value, String> {
        let answer = self.call(
            Some(session),
            "Runtime.evaluate",
            &json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
        )?;
        if let Some(exception) = answer.get("exceptionDetails") {
            return Err(format!("{expression}: {exception}"));
        }
        Ok(answer["result"]["value"].clone())
    }

    pub fn screenshot(&mut self, session: &str) -> Result<image::RgbaImage, String> {
        let shot = self.call(
            Some(session),
            "Page.captureScreenshot",
            &json!({ "format": "png" }),
        )?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(shot["data"].as_str().unwrap_or_default())
            .map_err(|error| error.to_string())?;
        image::load_from_memory(&bytes)
            .map(image::DynamicImage::into_rgba8)
            .map_err(|error| error.to_string())
    }

    pub fn close(&mut self, session: &str) -> Result<(), String> {
        let target = self.call(Some(session), "Target.getTargetInfo", &json!({}))?;
        let target = target["targetInfo"]["targetId"].clone();
        self.call(None, "Target.closeTarget", &json!({ "targetId": target }))
            .map(drop)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        let started = Instant::now();
        loop {
            let found = self.call(None, "Target.getTargets", &json!({}))?;
            let pages: Vec<&Value> = found["targetInfos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|page| page["type"] == "page" && page["url"] != "about:blank")
                .collect();
            if pages.is_empty() {
                return Ok(());
            }
            if started.elapsed() > STARTUP {
                return Err(format!("the browser did not close {pages:?}"));
            }
            for page in pages {
                let target = json!({ "targetId": page["targetId"] });
                drop(self.call(None, "Target.closeTarget", &target));
            }
            thread::sleep(STEP);
        }
    }

    pub fn click(&mut self, session: &str) -> Result<(), String> {
        for kind in ["mousePressed", "mouseReleased"] {
            self.call(
                Some(session),
                "Input.dispatchMouseEvent",
                &json!({ "type": kind, "x": WIDTH / 2, "y": HEIGHT / 2, "button": "left", "clickCount": 1 }),
            )?;
        }
        Ok(())
    }

    pub fn mouse(
        &mut self,
        session: &str,
        kind: &str,
        (x, y): (f64, f64),
        count: u32,
    ) -> Result<(), String> {
        let button = if kind == "mouseMoved" { "none" } else { "left" };
        self.call(
            Some(session),
            "Input.dispatchMouseEvent",
            &json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }),
        )
        .map(drop)
    }

    pub fn wheel(&mut self, session: &str, (x, y): (f64, f64), down: f64) -> Result<(), String> {
        self.call(
            Some(session),
            "Input.dispatchMouseEvent",
            &json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": down }),
        )
        .map(drop)
    }

    pub fn drag(
        &mut self,
        session: &str,
        (from, to): ((f64, f64), (f64, f64)),
        modifiers: u32,
    ) -> Result<(), String> {
        for (kind, (x, y), buttons) in [
            ("mousePressed", from, 1),
            ("mouseMoved", to, 1),
            ("mouseReleased", to, 0),
        ] {
            self.call(
                Some(session),
                "Input.dispatchMouseEvent",
                &json!({
                    "type": kind, "x": x, "y": y, "button": "left", "buttons": buttons,
                    "clickCount": 1, "modifiers": modifiers,
                }),
            )?;
        }
        Ok(())
    }

    pub fn discover(&mut self) -> Result<(), String> {
        self.call(
            None,
            "Target.setDiscoverTargets",
            &json!({ "discover": true }),
        )
        .map(drop)
    }

    pub fn pages(&self, prefix: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for event in &self.events {
            let info = &event["params"]["targetInfo"];
            let discovered = matches!(
                event["method"].as_str(),
                Some("Target.targetCreated" | "Target.targetInfoChanged")
            );
            if discovered
                && info["type"].as_str() == Some("page")
                && info["url"]
                    .as_str()
                    .is_some_and(|url| url.starts_with(prefix))
                && let Some(target) = info["targetId"].as_str()
                && !found.iter().any(|known| known == target)
            {
                found.push(target.to_owned());
            }
        }
        found
    }

    pub fn inspect(&mut self, target: &str, expression: &str) -> Result<Value, String> {
        let attached = self.call(
            None,
            "Target.attachToTarget",
            &json!({ "targetId": target, "flatten": true }),
        )?;
        let session = attached["sessionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let value = self.evaluate(&session, expression);
        self.call(None, "Target.closeTarget", &json!({ "targetId": target }))?;
        value
    }

    pub fn resize(&mut self, session: &str, width: u32, height: u32) -> Result<(), String> {
        self.call(
            Some(session),
            "Emulation.setDeviceMetricsOverride",
            &json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        )
        .map(drop)
    }

    pub fn grant_clipboard(&mut self, origin: &str) -> Result<(), String> {
        self.call(
            None,
            "Browser.grantPermissions",
            &json!({
                "origin": origin,
                "permissions": ["clipboardReadWrite", "clipboardSanitizedWrite"],
            }),
        )
        .map(drop)
    }

    pub fn key(&mut self, session: &str, down: &Value) -> Result<(), String> {
        let mut up = down.clone();
        up["type"] = Value::from("keyUp");
        if let Some(fields) = up.as_object_mut() {
            fields.remove("text");
        }
        self.call(Some(session), "Input.dispatchKeyEvent", down)?;
        self.call(Some(session), "Input.dispatchKeyEvent", &up)
            .map(drop)
    }

    pub fn messages(&self, session: &str) -> Vec<String> {
        self.events
            .iter()
            .filter(|event| event["sessionId"].as_str() == Some(session))
            .filter_map(|event| match event["method"].as_str() {
                Some("Runtime.consoleAPICalled") => Some(
                    event["params"]["args"]
                        .as_array()
                        .map_or_else(String::new, |args| {
                            args.iter()
                                .map(|arg| {
                                    arg["value"]
                                        .as_str()
                                        .map_or_else(|| arg["value"].to_string(), str::to_owned)
                                })
                                .collect::<Vec<_>>()
                                .join(" ")
                        }),
                ),
                Some("Log.entryAdded") => {
                    event["params"]["entry"]["text"].as_str().map(str::to_owned)
                }
                Some("Runtime.exceptionThrown") => {
                    Some(event["params"]["exceptionDetails"].to_string())
                }
                _ => None,
            })
            .collect()
    }
}

const SHELL: &str = "chrome-headless-shell";
const INSIDE: &str = "chrome-headless-shell-linux64/chrome-headless-shell";

fn builds(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root.join(SHELL))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

pub fn prune(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut removed = Vec::new();
    for build in builds(root) {
        if !build.join(INSIDE).is_file() {
            fs::remove_dir_all(&build)
                .map_err(|error| format!("cannot remove {}: {error}", build.display()))?;
            removed.push(build);
        }
    }
    Ok(removed)
}

pub fn executable(root: &Path) -> Result<PathBuf, String> {
    let found = builds(root)
        .into_iter()
        .map(|build| build.join(INSIDE))
        .find(|path| path.is_file());
    found.ok_or_else(|| {
        format!(
            "no chrome-headless-shell under {}; run `mise run web:browser`",
            root.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::{net::TcpStream, path::Path, process::Command};

    use serde_json::{Value, json};

    use super::{Browser, Graphics};
    use crate::socket::{TIMEOUT, tests::answering};

    fn driving(messages: &[Value]) -> (Browser, TcpStream) {
        let messages: Vec<String> = messages.iter().map(Value::to_string).collect();
        let (socket, peer) = answering(&messages, TIMEOUT);
        let browser = Browser {
            graphics: Graphics::WebGl2,
            child: Command::new("true").spawn().expect("a process"),
            socket,
            next: 0,
            events: Vec::new(),
            crashed: Vec::new(),
            _profile: tempfile::tempdir().expect("a directory"),
        };
        (browser, peer)
    }

    fn crash(session: &str) -> Value {
        json!({ "method": "Inspector.targetCrashed", "sessionId": session })
    }

    fn refusal(executable: &str) -> String {
        match Browser::launch(Path::new(executable), Graphics::WebGl2, "") {
            Ok(_) => panic!("{executable} is not a browser"),
            Err(error) => error,
        }
    }

    #[test]
    fn a_browser_that_exits_reports_its_status_and_standard_error() {
        let error = refusal("ls");
        assert!(
            error.starts_with(
                "the browser did not open its debugging port: it exited with exit status: 2; the last lines it wrote to standard error:\n"
            ),
            "{error}"
        );
        assert!(error.contains("--remote-debugging-port=0"), "{error}");
    }

    #[test]
    fn a_browser_that_exits_silently_says_so() {
        assert_eq!(
            refusal("false"),
            "the browser did not open its debugging port: it exited with exit status: 1; it wrote nothing to standard error"
        );
    }

    #[test]
    fn a_page_that_crashes_fails_the_call_that_waits_for_it() {
        let (mut browser, _peer) = driving(&[
            json!({ "method": "Page.loadEventFired", "sessionId": "page" }),
            crash("page"),
            json!({ "id": 1, "result": "answered" }),
        ]);
        assert_eq!(
            browser.call(Some("page"), "Runtime.evaluate", &json!({})),
            Err(String::from("Runtime.evaluate: the page crashed"))
        );
    }

    #[test]
    fn another_page_that_crashes_leaves_a_call_waiting_for_its_answer() {
        let (mut browser, _peer) =
            driving(&[crash("other"), json!({ "id": 1, "result": "answered" })]);
        assert_eq!(
            browser.call(Some("page"), "Runtime.evaluate", &json!({})),
            Ok(json!("answered"))
        );
    }
}
