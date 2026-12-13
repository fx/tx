use std::{
    fs,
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
const STARTUP: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(50);
const WITHOUT_WEBGPU: &str = "delete Navigator.prototype.gpu;";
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

fn active_port(profile: &Path) -> Result<(u16, String), String> {
    let started = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(profile.join(ACTIVE_PORT))
            && let Some((port, path)) = text.split_once('\n')
            && let Ok(port) = port.trim().parse()
            && !path.trim().is_empty()
        {
            return Ok((port, path.trim().to_owned()));
        }
        if started.elapsed() > STARTUP {
            return Err(String::from("the browser did not open its debugging port"));
        }
        thread::sleep(STEP);
    }
}

impl Browser {
    pub fn launch(executable: &Path, graphics: Graphics) -> Result<Self, String> {
        let profile = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut command = Command::new(executable);
        command
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--hide-scrollbars",
                "--mute-audio",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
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
        let connected = active_port(profile.path()).and_then(|(port, path)| {
            Socket::connect(port, &path).map_err(|error| error.to_string())
        });
        match connected {
            Ok(socket) => Ok(Self {
                graphics,
                child,
                socket,
                next: 0,
                events: Vec::new(),
                _profile: profile,
            }),
            Err(error) => {
                drop(child.kill());
                drop(child.wait());
                Err(error)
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
            self.events.push(answer);
        }
    }

    pub fn open(&mut self, url: &str, height: u32) -> Result<String, String> {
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
            &json!({ "width": WIDTH, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        )?;
        if self.graphics == Graphics::WebGl2 {
            self.call(
                page,
                "Page.addScriptToEvaluateOnNewDocument",
                &json!({ "source": WITHOUT_WEBGPU }),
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
