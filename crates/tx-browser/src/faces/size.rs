use std::fs;

use super::{Context, scenarios::Scenario};
use crate::fixtures::write;

const RESPONSES: &str = "target/web/faces";
const LOADED: &str = "Promise.all([location, ...performance.getEntriesByType(\"resource\").filter(({ name }) => name.includes(\"/-/shell/\"))].map(async ({ href, name = href }) => [new URL(name).pathname, await (await fetch(name)).text()]))";

pub const SCENARIOS: &[(&str, Scenario)] = &[(
    "what a page loads before the face's own files is kept to be measured",
    kept,
)];

fn kept(context: &mut Context<'_>) -> Result<(), String> {
    let responses = context.repository.join(RESPONSES);
    if responses.exists() {
        fs::remove_dir_all(&responses)
            .map_err(|error| format!("cannot clear {}: {error}", responses.display()))?;
    }
    let mut face = context.open("/broken/fine")?;
    face.shows("fine")?;
    let loaded = face.evaluate(LOADED)?;
    for response in loaded.as_array().ok_or("the page loaded nothing")? {
        let [path, text] = [0, 1].map(|index| response[index].as_str().unwrap_or_default());
        let name = match path.strip_prefix("/-/shell/live/") {
            Some(file) => file.replace('/', "-"),
            None if path == "/broken/fine" => String::from("index.html"),
            None => continue,
        };
        write(&responses.join(name), text.as_bytes())?;
    }
    face.quiet()
}
