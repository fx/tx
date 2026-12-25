use serde_json::{Value, json};
use tx_ui::{Color, Theme, Variable};

use super::{Context, fixtures};

pub type Scenario = fn(&mut Context<'_>) -> Result<(), String>;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "tx web runs from the repository's own manifest and its start leads to the launcher's face",
        listed,
    ),
    (
        "a face uses providers' modules in turn, with one React and one module for each file however it is reached, under style sheets that all apply before it, a provider's first and each once",
        provided,
    ),
    (
        "the page's policy refuses an inline script and scripts and images of another origin",
        refused,
    ),
    ("the root element has the default theme's colours", coloured),
    (
        "href gives an address that decodes to its arguments and refuses what no address can carry",
        addressed,
    ),
    (
        "a memoized face is rendered again for another path or query, and navigate loads a page for another plugin",
        navigated,
    ),
    (
        "pages prefers a fixed part, whatever the order, gives each name its argument, says when nothing matches, and refuses patterns that conflict",
        routed,
    ),
    (
        "a followed link starts at the top with no page load, and back and forward return to what was shown and where",
        followed,
    ),
    (
        "the shell takes plain links inside the plugin and leaves every other to the browser",
        taken,
    ),
    (
        "in a browser without the Navigation API a link loads its page",
        alone,
    ),
    (
        "a render that throws shows its message and its components until the address changes",
        broken,
    ),
    (
        "a module that cannot be loaded and a missing style sheet are shown in place of the face, and a plugin with no component says so",
        unloaded,
    ),
];

fn listed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/")?;
    face.until("document.title", |title| title == "launcher")?;
    face.is("location.pathname", &json!("/launcher"))?;
    face.until(
        "document.querySelector(\"a[href='/mirror']\") !== null",
        |found| *found == json!(true),
    )?;
    face.evaluate("document.querySelector(\"a[href='/mirror']\").click()")?;
    face.shows("[]")?;
    face.quiet()
}

fn provided(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/pinboard")?;
    face.shows("count 0loaded")?;
    face.is("seen", &json!({ "agreed": true, "same": true }))?;
    face.evaluate("document.querySelector(\".probe\").click()")?;
    face.shows("count 1loaded")?;
    face.is(
        "[...document.styleSheets].map((sheet) => new URL(sheet.href).pathname.replace(\"/-/m/tools/live/\", \"\"))",
        &json!(["/-/shell/live/shell/shell.css", "shared.css", "base/base.css", "widgets.css", "pinboard/pinboard.css"]),
    )?;
    face.is(
        "(({ order, flexGrow, flexShrink }) => [order, flexGrow, flexShrink])(getComputedStyle(document.querySelector(\".probe\")))",
        &json!(["4", "3", "4"]),
    )?;
    face.is(
        "performance.getEntriesByType(\"resource\").filter(({ name }) => name.includes(\"/base/%5B\") || name.includes(\"/base/[\")).length",
        &json!(1),
    )?;
    face.is("document.title", &json!("pinboard"))?;
    face.quiet()
}

fn refused(context: &mut Context<'_>) -> Result<(), String> {
    let other = context.web.address.replace("127.0.0.1", "localhost");
    let mut face = context.open("/mirror")?;
    face.shows("[]")?;
    face.evaluate(&format!(
        "{{ const inline = document.createElement(\"script\"); inline.text = \"globalThis.ran = true\"; const script = document.createElement(\"script\"); script.src = \"{other}/-/shell/live/react/react.js\"; const picture = document.createElement(\"img\"); picture.src = \"{other}/-/m/tools/live/picture.svg\"; document.body.append(inline, script, picture); }}"
    ))?;
    let mut wanted = [
        String::from("script-src-elem inline"),
        format!("script-src-elem {other}/-/shell/live/react/react.js"),
        format!("img-src {other}/-/m/tools/live/picture.svg"),
    ];
    wanted.sort();
    face.until("violations.toSorted()", |found| *found == json!(wanted))?;
    face.is("typeof ran", &json!("undefined"))?;
    face.close()
}

fn coloured(context: &mut Context<'_>) -> Result<(), String> {
    let theme = Theme::DEFAULT;
    let mut wanted = vec![
        ("background", theme.background),
        ("foreground", theme.foreground),
    ];
    wanted.extend(Variable::ALL.map(|variable| {
        let ink = theme.paint(variable, None);
        (variable.name(), ink.bg.unwrap_or(ink.fg))
    }));
    let mut face = context.open("/mirror")?;
    face.shows("[]")?;
    for (name, Color { red, green, blue }) in wanted {
        face.is(
            &format!(
                "getComputedStyle(document.documentElement).getPropertyValue(\"--tx-{name}\")"
            ),
            &json!(format!("rgb({red} {green} {blue})")),
        )?;
    }
    face.is(
        "getComputedStyle(document.documentElement).colorScheme",
        &json!("dark"),
    )?;
    face.quiet()
}

fn addressed(context: &mut Context<'_>) -> Result<(), String> {
    for args in [
        json!([]),
        json!([""]),
        json!(["", ""]),
        json!(["", "x"]),
        json!(["tag", "a/b", ""]),
        json!(["?#[]@!$&'()*+,;=:|^`\"<>{}", "%2F%", "\\", "a b"]),
        json!(["\u{0}\n", "caf\u{e9} \u{1f600}", "...", ".x"]),
    ] {
        let mut face = context.open("/mirror/start")?;
        face.shows("[\"start\"]")?;
        let address = face.evaluate(&format!("href({args})"))?;
        let address = address.as_str().unwrap_or_default().to_owned();
        face.evaluate(&format!("navigate({args})"))?;
        face.is(fixtures::SHOWN, &json!(args.to_string()))?;
        face.is("location.pathname", &json!(address))?;
        face.quiet()?;
        let mut face = context.open(&address)?;
        face.shows(&args.to_string())?;
        face.quiet()?;
    }
    let mut face = context.open("/mirror")?;
    face.shows("[]")?;
    face.is("href([\"x\"], \"routed\")", &json!("/routed/x"))?;
    face.is(
        "href(Object.assign([\"a\", \"b\"], { [Symbol.iterator]: () => [][Symbol.iterator]() }))",
        &json!("/mirror/a/b"),
    )?;
    for call in ["href", "navigate"] {
        for argument in ["\".\"", "\"..\"", "\"\\ud800\""] {
            face.refused(
                &format!("{call}([\"a\", {argument}])"),
                "no address can carry",
            )?;
        }
    }
    face.refused("href([\"x\"], \"\")", "needs the name of a plugin")?;
    face.is("location.pathname", &json!("/mirror"))?;
    face.close()
}

fn navigated(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/mirror/a?q=1")?;
    face.shows("[\"a\"]?q=1")?;
    face.evaluate("globalThis.kept = history.length; navigate([\"a\"])")?;
    face.is(fixtures::SHOWN, &json!("[\"a\"]"))?;
    face.is("history.length - kept", &json!(1))?;
    face.evaluate("navigate([\"b\"], { replace: true })")?;
    face.is(fixtures::SHOWN, &json!("[\"b\"]"))?;
    face.is("history.length - kept", &json!(1))?;
    face.evaluate("history.back()")?;
    face.shows("[\"a\"]?q=1")?;
    face.is("typeof kept", &json!("number"))?;
    face.evaluate("navigate([\"new\"], { plugin: \"routed\" })")?;
    face.until("document.title", |title| title == "routed")?;
    face.shows("create {} 1")?;
    face.is("typeof kept", &json!("undefined"))?;
    face.quiet()
}

fn routed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/routed/7")?;
    face.shows("item {\"id\":\"7\"} 1")?;
    for (args, shown) in [
        (json!(["new"]), "create {} 1"),
        (json!([""]), "item {\"id\":\"\"} 1"),
        (json!(["7", "edit"]), "edit {\"id\":\"7\"} 2"),
        (json!(["tag", "edit"]), "tag {\"name\":\"edit\"} 2"),
        (json!(["tag", ""]), "untagged {} 2"),
        (json!(["x", "y"]), "two {\"a\":\"x\",\"b\":\"y\"} 2"),
        (json!([]), "list"),
        (json!(["a", "b", "c"]), "There is no such page."),
    ] {
        face.evaluate(&format!("navigate({args})"))?;
        face.is(fixtures::SHOWN, &json!(shown))?;
    }
    for (patterns, said) in [
        (
            "\"a/:x\": 1, \"a/:y\": 1",
            "\\\"a/:x\\\" and \\\"a/:y\\\" match",
        ),
        ("\":x/b/:x\": 1", "\\\":x/b/:x\\\" uses a name twice"),
    ] {
        face.refused(&format!("pages({{ {patterns} }})"), said)?;
    }
    face.close()
}

fn followed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/routed")?;
    face.shows("list")?;
    face.evaluate("globalThis.kept = true; scrollTo(0, 1900)")?;
    face.press("#new")?;
    face.shows("create {} 1")?;
    face.is("[scrollY, location.pathname]", &json!([0, "/routed/new"]))?;
    face.evaluate("navigate([\"tall\", \"1\"]); scrollTo(0, 700); navigate([\"tall\", \"2\"])")?;
    face.is("scrollY", &json!(0))?;
    face.evaluate("history.back()")?;
    face.until("[location.pathname, scrollY]", |found| {
        *found == json!(["/routed/tall/1", 700])
    })?;
    face.evaluate("history.go(-2)")?;
    face.shows("list")?;
    face.until("scrollY", |found| *found == json!(1900))?;
    face.evaluate("history.forward()")?;
    face.shows("create {} 1")?;
    face.is("kept", &json!(true))?;
    face.quiet()
}

const CLICKED: &str = "({ id, ...options }) => { const before = intercepted; const stop = (event) => { if (intercepted === before) { event.preventDefault(); } }; navigation.addEventListener(\"navigate\", stop); const link = (globalThis.shadow ?? document).querySelector(id); link.dispatchEvent(new MouseEvent(\"click\", { bubbles: true, cancelable: true, composed: true, ...options })); navigation.removeEventListener(\"navigate\", stop); return [intercepted - before, location.pathname + location.search + location.hash]; }";

const CLOSED: &str = "{ const host = document.createElement(\"div\"); const shadow = host.attachShadow({ mode: \"closed\" }); shadow.innerHTML = \"<a href=/links/x>x</a>\"; document.body.append(host); shadow.querySelector(\"a\").click(); }";

fn taken(context: &mut Context<'_>) -> Result<(), String> {
    let click = |options: &Value| format!("({CLICKED})({options})");
    let start = "/links/start?s";
    let mut face = context.open(start)?;
    face.until("document.querySelector(\"#at\")?.innerText", |at| {
        at == "start"
    })?;
    for id in [
        "other",
        "longer",
        "server",
        "malformed",
        "origin",
        "mail",
        "target",
        "download",
        "none",
        "button",
        "kept",
    ] {
        face.is(
            &click(&json!({ "id": format!("#{id}") })),
            &json!([0, start]),
        )
        .map_err(|error| format!("{id}: {error}"))?;
    }
    for option in ["altKey", "ctrlKey", "metaKey", "shiftKey", "button"] {
        let mut options = json!({ "id": "#path" });
        options[option] = json!(1);
        face.is(&click(&options), &json!([0, start]))?;
    }
    face.evaluate(
        "addEventListener(\"click\", (event) => event.preventDefault(), { once: true })",
    )?;
    face.is(&click(&json!({ "id": "#path" })), &json!([0, start]))?;
    face.evaluate("location.assign(\"#at\"); globalThis.stayed = true")?;
    face.is(
        &click(&json!({ "id": "#hash" })),
        &json!([0, "/links/start?s#at"]),
    )?;
    for (id, address, at) in [
        ("#path b", "/links/a%20b", "a b"),
        ("#stopped", "/links/stopped", "stopped"),
        ("#emptied", "/links/stopped", "stopped"),
        ("#encoded", "/%6cinks/x", "x"),
        ("#query", "/%6cinks/x?q=1", "x"),
    ] {
        face.is(&click(&json!({ "id": id })), &json!([1, address]))?;
        face.until("document.querySelector(\"#at\").innerText", |shown| {
            shown == at
        })?;
    }
    face.is(
        &click(&json!({ "id": "#query" })),
        &json!([0, "/%6cinks/x?q=1"]),
    )?;
    face.is(
        &click(&json!({ "id": "#emptied" })),
        &json!([1, "/%6cinks/x"]),
    )?;
    face.is("location.href.endsWith(\"/%6cinks/x?\")", &json!(true))?;
    face.is("stayed", &json!(true))?;
    face.is(
        "(() => { const before = intercepted; document.querySelector(\"#pushed\").click(); return [intercepted - before, location.pathname]; })()",
        &json!([0, "/links/x"]),
    )?;
    face.evaluate(
        "{ const host = document.createElement(\"div\"); globalThis.shadow = host.attachShadow({ mode: \"open\" }); shadow.innerHTML = \"<a id=in href=/links/shadow>in</a>\"; document.body.append(host); }",
    )?;
    face.is(
        &click(&json!({ "id": "#in" })),
        &json!([1, "/links/shadow"]),
    )?;
    face.is("stayed", &json!(true))?;
    face.close()?;
    for (id, click) in [
        ("sent", "document.querySelector(\"#sent\").click()"),
        ("assigned", "document.querySelector(\"#assigned\").click()"),
        (
            "drawn",
            "document.querySelector(\"#drawn\").dispatchEvent(new MouseEvent(\"click\", { bubbles: true, cancelable: true, composed: true }))",
        ),
        ("closed", CLOSED),
    ] {
        let mut face = context.open(start)?;
        face.until("document.querySelector(\"#at\")?.innerText", |at| {
            at == "start"
        })?;
        face.evaluate(&format!("globalThis.stayed = true; {click}"))?;
        face.until("document.querySelector(\"#at\")?.innerText", |at| at == "x")?;
        face.is("typeof stayed", &json!("undefined"))
            .map_err(|error| format!("{id}: {error}"))?;
        face.close()?;
    }
    Ok(())
}

fn alone(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.prepared("/routed", &["delete globalThis.navigation;"])?;
    face.shows("list")?;
    face.is("\"navigation\" in globalThis", &json!(false))?;
    face.evaluate("globalThis.kept = true; document.querySelector(\"#new\").click()")?;
    face.shows("create {} 1")?;
    face.is("typeof kept", &json!("undefined"))?;
    face.quiet()
}

fn broken(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = context.open("/broken")?;
    let shown = face.until(fixtures::SHOWN, |shown| {
        shown.as_str().is_some_and(|shown| shown.contains("luck"))
    })?;
    let shown = shown.as_str().unwrap_or_default();
    let mut rest = shown;
    for part in [
        "This page failed while it was drawn.",
        "Error: no <b>luck</b>",
        "Inner",
        "Outer",
    ] {
        rest = rest
            .split_once(part)
            .ok_or_else(|| format!("{part:?} is not shown in its place in {shown}"))?
            .1;
    }
    face.close()?;
    let mut face = context.open("/broken/fine")?;
    face.shows("fine")?;
    face.evaluate("document.querySelector(\"#bad\").click()")?;
    face.until(
        "document.querySelectorAll(\".tx-notice\").length",
        |found| *found == json!(1),
    )?;
    face.evaluate("history.back()")?;
    face.shows("fine")?;
    face.close()?;
    let mut face = context.open("/broken/odd")?;
    let shown = face.until(fixtures::SHOWN, |shown| {
        shown
            .as_str()
            .is_some_and(|shown| shown.contains("cannot be shown as text."))
    })?;
    if shown
        .as_str()
        .is_some_and(|shown| shown.contains("tools/live/broken.tsx"))
    {
        return face.close();
    }
    Err(format!("{shown} names no component"))
}

fn unloaded(context: &mut Context<'_>) -> Result<(), String> {
    for (address, said) in [
        ("/unstyled", "/-/m/tools/live/sheet.txt cannot be loaded."),
        ("/partial", "/gone.css cannot be loaded."),
        (
            "/unoffered",
            "TypeError: Failed to fetch dynamically imported module: http",
        ),
        (
            "/incomplete",
            "TypeError: Failed to fetch dynamically imported module: http",
        ),
        ("/odd", "What was thrown cannot be shown as text."),
        (
            "/widgets",
            "widgets offers modules only, so it has no page to show.",
        ),
    ] {
        let mut face = context.open(address)?;
        face.until(fixtures::SHOWN, |shown| {
            shown.as_str().is_some_and(|shown| shown.contains(said))
        })?;
        face.is("typeof mounted", &json!("undefined"))?;
        face.close()?;
    }
    Ok(())
}
