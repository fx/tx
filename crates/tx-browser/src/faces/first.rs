use serde_json::json;

use super::{Context, Face, live::living, scenarios::Scenario};

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "useLive with watchFirst loads once when mounted and once when the page is shown again, after its watch has opened",
        opened,
    ),
    (
        "useLive with watchFirst loads once when its watch fails or throws, and not for a later failure",
        failed,
    ),
    (
        "useLive with watchFirst loads after 2 seconds when its watch neither opens nor fails, and again only when it opens after all",
        bounded,
    ),
    (
        "useLive with watchFirst loads at once when asked while it waits, and again only when its watch opens",
        asked,
    ),
    (
        "useLive with watchFirst takes a reload from a layout effect, when mounted and when the deps change, as part of the load that waits",
        eager,
    ),
    (
        "useLive drops the wait of watchFirst when the page or an Activity is hidden, the component goes or deps change",
        dropped,
    ),
    (
        "useLive with watchFirst loads nothing for a component mounted in a hidden page until it is shown",
        concealed,
    ),
    (
        "useLive with watchFirst loads once after a Suspense during which its watch opened, failed or stayed silent",
        suspended,
    ),
    (
        "useLive with watchFirst tries no watch again when a load removes its component, and waits anew when closing its watch shows the page again",
        reentered,
    ),
    (
        "useLive takes no notice of watchFirst without a watch",
        alone,
    ),
    (
        "useLive with watchFirst loads once for events, whether the stream is refused or opens",
        streamed,
    ),
    (
        "useLive opens the watch it began with, with and without watchFirst, when its source changes while an Activity hides its component",
        kept,
    ),
];

fn waiting<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = living(context)?;
    face.step(
        "set({ mounted: true, watched: true, source: { watchFirst: true } })",
        ["- -", "", "a0"],
    )?;
    face.waits(&[2000])?;
    Ok(face)
}

fn opened(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = waiting(context)?;
    face.step("watch().open()", ["- -", "a", "a0"])?;
    face.waits(&[])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.step("watch().item()", ["1 -", "aa", "a0"])?;
    face.step("load().resolve(2)", ["2 -", "aa", "a0"])?;
    face.step("conceal(true)", ["2 -", "aa", "a1"])?;
    face.waits(&[])?;
    face.step("conceal(false)", ["2 -", "aa", "a1 a0"])?;
    face.waits(&[2000])?;
    face.step("watch().open()", ["2 -", "aaa", "a1 a0"])?;
    face.waits(&[])?;
    face.step("load().resolve(3)", ["3 -", "aaa", "a1 a0"])?;
    face.step("watch().item()", ["3 -", "aaaa", "a1 a0"])?;
    face.quiet()
}

fn failed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = waiting(context)?;
    face.tells("watch().fail(\"no\")", ["- -", "a", "a0"], "no")?;
    face.waits(&[1000])?;
    face.tells("load().resolve(1)", ["1 -", "a", "a0"], "no")?;
    face.tells("advance(1000)", ["1 -", "a", "a0 a0"], "no")?;
    face.waits(&[])?;
    face.tells("watch().fail(\"still\")", ["1 -", "a", "a0 a0"], "still")?;
    face.waits(&[2000])?;
    face.tells("advance(2000)", ["1 -", "a", "a0 a0 a0"], "still")?;
    face.tells("watch().open()", ["1 -", "aa", "a0 a0 a0"], "-")?;
    face.quiet()?;

    let mut face = living(context)?;
    face.tells(
        "throwing(\"broken\"); set({ mounted: true, watched: true, source: { watchFirst: true } }); throwing(\"\")",
        ["- -", "a", "a0"],
        "Error: broken",
    )?;
    face.waits(&[1000])?;
    face.tells("load().resolve(1)", ["1 -", "a", "a0"], "Error: broken")?;
    face.quiet()
}

fn bounded(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = waiting(context)?;
    face.step("advance(1999)", ["- -", "", "a0"])?;
    face.step("advance(1)", ["- -", "a", "a0"])?;
    face.waits(&[])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.step("watch().open()", ["1 -", "aa", "a0"])?;
    face.quiet()?;

    let mut face = waiting(context)?;
    face.step("advance(2000)", ["- -", "a", "a0"])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.tells("watch().fail(\"no\")", ["1 -", "a", "a0"], "no")?;
    face.waits(&[1000])?;
    face.quiet()
}

fn asked(context: &mut Context<'_>) -> Result<(), String> {
    for (act, loads, reason) in [
        ("watch().open()", "aa", "-"),
        ("watch().fail(\"no\")", "a", "no"),
    ] {
        let mut face = waiting(context)?;
        face.step("reload()", ["- -", "a", "a0"])?;
        face.waits(&[])?;
        face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
        face.step("advance(2000)", ["1 -", "a", "a0"])?;
        face.tells(act, ["1 -", loads, "a0"], reason)?;
        face.quiet()?;
    }
    Ok(())
}

fn eager(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step(
        "set({ mounted: true, watched: true, eager: true, source: { watchFirst: true } })",
        ["- -", "", "a0"],
    )?;
    face.waits(&[2000])?;
    face.step("watch().open()", ["- -", "a", "a0"])?;
    face.waits(&[])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.step("set({ id: \"b\" })", ["- -", "a", "a1 b0"])?;
    face.waits(&[2000])?;
    face.step("watch().open()", ["- -", "ab", "a1 b0"])?;
    face.waits(&[])?;
    face.step("load().resolve(2)", ["2 -", "ab", "a1 b0"])?;
    face.quiet()
}

fn dropped(context: &mut Context<'_>) -> Result<(), String> {
    for (leave, text, back) in [
        ("conceal(true)", "- -", "conceal(false)"),
        (
            "set({ mode: \"hidden\" })",
            "none",
            "set({ mode: \"visible\" })",
        ),
        ("set({ mounted: false })", "none", "set({ mounted: true })"),
    ] {
        let mut face = waiting(context)?;
        face.step(&format!("advance(1500); {leave}"), [text, "", "a0"])?;
        face.waits(&[])
            .map_err(|error| format!("after {leave}: {error}"))?;
        face.step("advance(2000); watch().open()", [text, "", "a1"])?;
        face.step(back, ["- -", "", "a1 a0"])?;
        face.waits(&[2000])?;
        face.step("watch().open()", ["- -", "a", "a1 a0"])?;
        face.waits(&[])?;
        face.quiet()?;
    }
    let mut face = waiting(context)?;
    face.step("advance(1500); set({ id: \"b\" })", ["- -", "", "a0 b0"])?;
    face.waits(&[2000])?;
    face.tells("watch(0).fail(\"late\")", ["- -", "", "a0 b0"], "-")?;
    face.waits(&[2000])?;
    face.step("watch().open()", ["- -", "b", "a0 b0"])?;
    face.waits(&[])?;
    face.quiet()
}

fn concealed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step(
        "conceal(true); set({ mounted: true, watched: true, source: { watchFirst: true } })",
        ["- -", "", ""],
    )?;
    face.waits(&[])?;
    face.step("conceal(false)", ["- -", "", "a0"])?;
    face.waits(&[2000])?;
    face.step("watch().open()", ["- -", "a", "a0"])?;
    face.quiet()
}

fn suspended(context: &mut Context<'_>) -> Result<(), String> {
    for (act, reason) in [
        ("watch().open()", "-"),
        ("watch().fail(\"no\")", "no"),
        ("advance(2000)", "-"),
    ] {
        let mut face = waiting(context)?;
        face.step(
            "set({ until: new Promise(() => {}) })",
            ["waiting", "", "a0"],
        )?;
        face.step(act, ["waiting", "", "a0"])?;
        face.tells("set({ until: undefined })", ["- -", "a", "a0"], reason)?;
        face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
        face.quiet()?;
    }
    Ok(())
}

fn reentered(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = waiting(context)?;
    face.step(
        "acting(() => set({ mounted: false })); watch().fail(\"no\")",
        ["none", "a", "a0"],
    )?;
    face.waits(&[])?;
    face.quiet()?;

    let mut face = waiting(context)?;
    face.step("watch().open()", ["- -", "a", "a0"])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.step(
        "acting(() => { conceal(true); conceal(false); }); watch().end()",
        ["1 -", "a", "a1 a0"],
    )?;
    face.waits(&[2000])?;
    face.quiet()
}

fn alone(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step(
        "set({ mounted: true, source: { watchFirst: true } })",
        ["- -", "a", ""],
    )?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("conceal(true); conceal(false)", ["1 -", "aa", ""])?;
    face.waits(&[])?;
    face.quiet()
}

fn streamed(context: &mut Context<'_>) -> Result<(), String> {
    let mounted = |status: u32| {
        format!(
            "globalThis.answer = {status}; set({{ mounted: true, source: {{ watchFirst: true, watch: async () => events({{ ...(globalThis.fed = feed()).stream, status: answer }}) }} }})"
        )
    };
    let refused = "Error: The stream was answered with status 429.";
    let mut face = living(context)?;
    face.tells(&mounted(429), ["- -", "a", ""], refused)?;
    face.waits(&[1000])?;
    face.tells("load().resolve(1)", ["1 -", "a", ""], refused)?;
    face.tells("answer = 200; advance(1000)", ["1 -", "aa", ""], "-")?;
    face.quiet()?;

    let mut face = living(context)?;
    face.tells(&mounted(200), ["- -", "a", ""], "-")?;
    face.holds("fed.closed", &json!(0))?;
    face.waits(&[])?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("fed.give(\": still here\\n\\n\")", ["1 -", "a", ""])?;
    face.step("fed.give(\"data: a\\n\\n\")", ["1 -", "aa", ""])?;
    face.quiet()
}

fn kept(context: &mut Context<'_>) -> Result<(), String> {
    for (first, change) in [
        (false, "delete own.watch"),
        (false, "own.watch = () => Promise.reject(\"other\")"),
        (true, "delete own.watch"),
        (true, "own.watch = () => Promise.reject(\"other\")"),
        (true, "own.watchFirst = false"),
    ] {
        let [mounted, opened, shown, reopened] = if first {
            ["- -", "1 -", "1 -", "2 -"]
        } else {
            ["1 -", "2 -", "3 -", "4 -"]
        };
        let wait: &[u32] = if first { &[2000] } else { &[] };
        let mut face = living(context)?;
        face.step(
            &format!(
                "globalThis.count = 0; set({{ mounted: true, watched: true, source: {{ watchFirst: {first}, async load() {{ globalThis.own = this; count += 1; return count; }} }} }})"
            ),
            [mounted, "", "a0"],
        )?;
        face.step("watch().open()", [opened, "", "a0"])?;
        face.step(
            &format!("set({{ mode: \"hidden\" }}); {change}"),
            ["none", "", "a1"],
        )?;
        face.tells("set({ mode: \"visible\" })", [shown, "", "a1 a0"], "-")
            .and_then(|()| face.waits(wait))
            .map_err(|error| format!("with watchFirst {first}, after {change}: {error}"))?;
        face.step("watch().open()", [reopened, "", "a1 a0"])?;
        face.waits(&[])?;
        face.quiet()?;
    }
    Ok(())
}
