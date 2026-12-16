use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{Context, HEIGHT, function, letter, open};
use crate::{fixtures, page::Page};

const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const BOUND: Duration = tx_plugin::STOP_BOUND;
const EARLY: Duration = Duration::from_millis(100);
const NOTICES: &str = "tx-test.notices";
const HIDDEN: &str = "tx-test.pagehide";
const VISIBILITY: &str = "tx-test.visibility";
const WORKERS: &str = "tx-test.workers";

const RECORDER: &str = r#"(() => {
  const names = new WeakMap();
  const blobs = new Map();
  const Original = window.Worker;
  const markers = [["saver draft", "saver"], ["busy draft", "busy"], ["watcher born", "watcher"], ["keeper pong", "keeper"], ["caller born", "caller"], ["slow pong", "slow"]];
  const create = URL.createObjectURL;
  URL.createObjectURL = (object) => {
    const url = create.call(URL, object);
    blobs.set(url, object);
    return url;
  };
  const noted = (key, value) => {
    const seen = JSON.parse(localStorage.getItem(key) ?? "[]");
    seen.push(value);
    localStorage.setItem(key, JSON.stringify(seen));
  };
  window.Worker = class extends Original {
    constructor(url, options) {
      super(url, options);
      names.set(this, "unread");
      const blob = blobs.get(String(url));
      if (blob !== undefined) {
        blob.text().then((text) => {
          const found = markers.find(([marker]) => text.includes(marker));
          names.set(this, found === undefined ? "other" : found[1]);
          noted("tx-test.workers", found === undefined ? "other" : found[1]);
        });
      }
    }
  };
  const post = Original.prototype.postMessage;
  Original.prototype.postMessage = function (message, ...rest) {
    if (typeof message === "string" && message.startsWith('["stop"')) {
      noted("tx-test.notices", names.get(this) ?? "unknown");
    }
    return post.call(this, message, ...rest);
  };
  addEventListener("pagehide", (event) => {
    noted("tx-test.pagehide", event.persisted);
  });
  addEventListener("visibilitychange", () => {
    noted("tx-test.visibility", document.visibilityState);
  });
})();"#;

const SWITCHED: &str = r#"(() => {
  for (const [hidden, state] of [[true, "hidden"], [false, "visible"]]) {
    Object.defineProperty(document, "hidden", { value: hidden, configurable: true });
    Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
    document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
  }
  return 0;
})()"#;

const STORED: &str = r#"indexedDB.databases().then((found) => Promise.all(found
  .map((database) => database.name)
  .filter((name) => name.startsWith('["tx.storage"'))
  .map((name) => new Promise((resolve, reject) => {
    const opening = indexedDB.open(name);
    opening.onerror = () => reject(String(opening.error));
    opening.onsuccess = () => {
      const database = opening.result;
      if (!database.objectStoreNames.contains("values")) {
        database.close();
        resolve(null);
        return;
      }
      const store = database.transaction("values").objectStore("values");
      const keys = store.getAllKeys();
      const values = store.getAll();
      values.onsuccess = () => {
        database.close();
        const at = keys.result.findIndex(([scope, key]) => scope.endsWith("/PLUGIN") && key === "KEY");
        resolve(at === -1 ? null : String(values.result[at]));
      };
      values.onerror = () => {
        database.close();
        reject(String(values.error));
      };
    };
  }))).then((all) => all.find((value) => value !== null) ?? null))"#;

const BLOCK: &str = r#"indexedDB.databases().then((found) => {
  const name = found.map((database) => database.name).find((name) => name.startsWith('["tx.storage"'));
  if (name === undefined) {
    return false;
  }
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(name);
    opening.onerror = () => reject(String(opening.error));
    opening.onsuccess = () => {
      const database = opening.result;
      if (!database.objectStoreNames.contains("values")) {
        database.close();
        resolve(false);
        return;
      }
      window.txHold = true;
      const store = database.transaction("values", "readwrite").objectStore("values");
      let first = true;
      const keep = () => {
        const asked = store.get(0);
        asked.onsuccess = () => {
          if (first) {
            first = false;
            resolve(true);
          }
          if (window.txHold) {
            keep();
          } else {
            database.close();
          }
        };
      };
      keep();
    };
  });
})"#;

const RELEASE: &str = "(() => { window.txHold = false; return 0; })()";

fn waiting<T>(
    page: &mut Page<'_>,
    what: &str,
    mut found: impl FnMut(&mut Page<'_>) -> Result<Option<T>, String>,
) -> Result<T, String> {
    let started = Instant::now();
    loop {
        if let Some(value) = found(page)? {
            return Ok(value);
        }
        if started.elapsed() > PATIENCE {
            return Err(format!("timed out waiting for {what}"));
        }
        thread::sleep(STEP);
    }
}

fn approved(page: &mut Page<'_>, ready: &str) -> Result<(), String> {
    let asked = waiting(page, &format!("\"{ready}\" or an approval"), |page| {
        Ok(page.screen()?.and_then(|screen| {
            if screen.shows(ready) {
                Some(false)
            } else if screen.shows("needs your approval") {
                Some(true)
            } else {
                None
            }
        }))
    })?;
    if asked {
        page.click()?;
        page.key(&letter("y").down)?;
    }
    page.shows(ready).map(drop)
}

fn stored(page: &mut Page<'_>, plugin: &str, key: &str) -> Result<Option<String>, String> {
    let value = page.evaluate(&STORED.replace("PLUGIN", plugin).replace("KEY", key))?;
    Ok(value.as_str().map(str::to_owned))
}

fn listed(page: &mut Page<'_>, key: &str) -> Result<Value, String> {
    let text = page.evaluate(&format!("localStorage.getItem({})", json!(key)))?;
    match text.as_str() {
        Some(text) => serde_json::from_str(text).map_err(|error| error.to_string()),
        None => Ok(json!([])),
    }
}

fn forget(page: &mut Page<'_>) -> Result<(), String> {
    for key in [NOTICES, HIDDEN, VISIBILITY, WORKERS] {
        page.evaluate(&format!("localStorage.removeItem({})", json!(key)))?;
    }
    Ok(())
}

fn lines(page: &Page<'_>, wanted: &str) -> usize {
    page.messages()
        .iter()
        .filter(|message| message.contains(wanted))
        .count()
}

fn recorded<'a>(context: &'a mut Context<'_>, query: &str) -> Result<Page<'a>, String> {
    let url = context.server.address(query);
    Page::prepared(context.browser, &url, HEIGHT, &[RECORDER])
}

fn offered<T>(
    context: &mut Context<'_>,
    scenario: impl FnOnce(&mut Context<'_>) -> Result<T, String>,
) -> Result<T, String> {
    context.deployment.offer(&[fixtures::STOPS])?;
    let outcome = scenario(context);
    context.deployment.offer(&[])?;
    outcome
}

pub fn reloaded(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = open(context, "?plugin=saver", HEIGHT)?;
        approved(&mut page, "saver draft []")?;
        page.click()?;
        page.key(&letter("a").down)?;
        page.key(&letter("b").down)?;
        page.shows("saver draft [ab]")?;
        page.key(&function(8).down)?;
        let fresh = page.shows("restored ab")?;
        if !fresh.shows("saver draft []") {
            return Err(format!(
                "the reloaded plugin kept its state\n{}",
                fresh.text.join("\n")
            ));
        }
        page.key(&letter("w").down)?;
        page.shows("wrote")?;
        page.close()?;
        Ok(vec![String::from(
            "F8 called the handler, whose write the fresh start read back as \"ab\"",
        )])
    })
}

pub fn cut(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = open(context, "?plugin=busy", HEIGHT)?;
        approved(&mut page, "busy draft []")?;
        page.click()?;
        page.key(&letter("a").down)?;
        page.shows("busy draft [a]")?;
        page.key(&letter("s").down)?;
        let asked = Instant::now();
        page.key(&function(8).down)?;
        page.shows("restored a")?;
        let bounded = asked.elapsed();
        if bounded + EARLY < BOUND || bounded > BOUND * 3 {
            return Err(format!(
                "the busy handler was stopped {} ms after F8, against a bound of {} ms",
                bounded.as_millis(),
                BOUND.as_millis()
            ));
        }
        page.key(&letter("b").down)?;
        page.shows("busy draft [b]")?;
        let again = Instant::now();
        page.key(&function(8).down)?;
        waiting(&mut page, "the handler's write of \"b\"", |page| {
            Ok(stored(page, "busy", "draft")?.filter(|value| value.contains('b')))
        })?;
        page.key(&function(8).down)?;
        page.shows("restored b")?;
        let repeated = again.elapsed();
        if repeated + EARLY >= BOUND {
            return Err(format!(
                "a second F8 stopped the busy handler {} ms after the first, no sooner than the bound of {} ms",
                repeated.as_millis(),
                BOUND.as_millis()
            ));
        }
        let unfinished = lines(&page, "tx: busy did not finish stopping");
        if unfinished != 2 {
            return Err(format!(
                "the console holds {unfinished} lines naming the unfinished handler, not 2: {:?}",
                page.messages()
            ));
        }
        page.close()?;
        Ok(vec![
            format!(
                "the bound stopped a key's busy run and then the busy handler {} ms after F8, its write kept",
                bounded.as_millis()
            ),
            format!(
                "a second F8 stopped it {} ms after the first, its write kept",
                repeated.as_millis()
            ),
        ])
    })
}

fn caller(page: &mut Page<'_>) -> Result<Option<String>, String> {
    Ok(page.screen()?.and_then(|screen| {
        let flat = screen.flat();
        let words: Vec<&str> = flat.split_whitespace().collect();
        let at = words
            .windows(2)
            .position(|pair| pair == ["caller", "born"])?;
        words.get(at + 2).map(|birth| (*birth).to_owned())
    }))
}

pub fn overtaken(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = recorded(context, "?plugin=caller")?;
        forget(&mut page)?;
        approved(&mut page, "caller born")?;
        let birth = waiting(&mut page, "the caller's birth", caller)?;
        page.click()?;
        page.key(&letter("k").down)?;
        waiting(&mut page, "the slow provider's worker", |page| {
            let workers = listed(page, WORKERS)?;
            Ok(workers
                .as_array()
                .is_some_and(|workers| workers.contains(&json!("slow")))
                .then_some(()))
        })?;
        let asked = Instant::now();
        page.key(&function(8).down)?;
        let again = waiting(&mut page, "the fresh start", |page| {
            Ok(caller(page)?.filter(|again| *again != birth))
        })?;
        let took = asked.elapsed();
        let notices = listed(&mut page, NOTICES)?;
        let saved = stored(&mut page, "caller", "stopped")?;
        let reported = lines(&page, "tx: ");
        let unnotified = lines(&page, "tx: caller was stopped before it was notified");
        forget(&mut page)?;
        page.close()?;
        if took < Duration::from_secs(2)
            || took > Duration::from_secs(10)
            || notices != json!([])
            || saved.is_some()
            || reported != 1
            || unnotified != 1
        {
            return Err(format!(
                "F8 while the slow provider's entry module waited started the caller afresh after {took:?}, born {again}, with notices {notices}, its write {saved:?} and {reported} lines on the console"
            ));
        }
        Ok(vec![format!(
            "F8 while the slow provider's entry module waited cut its start at the deadline, so the caller born {birth} was stopped unnotified and started afresh after {} ms",
            took.as_millis()
        )])
    })
}

fn born(page: &mut Page<'_>) -> Result<(String, u64), String> {
    let screen = page.shows("watcher born")?;
    let flat = screen.flat();
    let words: Vec<&str> = flat.split_whitespace().collect();
    let at = words
        .iter()
        .position(|word| *word == "born")
        .ok_or_else(|| format!("no birth on screen: {flat}"))?;
    let birth = words.get(at + 1).copied().unwrap_or_default().to_owned();
    let ticks = words
        .get(at + 3)
        .and_then(|ticks| ticks.parse().ok())
        .ok_or_else(|| format!("no ticks on screen: {flat}"))?;
    Ok((birth, ticks))
}

pub fn alone(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = open(context, "?plugin=watcher", HEIGHT)?;
        approved(&mut page, "watcher born")?;
        page.click()?;
        let (birth, before) = born(&mut page)?;
        page.key(&letter("o").down)?;
        approved(&mut page, "saver draft []")?;
        page.key(&letter("c").down)?;
        page.shows("saver draft [c]")?;
        page.key(&function(8).down)?;
        page.shows("restored c")?;
        page.key(&letter("d").down)?;
        page.shows("saver draft [d]")?;
        page.key(&function(8).down)?;
        page.key(&function(8).down)?;
        page.shows("saver draft []")?;
        page.key(&letter("o").down)?;
        let (again, after) = born(&mut page)?;
        let screen = page.shows("watcher born")?;
        if again != birth || after <= before || screen.shows("failed") {
            return Err(format!(
                "the watcher was born {birth} with {before} ticks and is now born {again} with {after}\n{}",
                screen.text.join("\n")
            ));
        }
        if lines(&page, "tx: watcher") > 0 {
            return Err(format!(
                "the console reports the watcher: {:?}",
                page.messages()
            ));
        }
        page.close()?;
        Ok(vec![format!(
            "the watcher's busy runs went on through a reload and a repeated F8 of saver, its worker born {birth} and its ticks from {before} to {after}"
        )])
    })
}

pub fn closed(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = recorded(context, "?plugin=saver")?;
        forget(&mut page)?;
        approved(&mut page, "saver draft [")?;
        page.click()?;
        page.key(&letter("k").down)?;
        page.key(&letter("w").down)?;
        page.shows("wrote k")?;
        page.close()?;
        let mut page = open(context, "?plugin=saver", HEIGHT)?;
        page.shows("kept k")?;
        let hidden = listed(&mut page, HIDDEN)?;
        let notices = listed(&mut page, NOTICES)?;
        page.close()?;
        if hidden != json!([false]) || notices != json!(["saver"]) {
            return Err(format!(
                "closing the page recorded pagehide {hidden} and notices {notices}"
            ));
        }
        let mut page = recorded(context, "?plugin=watcher")?;
        forget(&mut page)?;
        approved(&mut page, "watcher born")?;
        page.click()?;
        page.key(&letter("o").down)?;
        approved(&mut page, "saver draft [")?;
        page.key(&letter("o").down)?;
        page.shows("watcher born")?;
        page.key(&letter("p").down)?;
        approved(&mut page, "busy draft []")?;
        page.key(&letter("k").down)?;
        page.shows("pinged keeper pong")?;
        page.key(&function(8).down)?;
        waiting(&mut page, "the notice to busy", |page| {
            Ok((listed(page, NOTICES)? == json!(["busy"])).then_some(()))
        })?;
        page.close()?;
        let mut page = open(context, "", HEIGHT)?;
        let hidden_again = listed(&mut page, HIDDEN)?;
        let notices_again = listed(&mut page, NOTICES)?;
        forget(&mut page)?;
        page.close()?;
        if hidden_again != json!([false]) || notices_again != json!(["busy", "watcher", "saver"]) {
            return Err(format!(
                "closing the page during a reload's wait recorded pagehide {hidden_again} and notices {notices_again}"
            ));
        }
        Ok(vec![
            String::from(
                "pagehide fired with persisted false, the notice was posted to saver, and its resolved write was read back",
            ),
            String::from(
                "a page closed during busy's reload posted the notice to the watcher and the saver it left running, in the order they started, and not again to busy nor to keeper, the provider the reload cut unnotified",
            ),
        ])
    })
}

pub fn hidden(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = recorded(context, "?plugin=saver")?;
        forget(&mut page)?;
        approved(&mut page, "saver draft [")?;
        page.click()?;
        let session = page.session.clone();
        for state in ["frozen", "active"] {
            page.browser.call(
                Some(&session),
                "Page.setWebLifecycleState",
                &json!({ "state": state }),
            )?;
        }
        page.evaluate(SWITCHED)?;
        page.key(&letter("a").down)?;
        page.shows("saver draft [a]")?;
        let visibility = listed(&mut page, VISIBILITY)?;
        let notices = listed(&mut page, NOTICES)?;
        let hidden = listed(&mut page, HIDDEN)?;
        forget(&mut page)?;
        page.close()?;
        if notices != json!([]) || hidden != json!([]) {
            return Err(format!(
                "freezing and resuming the page posted notices {notices} and pagehide {hidden}"
            ));
        }
        if visibility != json!(["hidden", "visible"]) {
            return Err(format!(
                "the page did not see itself hidden and shown again: {visibility}"
            ));
        }
        Ok(vec![String::from(
            "the headless browser cannot hide a page, so it was frozen and resumed, then told it was hidden and shown again as a tab switch tells it, and posted no notice while the plugin went on",
        )])
    })
}

fn holding(page: &mut Page<'_>) -> Result<(), String> {
    waiting(page, "the storage database to hold", |page| {
        Ok(page.evaluate(BLOCK)?.as_bool().filter(|held| *held))
    })
    .map(drop)
}

pub fn held(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    offered(context, |context| {
        let mut page = open(context, "?plugin=holder", HEIGHT)?;
        approved(&mut page, "holder draft []")?;
        page.click()?;
        page.key(&letter("r").down)?;
        page.shows("holder draft [r]")?;
        holding(&mut page)?;
        let asked = Instant::now();
        page.key(&function(8).down)?;
        page.shows("holder draft []")?;
        let fresh = asked.elapsed();
        page.evaluate(RELEASE)?;
        if fresh > BOUND * 3 {
            return Err(format!(
                "a held read and list kept the fresh start waiting {} ms after F8",
                fresh.as_millis()
            ));
        }
        page.key(&letter("w").down)?;
        page.shows("holder draft [w]")?;
        holding(&mut page)?;
        let asked = Instant::now();
        page.key(&function(8).down)?;
        let mut restarted = false;
        while asked.elapsed() < BOUND + BOUND / 2 {
            restarted |= page
                .screen()?
                .is_some_and(|screen| screen.shows("holder draft []"));
            thread::sleep(STEP);
        }
        let still = page
            .screen()?
            .is_some_and(|screen| screen.shows("holder draft [w]"));
        page.evaluate(RELEASE)?;
        if restarted || !still {
            return Err(format!(
                "the fresh start did not wait for the held write {} ms after F8",
                asked.elapsed().as_millis()
            ));
        }
        page.shows("restored w")?;
        let kept = stored(&mut page, "holder", "draft")?;
        page.close()?;
        if kept.as_deref() != Some("\"w\"") {
            return Err(format!("the held write read back as {kept:?}"));
        }
        Ok(vec![
            format!(
                "a read and a list held by the page's storage did not hold the fresh start, which came {} ms after F8",
                fresh.as_millis()
            ),
            format!(
                "a write held by the page's storage for {} ms past the bound kept the fresh start waiting, and landed before it",
                (BOUND / 2).as_millis()
            ),
        ])
    })
}
