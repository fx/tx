use std::{
    thread,
    time::{Duration, Instant},
};

use super::{Context, TALL, displays, letter, named, squashed};
use crate::{
    fixtures,
    page::Page,
    scenarios::links::{FEATURES, RECORDED, RECORDER},
    server::{OPENED, Server},
};

const SETTLE: Duration = Duration::from_millis(400);
const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const APPROVAL: &str = "browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it";

struct Browsed<'a> {
    page: Page<'a>,
    server: Server,
    origin: String,
    recorded: usize,
    served: usize,
}

impl Browsed<'_> {
    fn address(&self, name: &str) -> String {
        format!("{}{OPENED}{name}", self.origin)
    }

    fn calls(&mut self) -> Result<Vec<String>, String> {
        let recorded = self.page.evaluate(RECORDED)?;
        serde_json::from_str(recorded.as_str().unwrap_or("null"))
            .map_err(|error| format!("the page recorded no calls of window.open: {error}"))
    }

    fn opened(&mut self, what: &str, name: &str) -> Result<String, String> {
        let address = self.address(name);
        let expected = vec![format!("{address} {FEATURES}")];
        let started = Instant::now();
        let fresh = loop {
            let calls = self.calls()?;
            let fresh = calls.get(self.recorded..).unwrap_or_default().to_vec();
            if !fresh.is_empty() || started.elapsed() > PATIENCE {
                break fresh;
            }
            thread::sleep(STEP);
        };
        if fresh != expected {
            return Err(format!(
                "{what}: window.open was called with {fresh:?}, not {expected:?}"
            ));
        }
        self.recorded += 1;
        let page = format!("{OPENED}{name} referer absent");
        loop {
            let served = self.server.opened();
            let fresh = served.get(self.served..).unwrap_or_default().to_vec();
            if fresh == [page.clone()] {
                self.served = served.len();
                return Ok(format!("{what}: {address} opened"));
            }
            if started.elapsed() > PATIENCE || fresh.len() > 1 {
                return Err(format!(
                    "{what}: the harness served {fresh:?}, not [{page:?}]"
                ));
            }
            thread::sleep(STEP);
        }
    }

    fn nothing(&mut self, what: &str) -> Result<String, String> {
        thread::sleep(SETTLE);
        let calls = self.calls()?;
        let fresh = calls.get(self.recorded..).unwrap_or_default();
        let served = self.server.opened();
        let pages = served.get(self.served..).unwrap_or_default();
        if !fresh.is_empty() || !pages.is_empty() {
            return Err(format!(
                "{what}: window.open was called with {fresh:?} and the harness served {pages:?}"
            ));
        }
        Ok(format!("{what}: nothing opened"))
    }
}

fn wanted(text: &str, again: &str) -> String {
    match tx_plugin::address(text) {
        Ok(_) => again.to_owned(),
        Err(reason) => tx_plugin::unopenable(&reason),
    }
}

fn agrees(text: &str, worker: &str, again: &str) -> bool {
    let wanted = squashed(&wanted(text, again));
    let general = squashed(&tx_plugin::unopenable("it is not an address"));
    worker == wanted || (worker == general && wanted.starts_with(&format!("{general}:")))
}

fn tabled(screen: &str) -> Result<String, String> {
    let flat = squashed(screen);
    let table = flat
        .split_once("|table:")
        .and_then(|(_, rest)| rest.split_once("|end"))
        .map(|(table, _)| table)
        .ok_or_else(|| format!("the screen shows no table: {flat}"))?;
    let results: Vec<&str> = table.split('|').collect();
    let listed = fixtures::addresses();
    if results.len() != listed.len() {
        return Err(format!(
            "the worker answered {} of {} addresses",
            results.len(),
            listed.len()
        ));
    }
    let again = tx_plugin::browsed_again();
    let disagreeing: Vec<String> = listed
        .iter()
        .zip(&results)
        .filter(|(text, worker)| !agrees(text, worker, &again))
        .map(|(text, worker)| format!("{text:?}: the worker says {worker}"))
        .collect();
    if disagreeing.is_empty() {
        Ok(format!(
            "the worker's address check and tx-plugin's agree on {} addresses",
            listed.len()
        ))
    } else {
        Err(disagreeing.join("\n"))
    }
}

fn approved(browsed: &mut Browsed<'_>) -> Result<String, String> {
    let shown = displays(&mut browsed.page, "browsing needs your approval", APPROVAL)?;
    browsed.page.click()?;
    browsed.page.key(&letter("y").down)?;
    browsed.page.shows("keys 0 |")?;
    Ok(format!("the approval request shows {APPROVAL}: {shown}"))
}

fn keyed(browsed: &mut Browsed<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    browsed.page.key(&letter("o").down)?;
    browsed.page.shows("o: returned")?;
    notes.push(browsed.opened("a key that calls tx.browse once", "keyed")?);
    browsed.page.key(&letter("t").down)?;
    displays(
        &mut browsed.page,
        "keys 2 |",
        &format!("t: returned / {}", tx_plugin::browsed_again()),
    )?;
    notes.push(browsed.opened("a key that calls tx.browse twice", "twice")?);
    browsed.page.key(&letter("r").down)?;
    let refused = tx_plugin::unopenable("its scheme file is not http, https or mailto");
    displays(
        &mut browsed.page,
        "keys 3 |",
        &format!("r: {refused} / returned"),
    )?;
    notes.push(browsed.opened(
        "a refused address that throws before one that opens",
        "after",
    )?);
    Ok(notes)
}

fn escaped(browsed: &mut Browsed<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    browsed
        .page
        .key(&named("Escape", "Escape", 27, "escape").down)?;
    let screen = browsed.page.shows("escape: returned")?;
    notes.push(browsed.nothing(
        "Escape, which the browser does not count as a user activation, threw nothing and",
    )?);
    notes.push(tabled(&screen.text.concat())?);
    browsed.page.key(&letter("o").down)?;
    browsed.page.shows("keys 5 |")?;
    notes.push(browsed.opened("the next key after Escape", "keyed")?);
    Ok(notes)
}

fn browsed_page<'a>(context: &'a mut Context<'_>, plugin: &str) -> Result<Browsed<'a>, String> {
    let server = context.server.clone();
    let origin = format!("http://127.0.0.1:{}", server.port);
    let url = server.address(&format!("?plugin={plugin}"));
    let page = Page::prepared(context.browser, &url, TALL, &[RECORDER])?;
    let pages = server.opened().len();
    Ok(Browsed {
        page,
        server,
        origin,
        recorded: 0,
        served: pages,
    })
}

fn approved_plugin(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let mut browsed = browsed_page(context, "browsing")?;
    let mut notes = vec![approved(&mut browsed)?];
    notes.extend(keyed(&mut browsed)?);
    notes.extend(escaped(&mut browsed)?);
    browsed.page.close()?;
    Ok(notes)
}

fn undeclared(context: &mut Context<'_>) -> Result<String, String> {
    let mut browsed = browsed_page(context, "unbrowsing")?;
    browsed.page.shows("keys 0 |")?;
    browsed.page.key(&letter("o").down)?;
    displays(
        &mut browsed.page,
        "keys 1 |",
        "o: tx.browse is refused: the plugin has not declared the browse capability, or it was not approved",
    )?;
    let note = browsed.nothing("a plugin that does not declare browse was refused, and")?;
    browsed.page.close()?;
    Ok(note)
}

fn close_opened(context: &mut Context<'_>, origin: &str) {
    for target in context.browser.pages(&format!("{origin}{OPENED}")) {
        drop(context.browser.call(
            None,
            "Target.closeTarget",
            &serde_json::json!({ "targetId": target }),
        ));
    }
}

pub fn browse(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let origin = format!("http://127.0.0.1:{}", context.server.port);
    context.deployment.browse(&origin)?;
    context.deployment.offer(&[fixtures::BROWSING])?;
    context.browser.discover()?;
    let outcome = approved_plugin(context).and_then(|mut notes| {
        notes.push(undeclared(context)?);
        Ok(notes)
    });
    close_opened(context, &origin);
    context.deployment.offer(&[])?;
    outcome
}
