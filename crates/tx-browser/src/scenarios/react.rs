use std::{
    fs, thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::Context;
use crate::{browser::HEIGHT, fixtures};

const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const BUTTON: (f64, f64) = (100.0, 50.0);

fn recorded(context: &Context<'_>) -> Result<Value, String> {
    let path = context
        .deployment
        .marketplace(fixtures::REACT)
        .join("react/vendor.json");
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let record: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let modules = record["modules"]
        .as_array()
        .ok_or("the record names no modules")?;
    modules
        .iter()
        .map(|module| {
            let name = module["name"].as_str().ok_or("a module has no name")?;
            let own = module["exports"]
                .as_array()
                .ok_or("a module has no names")?;
            let mut exports = own.clone();
            exports.push(json!("default"));
            exports.sort_by(|one, other| one.as_str().cmp(&other.as_str()));
            Ok((name.to_owned(), json!({ "exports": exports, "own": own })))
        })
        .collect()
}

fn shows(context: &mut Context<'_>, session: &str, wanted: &str) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let shown = context
            .browser
            .evaluate(session, "globalThis.shown?.() ?? null")?;
        if shown == wanted {
            return Ok(());
        }
        if started.elapsed() > PATIENCE {
            return Err(format!(
                "the component shows {shown}, not {wanted:?}\n--- console ---\n{}",
                context.browser.messages(session).join("\n")
            ));
        }
        thread::sleep(STEP);
    }
}

pub fn react(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let recorded = recorded(context)?;
    let address = context
        .server
        .address(&format!("marketplaces/{}/index.html", fixtures::REACT));
    let session = context.browser.open(&address, HEIGHT, &[])?;
    shows(context, &session, "count 0 pending false")?;
    let names = context.browser.evaluate(
        &session,
        "for (const { own } of Object.values(names)) own.sort(); names",
    )?;
    if names != recorded {
        return Err(format!(
            "the modules export\n{names}\nbut the record says\n{recorded}"
        ));
    }
    for kind in ["mousePressed", "mouseReleased"] {
        context.browser.mouse(&session, kind, BUTTON, 1)?;
    }
    shows(context, &session, "count 1 pending false")?;
    let put = context.browser.evaluate(&session, "putAtOnce(7)")?;
    if put != "count 7 pending false" {
        return Err(format!("within flushSync the component shows {put}"));
    }
    let messages = context.browser.messages(&session);
    if !messages.is_empty() {
        return Err(format!("the page reported\n{}", messages.join("\n")));
    }
    context.browser.close(&session)?;
    Ok(Vec::new())
}
