mod current;
mod feeds;
mod first;
mod fixtures;
mod globals;
mod held;
mod launcher;
mod live;
mod notes;
mod origin;
mod palette;
mod problems;
mod query;
mod reasons;
mod requests;
mod scenarios;
mod size;
mod storage;

use std::{
    cell::RefCell,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::{
    browser::{Browser, Graphics, HEIGHT},
    each,
};
use origin::Origin;
use scenarios::SCENARIOS;

const STARTUP: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const NAMED: &str = "faces.example.com";

struct Web {
    address: String,
    child: RefCell<Child>,
    open: Origin,
    guarded: Origin,
    root: TempDir,
}

impl Drop for Web {
    fn drop(&mut self) {
        self.stop();
    }
}

fn command(executable: &Path, root: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .current_dir(root)
        .env("HOME", root.join("home"))
        .env("XDG_DATA_HOME", root.join("data"))
        .stdin(Stdio::null());
    command
}

fn added(executable: &Path, root: &Path, marketplace: &Path, name: &str) -> Result<(), String> {
    let output = command(executable, root)
        .args(["marketplace", "add", "--approve", "--name", name])
        .arg(marketplace)
        .output()
        .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{} was not added: {}",
        marketplace.display(),
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn announced(child: &mut Child) -> String {
    let output = child.stdout.take();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        if let Some(output) = output {
            drop(BufReader::new(output).read_line(&mut line));
        }
        drop(sender.send(line));
    });
    receiver.recv_timeout(STARTUP).unwrap_or_default()
}

fn served(executable: &Path, root: &Path, listen: &str) -> Result<(Child, String), String> {
    let mut child = command(executable, root)
        .args(["web", "--listen", listen, "--host", NAMED])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
    let line = announced(&mut child);
    let address = line
        .strip_prefix("open ")
        .and_then(|rest| rest.split_once("/ in a browser"));
    if let Some((address, _)) = address {
        return Ok((child, address.to_owned()));
    }
    drop(child.kill());
    drop(child.wait());
    Err(format!("tx web printed no address in time: {line:?}"))
}

impl Web {
    fn start(executable: &Path, repository: &Path) -> Result<Self, String> {
        let root = tempfile::tempdir().map_err(|error| error.to_string())?;
        let written = root.path();
        let (open, guarded) = (Origin::start()?, Origin::start()?);
        for (name, marketplace) in [
            ("standard", repository.to_owned()),
            ("tools", fixtures::write_all(written)?),
            ("faulty", problems::write_faulty(written)?),
            ("granted", globals::write_granted(written)?),
            (
                "asking",
                requests::write_asking(written, [&open, &guarded])?,
            ),
            ("living", live::write_living(written, &open)?),
            ("choosing", palette::write_choosing(written)?),
            ("querying", query::write_querying(repository, written)?),
            ("example", notes::write_example(repository, written)?),
        ] {
            added(executable, written, &marketplace, name)?;
        }
        current::write_cloned(executable, written)?;
        Self::over(executable, root, [open, guarded])
    }

    fn bare(executable: &Path, repository: &Path) -> Result<Self, String> {
        let root = tempfile::tempdir().map_err(|error| error.to_string())?;
        launcher::write_bare(executable, repository, root.path())?;
        Self::over(executable, root, [Origin::start()?, Origin::start()?])
    }

    fn over(
        executable: &Path,
        root: TempDir,
        [open, guarded]: [Origin; 2],
    ) -> Result<Self, String> {
        let (child, address) = served(executable, root.path(), "127.0.0.1:0")?;
        Ok(Self {
            address,
            child: RefCell::new(child),
            open,
            guarded,
            root,
        })
    }

    fn stop(&self) {
        let mut child = self.child.borrow_mut();
        drop(child.kill());
        drop(child.wait());
    }

    fn listen(&self) -> &str {
        self.address.trim_start_matches("http://")
    }

    fn restart(&self, executable: &Path) -> Result<(), String> {
        let (child, _) = served(executable, self.root.path(), self.listen())?;
        *self.child.borrow_mut() = child;
        Ok(())
    }

    fn credential(&self, executable: &Path, args: &[&str], given: &str) -> Result<(), String> {
        let mut child = command(executable, self.root.path())
            .args(["web", "credential"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
        if let Some(mut input) = child.stdin.take() {
            input
                .write_all(given.as_bytes())
                .map_err(|error| error.to_string())?;
        }
        let status = child.wait().map_err(|error| error.to_string())?;
        if status.success() {
            return Ok(());
        }
        Err(format!("tx web credential {args:?} ended with {status}"))
    }
}

pub struct Context<'a> {
    executable: &'a Path,
    repository: &'a Path,
    browser: &'a mut Browser,
    web: &'a Web,
}

impl Context<'_> {
    fn open(&mut self, address: &str) -> Result<Face<'_>, String> {
        self.prepared(address, &[fixtures::VIOLATIONS, fixtures::INTERCEPTED])
    }

    fn prepared(&mut self, address: &str, scripts: &[&str]) -> Result<Face<'_>, String> {
        self.at(&format!("{}{address}", self.web.address), scripts)
    }

    fn on(&mut self, session: &str) -> Face<'_> {
        Face {
            browser: self.browser,
            session: session.to_owned(),
        }
    }

    fn at(&mut self, address: &str, scripts: &[&str]) -> Result<Face<'_>, String> {
        let session = self.browser.open(address, HEIGHT, scripts)?;
        Ok(Face {
            browser: self.browser,
            session,
        })
    }
}

struct Face<'a> {
    browser: &'a mut Browser,
    session: String,
}

impl Face<'_> {
    fn evaluate(&mut self, expression: &str) -> Result<Value, String> {
        self.browser.evaluate(&self.session, expression)
    }

    fn until(&mut self, expression: &str, done: impl Fn(&Value) -> bool) -> Result<Value, String> {
        let started = Instant::now();
        loop {
            let value = self.evaluate(expression)?;
            if done(&value) {
                return Ok(value);
            }
            if started.elapsed() > PATIENCE {
                return Err(format!(
                    "{expression} stays {value}\n--- console ---\n{}",
                    self.browser.messages(&self.session).join("\n")
                ));
            }
            thread::sleep(STEP);
        }
    }

    fn becomes(&mut self, expression: &str, wanted: &Value) -> Result<(), String> {
        self.until(expression, |value| value == wanted)
            .map(drop)
            .map_err(|error| format!("{wanted} never came: {error}"))
    }

    fn holds(&mut self, expression: &str, wanted: &Value) -> Result<(), String> {
        let value = self.evaluate(expression)?;
        if value == *wanted {
            return Ok(());
        }
        Err(format!("{expression} is {value}, not {wanted}"))
    }

    fn shows(&mut self, text: &str) -> Result<(), String> {
        self.until(fixtures::SHOWN, |shown| shown == text)
            .map(drop)
            .map_err(|error| format!("the page does not show {text:?}: {error}"))
    }

    fn is(&mut self, expression: &str, wanted: &Value) -> Result<(), String> {
        let bounded = format!(
            "Promise.race([{expression}, new Promise((_, reject) => {{ setTimeout(reject, {}, \"no answer in time\"); }})])",
            PATIENCE.as_millis()
        );
        self.holds(&bounded, wanted)
    }

    fn refused(&mut self, expression: &str, said: &str) -> Result<(), String> {
        match self.evaluate(expression) {
            Err(error) if error.contains(said) => Ok(()),
            other => Err(format!("{expression} gave {other:?}, not {said:?}")),
        }
    }

    fn press(&mut self, selector: &str) -> Result<(), String> {
        let at = self.evaluate(&format!(
            "(({{ x, y, width, height }}) => [x + width / 2, y + height / 2])(document.querySelector(\"{selector}\").getBoundingClientRect())"
        ))?;
        let coordinate = |index: usize| at[index].as_f64().ok_or("the element has no place");
        let at = (coordinate(0)?, coordinate(1)?);
        for kind in ["mousePressed", "mouseReleased"] {
            self.browser.mouse(&self.session, kind, at, 1)?;
        }
        Ok(())
    }

    fn key(&mut self, name: &str, modifiers: u32) -> Result<(), String> {
        let text = match name {
            "Enter" => "\r",
            _ if modifiers == 0 && name.chars().count() == 1 => name,
            _ => "",
        };
        let upper = name.to_ascii_uppercase();
        let code = match name {
            "Enter" => 13,
            "Escape" => 27,
            "ArrowUp" => 38,
            "ArrowDown" => 40,
            _ => upper.chars().next().map_or(0, u32::from),
        };
        self.browser.key(
            &self.session,
            &json!({
                "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" },
                "key": name, "text": text, "modifiers": modifiers, "windowsVirtualKeyCode": code,
            }),
        )
    }

    fn chosen(&mut self, wanted: &[&str]) -> Result<(), String> {
        let tree = self.browser.call(
            Some(&self.session),
            "Accessibility.getFullAXTree",
            &json!({}),
        )?;
        let nodes = tree["nodes"].as_array().ok_or("no accessibility tree")?;
        let named = |id: &Value| {
            nodes
                .iter()
                .find(|node| node["backendDOMNodeId"] == *id && node["role"]["value"] == "option")
                .map(|node| node["name"]["value"].clone())
        };
        let chosen: Vec<_> = nodes
            .iter()
            .filter(|node| node["role"]["value"] == "combobox")
            .filter_map(|node| node["properties"].as_array())
            .flatten()
            .filter(|property| property["name"] == "activedescendant")
            .map(|property| named(&property["value"]["relatedNodes"][0]["backendDOMNodeId"]))
            .collect();
        if json!(chosen) == json!(wanted) {
            return Ok(());
        }
        Err(format!(
            "the row a screen reader is told of is {chosen:?}, not {wanted:?}"
        ))
    }

    fn types(&mut self, text: &str) -> Result<(), String> {
        text.chars()
            .try_for_each(|character| self.key(&character.to_string(), 0))
    }

    fn close(self) -> Result<(), String> {
        self.browser.close(&self.session)
    }

    fn collect(&mut self) -> Result<(), String> {
        self.browser
            .call(
                Some(&self.session),
                "HeapProfiler.collectGarbage",
                &json!({}),
            )
            .map(drop)
    }

    fn unlogged(self) -> Result<(), String> {
        let messages = self.browser.messages(&self.session);
        if messages
            .iter()
            .all(|message| message.starts_with("Failed to load resource: "))
        {
            return self.close();
        }
        Err(format!("the page reported\n{}", messages.join("\n")))
    }

    fn quiet(self) -> Result<(), String> {
        let messages = self.browser.messages(&self.session);
        if messages.is_empty() {
            return self.close();
        }
        Err(format!("the page reported\n{}", messages.join("\n")))
    }
}

pub fn check(executable: &Path, browser: &Path, repository: &Path) -> Result<usize, String> {
    let executable: PathBuf = fs::canonicalize(executable).map_err(|error| {
        format!(
            "no tx executable at {}: {error}; run `mise run check:faces`",
            executable.display()
        )
    })?;
    let web = Web::start(&executable, repository)?;
    let scenarios = [
        SCENARIOS,
        globals::SCENARIOS,
        problems::SCENARIOS,
        current::SCENARIOS,
        held::SCENARIOS,
        palette::SCENARIOS,
        launcher::SCENARIOS,
        query::SCENARIOS,
        live::SCENARIOS,
        reasons::SCENARIOS,
        first::SCENARIOS,
        feeds::SCENARIOS,
        notes::SCENARIOS,
        requests::SCENARIOS,
        storage::SCENARIOS,
        size::SCENARIOS,
    ]
    .concat();
    each(
        Graphics::WebGl2,
        &scenarios,
        || Browser::launch(browser, Graphics::WebGl2, ""),
        |browser, scenario| {
            scenario(&mut Context {
                executable: &executable,
                repository,
                browser,
                web: &web,
            })
            .and_then(|()| browser.clear())
            .map(|()| Vec::new())
        },
    )
}
