use std::path::{Path, PathBuf};

use serde_json::json;

use super::{
    Context, Face,
    fixtures::{CLOCK, CONCEALABLE},
    origin::Origin,
    scenarios::Scenario,
};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "useLive with load alone loads when mounted, asked, shown again and given other deps",
        alone,
    ),
    (
        "useLive loads when its watch has opened, for each item, and after a page was hidden and shown again",
        watched,
    ),
    (
        "useLive runs one load at a time and one more after it, however much was asked meanwhile",
        gathered,
    ),
    (
        "useLive keeps its value when a load fails or throws, says why, and forgets the error at the next success",
        failed,
    ),
    (
        "useLive starts again with other deps, whether a load runs, a watch is open or one is opening, and drops what came before",
        changed,
    ),
    (
        "useLive tries a watch that ends, fails, breaks or throws again after a wait that doubles to 30 seconds and starts over",
        retried,
    ),
    (
        "useLive closes its watch at once, or as soon as it has opened, when the page is hidden or the component goes",
        dropped,
    ),
    (
        "useLive gives no reason for a watch that it closed itself and does not try it again, when closing it ends its stream",
        dismissed,
    ),
    (
        "useLive gives up a pending try when the page is hidden, the component goes or the deps change",
        cancelled,
    ),
    (
        "useLive stops while an Activity hides its component, and starts again with one load at a time",
        rested,
    ),
    (
        "useLive takes a reload from a layout effect, when mounted and when the deps change, as part of the load that follows",
        eager,
    ),
    (
        "useLive loads nothing more for earlier deps once other ones are on the page",
        moved,
    ),
    (
        "useLive starts again when a dep is added or removed",
        counted,
    ),
    (
        "useLive catches up with what it missed while a Suspense hid its component, and loads nothing when it missed nothing",
        suspended,
    ),
    (
        "useLive leaves no watch open when a load removes its component as the page is shown again",
        removed,
    ),
    (
        "useLive tries no watch again when closing it removes its component",
        ended,
    ),
    (
        "useLive closes the connection of a silent tx.fetch stream",
        silent,
    ),
];

const FACE: &str = r#"import { Activity, startTransition, Suspense, use, useEffect, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";
import { events, useLive } from "tx:web";
type Given = { id: string; mounted: boolean; watched: boolean; source?: object; mode?: "hidden" | "visible"; eager?: boolean; deps?: unknown[]; until?: Promise<void> };
let landed = Promise.withResolvers<void>();
let begun = Promise.withResolvers<void>();
const loads: (PromiseWithResolvers<unknown> & { id: string })[] = [];
const watches: ReturnType<typeof stub>[] = [];
const renders: unknown[][] = [];
const reasons: [string, string][] = [];
let thrown: Error | undefined;
let act = () => {};
let ending = false;
const throwing = () => {
  if (thrown) {
    throw thrown;
  }
};
const loading = (id: string) => () => {
  loads.push({ id, ...Promise.withResolvers() });
  act();
  throwing();
  return loads.at(-1)?.promise;
};
const stub = (id: string) => {
  const { promise, resolve, reject: fail } = Promise.withResolvers<unknown>();
  const made = { id, closed: 0, promise, fail, end: () => {}, item: () => {}, crash: (_: unknown) => {}, open: () => {} };
  const body = new ReadableStream({ start: (controller) => {
    made.end = () => controller.close();
    made.item = () => controller.enqueue(0);
    made.crash = (error) => controller.error(error);
  } });
  const close = () => {
    made.closed += 1;
    if (ending) {
      made.end();
    }
    act();
  };
  made.open = () => resolve({ body, close });
  return made;
};
const watching = (id: string) => () => {
  watches.push(stub(id));
  throwing();
  return watches.at(-1)?.promise;
};
const feed = () => {
  let give = (_: string) => {};
  const made = { closed: 0, give: (text: string) => give(text), end: () => {}, fail: (_: unknown) => {} };
  const body = new ReadableStream({ start: (controller) => {
    give = (text) => controller.enqueue({ text });
    made.end = () => controller.close();
    made.fail = (error) => controller.error(error);
  } });
  const stream = { status: 200, headers: {}, body, close: () => { made.closed += 1; } };
  return Object.assign(made, { stream: stream as never as FetchStream });
};
const read = async (texts: string[], wanted?: Parameters<typeof events>[1]) => {
  const { give, end, stream } = feed();
  texts.forEach(give);
  end();
  const found: string[][] = [];
  for await (const event of events(stream, wanted).body) {
    found.push([event.type, event.data, String(Object.isFrozen(event))]);
  }
  return found;
};
const Probe = ({ id, watched, source, eager, deps = [id] }: Given) => {
  const own = { load: loading(id), ...(watched && { watch: watching(id) }), ...source };
  const { value = "-", error = "-", watchError = "-", reload } = useLive(own as never, deps);
  renders.push([id, value, String(error)]);
  reasons.push([id, String(watchError)]);
  Object.assign(globalThis, { reload, cause: watchError });
  useLayoutEffect(() => {
    if (eager) {
      reload();
    }
  }, [id, eager, reload]);
  useLayoutEffect(() => landed.resolve(), [id]);
  useEffect(() => begun.resolve(), [id]);
  return <>{String(value)} {String(error)}<i title={String(watchError)} /></>;
};
const Wait = ({ until }: Pick<Given, "until">) => {
  const [own, pause] = useState<Given["until"]>();
  Object.assign(globalThis, { pause: (next: Given["until"]) => flushSync(() => pause(next)) });
  const waited = until ?? own;
  if (waited) {
    use(waited);
  }
  return null;
};
const Left = ({ eager }: Pick<Given, "eager">) => {
  useLayoutEffect(() => {
    if (eager) {
      (globalThis as never as { reload: () => void }).reload();
    }
  });
  return "none";
};
export default () => {
  const [given, set] = useState<Given>({ id: "a", mounted: false, watched: false });
  Object.assign(globalThis, {
    set: (next: Partial<Given>) => flushSync(() => set({ ...given, ...next })),
    move: (next: Partial<Given>) => {
      [landed, begun] = [Promise.withResolvers(), Promise.withResolvers()];
      startTransition(() => set({ ...given, ...next }));
      return landed.promise;
    },
  });
  return given.mounted ? <><Activity mode={given.mode ?? "visible"}><Suspense fallback="waiting"><Probe {...given} /><Wait {...given} /></Suspense></Activity>{given.mode === "hidden" && <Left {...given} />}</> : <Left {...given} />;
};
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));
Object.assign(globalThis, {
  at: ORIGIN,
  load: (index = -1) => loads.at(index),
  watch: (index = -1) => watches.at(index),
  begun: () => begun.promise,
  renders,
  reasons,
  events,
  feed,
  read,
  reason: () => document.querySelector<HTMLElement>("i")?.title,
  ending: () => { ending = true; },
  acting: (next: () => void) => { act = next; },
  throwing: (message: string) => (thrown = message === "" ? undefined : new Error(message)),
  report: async () => {
    await settled();
    return [document.getElementById("tx-root")?.textContent, loads.map(({ id }) => id).join(""),
      watches.map(({ id, closed }) => `${id}${closed}`).join(" ")];
  },
});
"#;

pub fn write_living(root: &Path, origin: &Origin) -> Result<PathBuf, String> {
    let living = root.join("living");
    let at = json!(origin.address());
    let declared = json!({ "plugins": [
        { "name": "living", "web": "living.tsx", "capabilities": { "fetch": [at] } },
    ] });
    write(
        &living.join(".tx/config.json"),
        declared.to_string().as_bytes(),
    )?;
    let face = FACE.replace("ORIGIN", &at.to_string());
    write(&living.join("living.tsx"), face.as_bytes())?;
    Ok(living)
}

impl Face<'_> {
    pub fn step(&mut self, act: &str, wanted: [&str; 3]) -> Result<(), String> {
        self.holds(
            &format!("(async () => {{ {act}; return report(); }})()"),
            &json!(wanted),
        )
        .map_err(|error| format!("after {act}: {error}"))
    }

    pub fn waits(&mut self, wanted: &[u32]) -> Result<(), String> {
        self.holds("waits()", &json!(wanted))
    }
}

pub fn living<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = context.prepared("/living", &[CONCEALABLE, CLOCK])?;
    face.shows("none")?;
    Ok(face)
}

pub fn following<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true, watched: true })", ["- -", "a", "a0"])?;
    face.step("load().resolve(1)", ["1 -", "a", "a0"])?;
    Ok(face)
}

pub fn open<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let mut face = following(context)?;
    face.step("watch().open()", ["1 -", "aa", "a0"])?;
    face.step("load().resolve(2)", ["2 -", "aa", "a0"])?;
    Ok(face)
}

fn alone(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true })", ["- -", "a", ""])?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("reload()", ["1 -", "aa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aa", ""])?;
    face.step("conceal(true)", ["2 -", "aa", ""])?;
    face.step("reload()", ["2 -", "aaa", ""])?;
    face.step("load().resolve(3)", ["3 -", "aaa", ""])?;
    face.step("conceal(false)", ["3 -", "aaaa", ""])?;
    face.step("load().resolve(4)", ["4 -", "aaaa", ""])?;
    face.step(
        "globalThis.kept = reload; set({ id: \"b\", mounted: true })",
        ["- -", "aaaab", ""],
    )?;
    face.step("load().resolve(5)", ["5 -", "aaaab", ""])?;
    face.step("kept()", ["5 -", "aaaabb", ""])?;
    face.step("load().resolve(6)", ["6 -", "aaaabb", ""])?;
    face.step("set({ mounted: false })", ["none", "aaaabb", ""])?;
    face.step(
        "kept(); conceal(true); conceal(false)",
        ["none", "aaaabb", ""],
    )?;
    face.waits(&[])?;
    face.quiet()
}

fn watched(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = open(context)?;
    face.step("watch().item()", ["2 -", "aaa", "a0"])?;
    face.step("load().resolve(3)", ["3 -", "aaa", "a0"])?;
    face.step("watch().item()", ["3 -", "aaaa", "a0"])?;
    face.step("load().resolve(4)", ["4 -", "aaaa", "a0"])?;
    face.step("conceal(true)", ["4 -", "aaaa", "a1"])?;
    face.step("watch().item()", ["4 -", "aaaa", "a1"])?;
    face.step("conceal(false)", ["4 -", "aaaaa", "a1 a0"])?;
    face.step("load().resolve(5)", ["5 -", "aaaaa", "a1 a0"])?;
    face.step("watch().open()", ["5 -", "aaaaaa", "a1 a0"])?;
    face.step("load().resolve(6)", ["6 -", "aaaaaa", "a1 a0"])?;
    face.step("watch().item()", ["6 -", "aaaaaaa", "a1 a0"])?;
    face.step("load().resolve(7)", ["7 -", "aaaaaaa", "a1 a0"])?;
    face.waits(&[])?;
    face.quiet()
}

fn gathered(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step(
        "set({ mounted: true, watched: true }); watch().open(); reload()",
        ["- -", "a", "a0"],
    )?;
    face.step(
        "watch().item(); watch().item(); reload(); conceal(true); conceal(false)",
        ["- -", "a", "a1 a0"],
    )?;
    face.step("load().resolve(1)", ["1 -", "aa", "a1 a0"])?;
    face.step("load().resolve(2)", ["2 -", "aa", "a1 a0"])?;
    face.step("reload()", ["2 -", "aaa", "a1 a0"])?;
    face.quiet()
}

fn failed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true })", ["- -", "a", ""])?;
    face.step("load().reject(\"lost\")", ["- lost", "a", ""])?;
    face.step("reload()", ["- lost", "aa", ""])?;
    face.step("load().resolve(1)", ["1 -", "aa", ""])?;
    face.step("reload(); load().reject(\"gone\")", ["1 gone", "aaa", ""])?;
    face.step(
        "throwing(\"broken\"); reload()",
        ["1 Error: broken", "aaaa", ""],
    )?;
    face.step("throwing(\"\"); reload()", ["1 Error: broken", "aaaaa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aaaaa", ""])?;
    face.quiet()
}

fn changed(context: &mut Context<'_>) -> Result<(), String> {
    const FIRST: &str = "renders.find(([id]) => id === \"b\")";
    let blank = json!(["b", "-", "-"]);
    let mut face = open(context)?;
    face.step("reload(); load().reject(\"lost\")", ["2 lost", "aaa", "a0"])?;
    face.step("reload()", ["2 lost", "aaaa", "a0"])?;
    let other = "set({ id: \"b\", mounted: true, watched: true })";
    face.step(other, ["- -", "aaaab", "a1 b0"])?;
    face.holds(FIRST, &blank)?;
    face.step(
        "load(-2).resolve(\"late\"); watch(-2).item()",
        ["- -", "aaaab", "a1 b0"],
    )?;
    face.step("load().resolve(1)", ["1 -", "aaaab", "a1 b0"])?;
    face.close()?;

    let mut face = following(context)?;
    face.step(other, ["- -", "ab", "a0 b0"])?;
    face.holds(FIRST, &blank)?;
    face.step("load().resolve(1)", ["1 -", "ab", "a0 b0"])?;
    face.step("watch(-2).open()", ["1 -", "ab", "a1 b0"])?;
    face.step("watch().open()", ["1 -", "abb", "a1 b0"])?;
    face.step("load().resolve(2)", ["2 -", "abb", "a1 b0"])?;
    face.waits(&[])?;
    face.quiet()
}

fn retried(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = following(context)?;
    let mut watches = String::from("a0");
    for (index, wait) in [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000]
        .into_iter()
        .enumerate()
    {
        let next = match index {
            0 => "watch().fail(\"no\")",
            _ => "watch().fail(new Error())",
        };
        face.step(next, ["1 -", "a", &watches])?;
        face.waits(&[wait])?;
        face.step(&format!("advance({})", wait - 1), ["1 -", "a", &watches])?;
        watches.push_str(" a0");
        face.step("advance(1)", ["1 -", "a", &watches])?;
        face.waits(&[])?;
    }
    face.step("watch().open()", ["1 -", "aa", &watches])?;
    face.step("load().resolve(2)", ["2 -", "aa", &watches])?;
    watches.replace_range(watches.len() - 1.., "1");
    face.step("advance(29000); watch().end()", ["2 -", "aa", &watches])?;
    face.waits(&[30_000])?;
    watches.push_str(" a0");
    face.step("advance(30000)", ["2 -", "aa", &watches])?;
    face.step("watch().open()", ["2 -", "aaa", &watches])?;
    face.step("load().resolve(3)", ["3 -", "aaa", &watches])?;
    watches.replace_range(watches.len() - 1.., "1");
    face.step(
        "advance(30000); watch().crash(\"cut\")",
        ["3 -", "aaa", &watches],
    )?;
    face.waits(&[1000])?;
    watches.push_str(" a0");
    face.step(
        "throwing(\"broken\"); advance(1000); throwing(\"\")",
        ["3 -", "aaa", &watches],
    )?;
    face.waits(&[2000])?;
    face.quiet()
}

fn dropped(context: &mut Context<'_>) -> Result<(), String> {
    for (leave, text) in [
        ("conceal(true)", "2 -"),
        ("set({ mounted: false })", "none"),
    ] {
        let mut face = open(context)?;
        face.step(leave, [text, "aa", "a1"])?;
        face.step("watch().item()", [text, "aa", "a1"])?;
        face.waits(&[])?;
        face.quiet()?;
        let text = text.replace('2', "1");
        let mut face = following(context)?;
        face.step(leave, [&text, "a", "a0"])?;
        face.step("watch().open()", [&text, "a", "a1"])?;
        face.waits(&[])?;
        face.quiet()?;
    }
    let mut face = living(context)?;
    face.step("conceal(true)", ["none", "", ""])?;
    face.step("set({ mounted: true, watched: true })", ["- -", "a", ""])?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("conceal(false)", ["1 -", "aa", "a0"])?;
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
        face.evaluate("ending()")?;
        face.step(leave, left)?;
        face.waits(&[])
            .map_err(|error| format!("after {leave}: {error}"))?;
        face.step(back, returned)?;
        face.waits(&[])?;
        face.holds(TOLD, &json!(["-"]))?;
        face.quiet()?;
    }
    Ok(())
}

fn cancelled(context: &mut Context<'_>) -> Result<(), String> {
    for (leave, after) in [
        ("conceal(true)", ["1 -", "a", "a0"]),
        ("set({ mounted: false })", ["none", "a", "a0"]),
        (
            "set({ id: \"b\", mounted: true, watched: true })",
            ["- -", "ab", "a0 b0"],
        ),
    ] {
        let mut face = following(context)?;
        face.step("watch().fail()", ["1 -", "a", "a0"])?;
        face.waits(&[1000])?;
        face.step(leave, after)?;
        face.waits(&[])?;
        face.step("advance(30000)", after)?;
        face.quiet()?;
    }
    let mut face = following(context)?;
    face.step("watch().fail()", ["1 -", "a", "a0"])?;
    face.step("conceal(true); conceal(false)", ["1 -", "aa", "a0 a0"])?;
    face.waits(&[])?;
    face.quiet()
}

fn rested(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = open(context)?;
    let shown = |mode: &str| format!("set({{ mounted: true, watched: true, mode: \"{mode}\" }})");
    face.step("reload()", ["2 -", "aaa", "a0"])?;
    face.step(&shown("hidden"), ["none", "aaa", "a1"])?;
    face.step(&shown("visible"), ["2 -", "aaa", "a1 a0"])?;
    face.step("load().resolve(3)", ["3 -", "aaaa", "a1 a0"])?;
    face.step("load().resolve(4)", ["4 -", "aaaa", "a1 a0"])?;
    face.step("reload()", ["4 -", "aaaaa", "a1 a0"])?;
    face.step(&shown("hidden"), ["none", "aaaaa", "a1 a0"])?;
    face.step("load().resolve(\"late\")", ["none", "aaaaa", "a1 a0"])?;
    face.step(&shown("visible"), ["4 -", "aaaaaa", "a1 a0 a0"])?;
    face.step("load().resolve(5)", ["5 -", "aaaaaa", "a1 a0 a0"])?;
    face.quiet()
}

fn eager(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true, eager: true })", ["- -", "a", ""])?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step(
        "set({ id: \"b\", mounted: true, eager: true })",
        ["- -", "ab", ""],
    )?;
    face.step("load().resolve(2)", ["2 -", "ab", ""])?;
    face.step("reload()", ["2 -", "abb", ""])?;
    face.step("load().resolve(3)", ["3 -", "abb", ""])?;
    face.step("set({ mode: \"hidden\" })", ["none", "abb", ""])?;
    face.step("set({ mode: \"visible\" })", ["3 -", "abbb", ""])?;
    face.step("load().resolve(4)", ["4 -", "abbb", ""])?;
    face.step("set({ mounted: false })", ["none", "abbb", ""])?;
    face.quiet()
}

fn moved(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true }); reload()", ["- -", "a", ""])?;
    face.step(
        "await move({ id: \"b\" }); load().resolve(\"late\"); reload(); await begun()",
        ["- -", "ab", ""],
    )?;
    face.step("load().resolve(1)", ["1 -", "ab", ""])?;
    face.step("reload()", ["1 -", "abb", ""])?;
    face.quiet()
}

fn counted(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.step("set({ mounted: true, deps: [] })", ["- -", "a", ""])?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("set({ deps: [\"room\"] })", ["- -", "aa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aa", ""])?;
    face.step("set({ deps: [\"room\"] })", ["2 -", "aa", ""])?;
    face.step("set({ deps: [] })", ["- -", "aaa", ""])?;
    face.step("load().resolve(3)", ["3 -", "aaa", ""])?;
    face.quiet()
}

fn suspended(context: &mut Context<'_>) -> Result<(), String> {
    const HIDE: &str = "set({ until: new Promise(() => {}) })";
    const SHOW: &str = "set({ until: undefined })";
    let mut face = open(context)?;
    face.step("reload()", ["2 -", "aaa", "a0"])?;
    face.step(HIDE, ["waiting", "aaa", "a0"])?;
    face.step("load().resolve(3)", ["waiting", "aaa", "a0"])?;
    face.step("watch().item()", ["waiting", "aaa", "a0"])?;
    face.step(SHOW, ["2 -", "aaaa", "a0"])?;
    face.step("load().resolve(4)", ["4 -", "aaaa", "a0"])?;
    face.step(HIDE, ["waiting", "aaaa", "a0"])?;
    face.step(SHOW, ["4 -", "aaaa", "a0"])?;
    face.quiet()
}

fn removed(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = open(context)?;
    face.step("conceal(true)", ["2 -", "aa", "a1"])?;
    face.step(
        "acting(() => set({ mounted: false })); conceal(false)",
        ["none", "aaa", "a1 a0"],
    )?;
    face.step("watch().open()", ["none", "aaa", "a1 a1"])?;
    face.waits(&[])?;
    face.quiet()
}

fn ended(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = open(context)?;
    face.step(
        "acting(() => set({ mounted: false })); watch().end()",
        ["none", "aa", "a1"],
    )?;
    face.waits(&[])?;
    face.quiet()
}

fn silent(context: &mut Context<'_>) -> Result<(), String> {
    released(context, "/silent/live", "tx.fetch")
}

pub fn released(context: &mut Context<'_>, path: &str, watch: &str) -> Result<(), String> {
    let origin = context.web.open.clone();
    for (name, leave) in [
        ("concealed", "conceal(true)"),
        ("unmounted", "set({ mounted: false })"),
        ("changed", "set({ id: \"b\", mounted: true })"),
    ] {
        let target = format!("{path}/{name}");
        let mut face = living(context)?;
        face.evaluate(&format!(
            "set({{ mounted: true, source: {{ load: () => Promise.resolve(globalThis.count = (globalThis.count ?? 0) + 1), watch: () => ({watch})({{ url: `${{at}}{target}`, stream: true }}) }} }})"
        ))?;
        face.until("globalThis.count", |count| {
            count.as_u64().is_some_and(|count| count > 1)
        })?;
        face.evaluate(leave)?;
        origin.closed(&target)?;
        face.quiet()?;
    }
    Ok(())
}
