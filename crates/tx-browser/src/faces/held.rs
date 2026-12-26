use std::{fs, path::Path, thread, time::Instant};

use serde_json::{Value, json};

use super::{
    Context, PATIENCE, STEP, Web, command, current,
    fixtures::{self, STREAMS},
    scenarios::Scenario,
};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[(
    "a face held back for a plugin only it uses says why, draws that plugin's component once approved, and shows the notice when it is held back again, while the command always runs",
    held,
)];

const COUNTER: &str = "tx.command(({ out }) => out(\"3 notes\\n\"));\n";
const FACE: &str =
    "import { Badge } from \"tx:widgets\";\nexport default () => <Badge text=\"shared\" />;\n";
const WIDGETS: &str =
    "export const Badge = ({ text }: { readonly text: string }) => <b>{text}</b>;\n";
const PAGE: &str = "[document.body?.innerText ?? \"\", document.scripts.length]";

fn installed(
    root: &Path,
    name: &str,
    plugin: &Value,
    files: &[(&str, &str)],
) -> Result<(), String> {
    let path = current::cloned(root, name);
    let declared = json!({ "plugins": [plugin] });
    write(
        &path.join(".tx/config.json"),
        declared.to_string().as_bytes(),
    )?;
    for (file, text) in files {
        write(&path.join(file), text.as_bytes())?;
    }
    fixtures::committed(&path)
}

fn runs(executable: &Path, root: &Path) -> Result<(), String> {
    let output = command(executable, root)
        .arg("notes")
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() && output.stdout == b"3 notes\n" {
        return Ok(());
    }
    Err(format!("tx notes gave {output:?}"))
}

fn says(context: &mut Context<'_>, scripts: usize, parts: &[&str]) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let mut face = context.open("/notes")?;
        let page = face.until(PAGE, |page| page[0] != "")?;
        face.close()?;
        let shown = page[0].as_str().unwrap_or_default();
        if page[1] == scripts && parts.iter().all(|part| shown.contains(*part)) {
            return Ok(());
        }
        if started.elapsed() > PATIENCE {
            return Err(format!("the page does not say {parts:?}: {page}"));
        }
        thread::sleep(STEP);
    }
}

fn held(context: &mut Context<'_>) -> Result<(), String> {
    let web = Web::bare(context.executable, context.repository)?;
    let (executable, root) = (context.executable, web.root.path());
    let mut context = Context {
        executable,
        repository: context.repository,
        browser: context.browser,
        web: &web,
    };
    let notes = json!({ "name": "notes", "entry": "notes.ts", "web": "face.tsx", "webUses": { "widgets": "^1.0.0" } });
    installed(
        root,
        "desk",
        &notes,
        &[("notes.ts", COUNTER), ("face.tsx", FACE)],
    )?;
    says(
        &mut context,
        0,
        &[
            "The face of notes cannot be served: ",
            "no installed plugin is named widgets",
            "This does not affect tx notes.",
        ],
    )?;
    runs(executable, root)?;

    let widgets = json!({ "name": "widgets", "web": "widgets.tsx", "provides": { "version": "1.0.0" }, "capabilities": { "browse": true } });
    installed(root, "supply", &widgets, &[("widgets.tsx", WIDGETS)])?;
    for name in ["desk", "supply"] {
        let remedy = format!("tx marketplace approve {name}");
        says(
            &mut context,
            0,
            &[&remedy, "This does not affect tx notes."],
        )?;
        runs(executable, root)?;
        current::approve(executable, root, name)?;
    }
    says(&mut context, 3, &["shared"])?;

    let mut face = context.prepared("/notes", &[STREAMS])?;
    face.shows("shared")?;
    face.hears()?;
    face.unnotified()?;
    runs(executable, root)?;
    let approval = root.join("data/tx/approvals/supply.json");
    fs::remove_file(&approval)
        .map_err(|error| format!("{} is not removed: {error}", approval.display()))?;
    face.notified()?;
    face.holds(fixtures::SHOWN, &json!("shared"))?;
    runs(executable, root)?;
    current::approve(executable, root, "supply")?;
    face.unnotified()?;
    face.quiet()
}
