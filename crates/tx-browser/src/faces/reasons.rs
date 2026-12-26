use serde_json::json;

use super::{
    Context, Face,
    live::{following, living, open},
    scenarios::Scenario,
};

const ENDED: &str = "Error: The watch ended.";
const SAID: &str = "cause instanceof Error && cause.message === \"The watch ended.\"";
const SAME: &str = "cause === given";

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "useLive says why its watch is off while loads still succeed, through each try and until one opens",
        lasting,
    ),
    (
        "useLive gives a reason for a watch that ends, breaks, throws or fails with nothing",
        named,
    ),
    (
        "useLive keeps the reason of a failed watch while the page is hidden and until one opens after it",
        hidden,
    ),
    (
        "useLive gives no reason for an open watch it closes itself, and does not try that one again",
        dismissed,
    ),
    (
        "useLive has no reason with other deps, and takes none from a watch of earlier ones",
        changed,
    ),
    (
        "useLive shows a reason, or that it is gone, that came while a Suspense hid its component, with no load more or less",
        suspended,
    ),
    (
        "useLive keeps the reason of a failed watch while an Activity hides its component",
        rested,
    ),
    (
        "useLive keeps the failures of a load and of a watch apart, whichever comes while the other is under way",
        independent,
    ),
    (
        "useLive draws its component no more often for a watch that opens when none had failed",
        undrawn,
    ),
];

impl Face<'_> {
    fn tells(&mut self, act: &str, wanted: [&str; 3], reason: &str) -> Result<(), String> {
        self.step(act, wanted)?;
        self.holds("reason()", &json!(reason))
            .map_err(|error| format!("after {act}: {error}"))
    }
}

fn lasting(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = following(context)?;
    face.tells("", ["1 -", "a", "a0"], "-")?;
    face.tells("watch().fail(\"no\")", ["1 -", "a", "a0"], "no")?;
    face.tells("reload()", ["1 -", "aa", "a0"], "no")?;
    face.tells("load().resolve(2)", ["2 -", "aa", "a0"], "no")?;
    face.tells("advance(1000)", ["2 -", "aa", "a0 a0"], "no")?;
    face.tells("watch().fail(\"still\")", ["2 -", "aa", "a0 a0"], "still")?;
    face.tells("advance(2000)", ["2 -", "aa", "a0 a0 a0"], "still")?;
    face.tells("watch().open()", ["2 -", "aaa", "a0 a0 a0"], "-")?;
    face.tells("load().resolve(3)", ["3 -", "aaa", "a0 a0 a0"], "-")?;
    face.quiet()
}

fn named(context: &mut Context<'_>) -> Result<(), String> {
    for (act, reason, check) in [
        ("watch().end()", ENDED, SAID),
        (
            "watch().crash(globalThis.given = { toString: () => \"cut\" })",
            "cut",
            SAME,
        ),
        ("watch().crash()", ENDED, SAID),
    ] {
        let mut face = open(context)?;
        face.tells(act, ["2 -", "aa", "a1"], reason)?;
        face.holds(check, &json!(true))?;
        face.quiet()?;
    }
    let mut face = following(context)?;
    face.tells("watch().fail()", ["1 -", "a", "a0"], ENDED)?;
    face.holds(SAID, &json!(true))?;
    face.tells(
        "throwing(\"broken\"); advance(1000); throwing(\"\")",
        ["1 -", "a", "a0 a0"],
        "Error: broken",
    )?;
    face.waits(&[2000])?;
    face.tells(
        "advance(2000); watch().fail(globalThis.given = { toString: () => \"no\" })",
        ["1 -", "a", "a0 a0 a0"],
        "no",
    )?;
    face.holds(SAME, &json!(true))?;
    face.quiet()
}

fn hidden(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = following(context)?;
    face.tells("watch().fail(\"no\")", ["1 -", "a", "a0"], "no")?;
    face.tells("conceal(true)", ["1 -", "a", "a0"], "no")?;
    face.tells("conceal(false)", ["1 -", "aa", "a0 a0"], "no")?;
    face.tells("load().resolve(2)", ["2 -", "aa", "a0 a0"], "no")?;
    face.tells(
        "conceal(true); watch().fail(\"late\")",
        ["2 -", "aa", "a0 a0"],
        "no",
    )?;
    face.tells("conceal(false)", ["2 -", "aaa", "a0 a0 a0"], "no")?;
    face.tells("load().resolve(3)", ["3 -", "aaa", "a0 a0 a0"], "no")?;
    face.tells("watch().open()", ["3 -", "aaaa", "a0 a0 a0"], "-")?;
    face.tells("load().resolve(4)", ["4 -", "aaaa", "a0 a0 a0"], "-")?;
    face.tells("conceal(true)", ["4 -", "aaaa", "a0 a0 a1"], "-")?;
    face.quiet()?;

    let mut face = following(context)?;
    face.step("conceal(true); conceal(false)", ["1 -", "aa", "a0 a0"])?;
    face.tells("load().resolve(2)", ["2 -", "aa", "a0 a0"], "-")?;
    face.tells("watch().fail(\"no\")", ["2 -", "aa", "a0 a0"], "no")?;
    face.tells("watch(0).open()", ["2 -", "aa", "a1 a0"], "no")?;
    face.waits(&[1000])?;
    face.quiet()
}

fn dismissed(context: &mut Context<'_>) -> Result<(), String> {
    const TOLD: &str = "[...new Set(reasons.map(([, reason]) => reason))]";
    for (leave, left, back, returned) in [
        (
            "conceal(true)",
            ["2 -", "aa", "a1"],
            "conceal(false)",
            ["2 -", "aaa", "a1 a0"],
        ),
        (
            "set({ mode: \"hidden\" })",
            ["none", "aa", "a1"],
            "set({ mode: \"visible\" })",
            ["2 -", "aaa", "a1 a0"],
        ),
        (
            "set({ mounted: false })",
            ["none", "aa", "a1"],
            "set({ mounted: true })",
            ["- -", "aaa", "a1 a0"],
        ),
        (
            "set({ id: \"b\" })",
            ["- -", "aab", "a1 b0"],
            "set({ id: \"a\" })",
            ["- -", "aaba", "a1 b0 a0"],
        ),
    ] {
        let mut face = open(context)?;
        face.step(leave, left)?;
        face.waits(&[])
            .map_err(|error| format!("after {leave}: {error}"))?;
        face.tells(back, returned, "-")?;
        face.waits(&[])?;
        face.holds(TOLD, &json!(["-"]))?;
        face.quiet()?;
    }
    Ok(())
}

fn changed(context: &mut Context<'_>) -> Result<(), String> {
    const OTHER: &str =
        "[...new Set(reasons.filter(([id]) => id === \"b\").map(([, reason]) => reason))]";
    let blank = json!(["-"]);
    let mut face = following(context)?;
    face.tells("watch().fail(\"no\")", ["1 -", "a", "a0"], "no")?;
    face.tells("set({ id: \"b\" })", ["- -", "ab", "a0 b0"], "-")?;
    face.holds(OTHER, &blank)?;
    face.quiet()?;

    let mut face = following(context)?;
    face.tells("set({ id: \"b\" })", ["- -", "ab", "a0 b0"], "-")?;
    face.tells("watch(0).fail(\"late\")", ["- -", "ab", "a0 b0"], "-")?;
    face.close()?;

    let mut face = following(context)?;
    face.tells("set({ id: \"b\" })", ["- -", "ab", "a0 b0"], "-")?;
    face.tells("watch().fail(\"no\")", ["- -", "ab", "a0 b0"], "no")?;
    face.tells("watch(0).open()", ["- -", "ab", "a1 b0"], "no")?;
    face.close()?;

    let mut face = following(context)?;
    face.tells(
        "await move({ id: \"b\" }); watch(0).fail(\"late\"); await begun()",
        ["- -", "ab", "a0 b0"],
        "-",
    )?;
    face.holds(OTHER, &blank)?;
    face.waits(&[])?;
    face.quiet()
}

fn suspended(context: &mut Context<'_>) -> Result<(), String> {
    const HIDE: &str = "set({ until: new Promise(() => {}) })";
    const SHOW: &str = "set({ until: undefined })";
    let mut face = following(context)?;
    face.step(HIDE, ["waiting", "a", "a0"])?;
    face.step("watch().fail(\"no\")", ["waiting", "a", "a0"])?;
    face.waits(&[1000])?;
    face.tells(SHOW, ["1 -", "a", "a0"], "no")?;
    face.tells("reload()", ["1 -", "aa", "a0"], "no")?;
    face.step(HIDE, ["waiting", "aa", "a0"])?;
    face.step("advance(1000)", ["waiting", "aa", "a0 a0"])?;
    face.step("watch().open()", ["waiting", "aa", "a0 a0"])?;
    face.tells(SHOW, ["1 -", "aa", "a0 a0"], "-")?;
    face.tells("load().resolve(2)", ["2 -", "aaa", "a0 a0"], "-")?;
    face.tells("load().resolve(3)", ["3 -", "aaa", "a0 a0"], "-")?;
    face.step(HIDE, ["waiting", "aaa", "a0 a0"])?;
    face.step("watch().end()", ["waiting", "aaa", "a0 a1"])?;
    face.step("advance(2000)", ["waiting", "aaa", "a0 a1 a0"])?;
    face.step("watch().fail(\"last\")", ["waiting", "aaa", "a0 a1 a0"])?;
    face.tells(SHOW, ["3 -", "aaa", "a0 a1 a0"], "last")?;
    face.quiet()?;

    let mut face = following(context)?;
    face.step(
        "pause(new Promise((resolve) => { globalThis.arrive = resolve; }))",
        ["waiting", "a", "a0"],
    )?;
    face.step("watch().fail(\"no\")", ["waiting", "a", "a0"])?;
    face.evaluate("arrive()")?;
    face.becomes("report()", &json!(["1 -", "a", "a0"]))?;
    face.becomes("reason()", &json!("no"))?;
    face.step("", ["1 -", "a", "a0"])?;
    face.quiet()
}

fn rested(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = following(context)?;
    face.tells("watch().fail(\"no\")", ["1 -", "a", "a0"], "no")?;
    face.step("set({ mode: \"hidden\" })", ["none", "a", "a0"])?;
    face.waits(&[])?;
    face.tells("set({ mode: \"visible\" })", ["1 -", "aa", "a0 a0"], "no")?;
    face.tells("load().resolve(2)", ["2 -", "aa", "a0 a0"], "no")?;
    face.step(
        "set({ mode: \"hidden\" }); watch().fail(\"late\")",
        ["none", "aa", "a0 a0"],
    )?;
    face.tells(
        "set({ mode: \"visible\" })",
        ["2 -", "aaa", "a0 a0 a0"],
        "no",
    )?;
    face.tells("load().resolve(3)", ["3 -", "aaa", "a0 a0 a0"], "no")?;
    face.tells("watch().open()", ["3 -", "aaaa", "a0 a0 a0"], "-")?;
    face.quiet()
}

fn independent(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = following(context)?;
    face.tells("reload(); watch().fail(\"no\")", ["1 -", "aa", "a0"], "no")?;
    face.tells("load().reject(\"lost\")", ["1 lost", "aa", "a0"], "no")?;
    face.tells("reload()", ["1 lost", "aaa", "a0"], "no")?;
    face.tells(
        "advance(1000); watch().open()",
        ["1 lost", "aaa", "a0 a0"],
        "-",
    )?;
    face.tells("load().resolve(2)", ["2 -", "aaaa", "a0 a0"], "-")?;
    face.tells("load().reject(\"gone\")", ["2 gone", "aaaa", "a0 a0"], "-")?;
    face.tells("watch().end()", ["2 gone", "aaaa", "a0 a1"], ENDED)?;
    face.quiet()
}

fn undrawn(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true, watched: true })", ["- -", "a", "a0"])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    face.evaluate("globalThis.drawn = renders.length")?;
    face.step("watch().open()", ["1 -", "aa", "a0"])?;
    face.holds("renders.length - drawn", &json!(0))?;
    face.quiet()
}
