use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tx_ui::Size;

use crate::browser::Browser;

const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const PROBE: &str = "typeof globalThis.txScreen === \"function\" ? globalThis.txScreen() : null";
const DRAWN: &str = "typeof globalThis.txScreen === \"function\" ? (JSON.parse(globalThis.txScreen() ?? \"null\")?.drawn ?? null) : null";
const IMAGES: &str = "typeof globalThis.txScreen === \"function\" ? JSON.stringify((({ images, pictures }) => ({ images, pictures }))(JSON.parse(globalThis.txScreen() ?? \"{}\"))) : null";
const POINTER: &str = "JSON.stringify({ pointer: typeof globalThis.txPointer === \"function\" ? JSON.parse(globalThis.txPointer() ?? \"null\") : null, cursor: document.body.style.cursor })";
const BETWEEN_CLICKS: Duration = Duration::from_millis(200);
const HOLD_CLOCK: &str =
    "window.txNow = Date.now; window.txHeld = Date.now(); Date.now = () => window.txHeld; 0";
const WITHOUT_DEVICE_BOXES: &str =
    "delete ResizeObserverEntry.prototype.devicePixelContentBoxSize;";
const RELEASE_CLOCK: &str = "Date.now = window.txNow; 0";

#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    pub cell: (f64, f64),
    pub highlight: Option<String>,
    pub selected: Vec<String>,
    pub lines: Vec<(u64, String)>,
    pub cursor: String,
}

impl Pointer {
    pub fn at(&self, column: u16, row: u16) -> (f64, f64) {
        (
            (f64::from(column) + 0.5) * self.cell.0,
            (f64::from(row) + 0.5) * self.cell.1,
        )
    }
}

fn pointed(value: &Value) -> Option<Pointer> {
    let value: Value = serde_json::from_str(value.as_str()?).ok()?;
    let cell = value["pointer"]["cell"].as_array()?;
    let highlight = &value["pointer"]["highlight"];
    Some(Pointer {
        cell: (cell.first()?.as_f64()?, cell.get(1)?.as_f64()?),
        highlight: (!highlight.is_null()).then(|| {
            format!(
                "{} at {}{}",
                highlight["id"]
                    .as_str()
                    .or_else(|| highlight["href"].as_str())
                    .unwrap_or_default(),
                highlight["area"].as_str().unwrap_or_default(),
                highlight["corners"].as_str().unwrap_or_default()
            )
        }),
        selected: value["pointer"]["selected"]
            .as_array()?
            .iter()
            .map(|cells| cells.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?,
        lines: value["pointer"]["lines"]
            .as_array()?
            .iter()
            .map(|line| Some((line["row"].as_u64()?, line["text"].as_str()?.to_owned())))
            .collect::<Option<Vec<_>>>()?,
        cursor: value["cursor"].as_str()?.to_owned(),
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Images {
    pub placed: Vec<String>,
    pub pictures: Vec<String>,
}

fn imaged(value: &Value) -> Option<Images> {
    let value: Value = serde_json::from_str(value.as_str()?).ok()?;
    let lines = |name: &str| {
        value[name]
            .as_array()?
            .iter()
            .map(|line| line.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    };
    Some(Images {
        placed: lines("images")?,
        pictures: lines("pictures")?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub size: Size,
    pub text: Vec<String>,
    pub inks: Vec<String>,
    pub shapes: Vec<String>,
}

impl Screen {
    pub fn flat(&self) -> String {
        let joined = self
            .text
            .iter()
            .map(|line| {
                line.chars()
                    .map(|character| {
                        if ('\u{2500}'..='\u{257f}').contains(&character) {
                            ' '
                        } else {
                            character
                        }
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ");
        joined.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn shows(&self, text: &str) -> bool {
        self.flat().contains(text)
    }
}

pub struct Page<'a> {
    pub browser: &'a mut Browser,
    pub session: String,
}

fn parsed(value: &Value) -> Option<Screen> {
    let screen: Value = serde_json::from_str(value.as_str()?).ok()?;
    let number = |name: &str| {
        screen[name]
            .as_u64()
            .and_then(|number| u16::try_from(number).ok())
    };
    let lines = |name: &str| {
        screen[name]
            .as_array()?
            .iter()
            .map(|line| line.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    };
    let (text, inks, shapes) = (lines("text")?, lines("inks")?, lines("shapes")?);
    Some(Screen {
        size: Size {
            columns: number("columns")?,
            rows: number("rows")?,
        },
        text,
        inks,
        shapes,
    })
}

impl<'a> Page<'a> {
    pub fn open(browser: &'a mut Browser, url: &str, height: u32) -> Result<Self, String> {
        Self::prepared(browser, url, height, &[])
    }

    pub fn prepared(
        browser: &'a mut Browser,
        url: &str,
        height: u32,
        scripts: &[&str],
    ) -> Result<Self, String> {
        let session = browser.open(url, height, scripts)?;
        Self::started(browser, session)
    }

    pub fn scaled(
        browser: &'a mut Browser,
        url: &str,
        height: u32,
        scale: f64,
    ) -> Result<Self, String> {
        let session = browser.scaled(url, height, scale, &[WITHOUT_DEVICE_BOXES])?;
        Self::started(browser, session)
    }

    fn started(browser: &'a mut Browser, session: String) -> Result<Self, String> {
        let mut page = Self { browser, session };
        let backend = format!(
            "Browser graphics initialized successfully with {}",
            page.browser.graphics.backend()
        );
        page.until(
            &format!("the {} backend", page.browser.graphics.name()),
            |_, messages| messages.iter().any(|message| message.contains(&backend)),
        )?;
        Ok(page)
    }

    pub fn screen(&mut self) -> Result<Option<Screen>, String> {
        self.browser
            .evaluate(&self.session, PROBE)
            .map(|value| parsed(&value))
    }

    pub fn drawn(&mut self) -> Result<u64, String> {
        let drawn = self.browser.evaluate(&self.session, DRAWN)?;
        drawn
            .as_u64()
            .ok_or_else(|| format!("the page reports no count of frames drawn: {drawn}"))
    }

    pub fn messages(&self) -> Vec<String> {
        self.browser.messages(&self.session)
    }

    fn until(
        &mut self,
        what: &str,
        done: impl Fn(Option<&Screen>, &[String]) -> bool,
    ) -> Result<Option<Screen>, String> {
        let started = Instant::now();
        loop {
            let screen = self.screen()?;
            let messages = self.messages();
            if done(screen.as_ref(), &messages) {
                return Ok(screen);
            }
            if started.elapsed() > PATIENCE {
                let shown = screen.map_or_else(
                    || String::from("(nothing drawn)"),
                    |screen| screen.text.join("\n"),
                );
                return Err(format!(
                    "timed out waiting for {what}\n--- screen ---\n{shown}\n--- console ---\n{}",
                    messages.join("\n")
                ));
            }
            thread::sleep(STEP);
        }
    }

    pub fn shows(&mut self, text: &str) -> Result<Screen, String> {
        self.until(&format!("the screen to show \"{text}\""), |screen, _| {
            screen.is_some_and(|screen| screen.shows(text))
        })?
        .ok_or_else(|| format!("nothing drawn while waiting for \"{text}\""))
    }

    pub fn shows_only(&mut self, text: &str) -> Result<Screen, String> {
        self.until_screen(&format!("the screen to show only\n{text}"), |screen| {
            screen.text.join("\n").trim_end() == text
        })
    }

    pub fn until_screen(
        &mut self,
        what: &str,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<Screen, String> {
        self.until(what, |screen, _| screen.is_some_and(&done))?
            .ok_or_else(|| format!("nothing drawn while waiting for {what}"))
    }

    pub fn until_sized(&mut self, columns: u16, rows: u16) -> Result<Screen, String> {
        self.until(
            &format!("the screen to measure {columns}x{rows} cells"),
            |screen, _| {
                screen.is_some_and(|screen| {
                    screen.size.columns == columns && screen.size.rows == rows
                })
            },
        )?
        .ok_or_else(|| format!("nothing drawn while waiting for {columns}x{rows} cells"))
    }

    pub fn shows_line(&mut self, text: &str) -> Result<Screen, String> {
        self.until(&format!("a line to show \"{text}\""), |screen, _| {
            screen.is_some_and(|screen| screen.text.iter().any(|line| line.contains(text)))
        })?
        .ok_or_else(|| format!("nothing drawn while waiting for \"{text}\""))
    }

    pub fn images(&mut self, what: &str, done: impl Fn(&Images) -> bool) -> Result<Images, String> {
        let started = Instant::now();
        loop {
            let value = self.browser.evaluate(&self.session, IMAGES)?;
            let images = imaged(&value);
            if let Some(images) = images.as_ref().filter(|images| done(images)) {
                return Ok(images.clone());
            }
            if started.elapsed() > PATIENCE {
                return Err(format!(
                    "timed out waiting for {what}; the page shows {images:?}"
                ));
            }
            thread::sleep(STEP);
        }
    }

    pub fn pointer(
        &mut self,
        what: &str,
        done: impl Fn(&Pointer) -> bool,
    ) -> Result<Pointer, String> {
        let started = Instant::now();
        loop {
            let pointer = pointed(&self.browser.evaluate(&self.session, POINTER)?);
            if let Some(pointer) = pointer.filter(&done) {
                return Ok(pointer);
            }
            if started.elapsed() > PATIENCE {
                return Err(format!("timed out waiting for {what}"));
            }
            thread::sleep(STEP);
        }
    }

    pub fn mouse(&mut self, kind: &str, at: (f64, f64), count: u32) -> Result<(), String> {
        self.browser.mouse(&self.session, kind, at, count)
    }

    pub fn wheel(&mut self, at: (f64, f64), down: f64) -> Result<(), String> {
        self.browser.wheel(&self.session, at, down)
    }

    pub fn clicked(&mut self, at: (f64, f64), count: u32) -> Result<(), String> {
        for kind in ["mousePressed", "mouseReleased"] {
            self.mouse(kind, at, count)?;
        }
        Ok(())
    }

    pub fn clicks(&mut self, at: (f64, f64), count: u32) -> Result<(), String> {
        self.evaluate(HOLD_CLOCK)?;
        let clicked = self.clicked(at, 1).and_then(|()| {
            (2..=count).try_for_each(|click| {
                self.advance(BETWEEN_CLICKS)?;
                self.clicked(at, click)
            })
        });
        let released = self.evaluate(RELEASE_CLOCK).map(drop);
        clicked.and(released)
    }

    fn advance(&mut self, by: Duration) -> Result<(), String> {
        thread::sleep(by);
        self.evaluate(&format!("window.txHeld += {}; 0", by.as_millis()))
            .map(drop)
    }

    pub fn drag(&mut self, from: (f64, f64), to: (f64, f64), modifiers: u32) -> Result<(), String> {
        self.browser.drag(&self.session, (from, to), modifiers)
    }

    pub fn clipboard(&mut self) -> Result<String, String> {
        let text = self.evaluate("navigator.clipboard.readText()")?;
        text.as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("the clipboard could not be read: {text}"))
    }

    pub fn copied(&mut self, what: &str, wanted: &str) -> Result<String, String> {
        let started = Instant::now();
        loop {
            let copied = self.clipboard()?;
            if copied == wanted {
                return Ok(format!("{what} copied {copied:?}"));
            }
            if started.elapsed() > PATIENCE {
                return Err(format!(
                    "{what} left {copied:?} on the clipboard, not {wanted:?}"
                ));
            }
            thread::sleep(STEP);
        }
    }

    pub fn put(&mut self, text: &str) -> Result<(), String> {
        let written = serde_json::to_string(text).map_err(|error| error.to_string())?;
        self.put_made(&written)
    }

    pub fn put_made(&mut self, expression: &str) -> Result<(), String> {
        self.evaluate(&format!("navigator.clipboard.writeText({expression})"))
            .map(drop)
    }

    pub fn click(&mut self) -> Result<(), String> {
        self.browser.click(&self.session)
    }

    pub fn key(&mut self, down: &Value) -> Result<(), String> {
        self.browser.key(&self.session, down)
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        self.browser.resize(&self.session, width, height)
    }

    pub fn evaluate(&mut self, expression: &str) -> Result<Value, String> {
        self.browser.evaluate(&self.session, expression)
    }

    pub fn close(self) -> Result<(), String> {
        self.browser.close(&self.session)
    }
}
