use std::{
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

use serde_json::{Value, json};

use super::{Context, Face, PATIENCE, STEP, command, origin::Origin, scenarios::Scenario};
use crate::fixtures::write;

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "tx.fetch and tx.storage do in a face what they do in a command, refusals and their words included",
        shared,
    ),
    (
        "a streamed response resolves before its body, gives each piece as it arrives and splits no character",
        paced,
    ),
    (
        "close, return and leaving the loop close the connection to the origin and finish every step",
        closed,
    ),
    (
        "a response that breaks off rejects one step, or the whole, and leaves nothing unhandled",
        cut,
    ),
    (
        "a face that fails while it loads or is drawn has its requests closed and gets no new one, until it is drawn again",
        failed,
    ),
    (
        "closing a stream or leaving its loop after the body has ended discards what was not taken",
        ended,
    ),
    (
        "a stream the face lets go of is collected once its body ended, failed or waits to be read, and its connection is closed; none keeps what was sent",
        forgotten,
    ),
    (
        "a stream reads ahead no further than its bounds and cuts a long read between characters",
        held,
    ),
    (
        "a request over the bounds is refused before it is sent",
        bounded,
    ),
    (
        "a provider's origins are open to a face that declares none, and its storage is not",
        borrowed,
    ),
    (
        "a credential reaches the origin and no part of the page",
        credential,
    ),
];

const CASES: &str = r#"import { at } from "./at.ts";
type Case = () => unknown;
const shown = (value: unknown): string =>
  JSON.stringify(value, (_, item: unknown) => Object.is(item, -0) ? "-0" : item === undefined ? "undefined" : item) ?? "undefined";
const outcome = async (call: Case): Promise<string> => {
  let made: unknown;
  try {
    made = call();
  } catch (error) {
    return `threw ${error}`;
  }
  return Promise.resolve(made).then(shown, (error) => `rejected ${error}`);
};
const summed = (bytes: Uint8Array) => [bytes.length, bytes.reduce((sum, byte) => (sum * 31 + byte) % 65521, 7)];
const given = (headers: FetchResponse["headers"]) =>
  Object.fromEntries(Object.entries(headers).filter(([name]) => name !== "set-cookie"));
const whole = async (request: FetchRequest) => {
  const answer = await tx.fetch({ ...request, stream: false });
  const { status, headers, bytes, text } = answer;
  return [status, given(headers), bytes instanceof Uint8Array, summed(bytes), text.length, text.slice(0, 300), Object.keys(answer), Object.isFrozen(answer), Object.isFrozen(headers)];
};
const streamed = async (request: FetchRequest) => {
  const answer = await tx.fetch({ ...request, stream: true });
  const pieces: FetchChunk[] = [];
  for await (const piece of answer.body) {
    pieces.push(piece);
  }
  const good = pieces.every(({ bytes }) => bytes.length > 0 && bytes.length <= 65536);
  const bytes = Uint8Array.from(pieces.flatMap(({ bytes }) => [...bytes]));
  const joined = pieces.map(({ text }) => text).join("");
  return [answer.status, given(answer.headers), good, summed(bytes), joined.length, joined.slice(0, 300), summed(Uint8Array.from(joined, (character) => character.charCodeAt(0))),
    [answer, answer.headers, answer.body, ...pieces].every(Object.isFrozen), Object.keys(answer), answer.body[Symbol.asyncIterator]() === answer.body, await answer.body.next()];
};
const request = (given?: unknown) => tx.fetch(given as FetchRequest);
const url = `${at}/echo`;
const other = at.replace("127.0.0.1", "localhost");
const lying = (items: unknown[], iterate: () => Iterator<unknown>) => Object.assign(items, { [Symbol.iterator]: iterate });
const none = () => [][Symbol.iterator]();
const throwing = () => { throw new RangeError("iterated"); };
const long = (length: unknown) => new Proxy([at], { get: (target, name) => name === "length" ? length : Reflect.get(target, name) });
const bytes = () => Uint8Array.of(1, 2, 3);
const detached = () => {
  const view = bytes();
  view.buffer.transfer();
  return view;
};
const resizable = () => new ArrayBuffer(4, { maxByteLength: 8 });
const shrunk = (length: number) => {
  const buffer = resizable();
  const view = new Uint8Array(buffer, length, 3);
  buffer.resize(length);
  return view;
};
const tracking = () => {
  const buffer = resizable();
  const view = new Uint8Array(buffer, 1);
  buffer.resize(6);
  return view;
};
const transferred = () => new Uint8Array(bytes().buffer.transferToFixedLength(2));
const unlike = (value: object, prototype: object | null) => Object.setPrototypeOf(value, prototype) as unknown;
const traced = (throws: string, headers: object = {}) => async () => {
  const seen: string[] = [];
  const watched = (prefix: string, given: object) => new Proxy(given, { get: (target, name) => {
    seen.push(`${prefix}${String(name)}`);
    if (seen.at(-1) === throws) {
      throw new RangeError(throws);
    }
    return Reflect.get(target, name);
  } });
  const made = request(watched("", { url: 1, method: "a", headers: watched("headers.", headers), body: 1, stream: 1, origins: 1 }));
  return [await outcome(() => made), seen];
};
const fetches: Case[] = [
  ...[undefined, null, "url", {}, { url: 1, method: 1 }, { url, method: 1, headers: null }, { url, method: null },
    { url, headers: null }, { url, headers: [] }, { url, headers: { a: 1 }, stream: 1 }, { url, headers: "a" },
    { url, stream: 1, origins: 1 }, { url, stream: null }, { url, origins: 1, body: 1 }, { url, origins: null },
    { url, origins: {} }, { url, origins: [at, 1] }, { url, origins: [,] }, { url, origins: [`${at}/`] },
    { url, origins: ["http://a:0"] }, { url, origins: ["http://a:65536"] }, { url, origins: ["ftp://a"] },
    { url, body: 1 }, { url, body: null }, { url, body: {} }, { url, body: new ArrayBuffer(1) }, { url, body: [1] },
  ].map((given) => () => request(given)),
  () => request({ get url() { throw new RangeError("own"); } }),
  ...["", "url", "method", "headers", "headers.b", "body", "stream", "origins"].map((name) => traced(name, { a: "1", b: "2" })),
  traced("headers.c", { a: "1", b: 2, c: "3" }),
  traced("body", { a: 1, b: "2" }),
  ...[lying([at], none), lying([at], throwing), lying([other], none), [at, , at], Object.assign([at], { length: 2 }), long(0), long(1), long(2), long(-1), long(0.5), long("1"), long(Number.NaN)].map((origins) => () => whole({ url, origins: origins as string[] })),
  ...[Object.create(Uint8Array.prototype), unlike({ length: 3 }, Uint8Array.prototype), { [Symbol.toStringTag]: "Uint8Array", length: 1 }, unlike(Int8Array.of(1), Uint8Array.prototype), new Uint8ClampedArray(1),
    detached(), shrunk(1), shrunk(0), tracking(), transferred(), unlike(bytes(), null), unlike(bytes(), Array.prototype), new (class Own extends Uint8Array {})(2), bytes().subarray(1),
    ...[1, 9_000_000, "x"].map((length) => Object.defineProperty(bytes(), "length", { value: length })), lying(bytes() as never, none),
  ].map((body) => () => whole({ url, method: "POST", body: body as Uint8Array })),
  ...["\ud800", "a\udc00b"].flatMap((half) => [{ url, method: "POST", body: half }, { url: `${url}?${half}` }, { url: half }, { url, method: half }, { url, headers: { "x-sent": half } }, { url, headers: { [half]: "a" } }, { url, origins: [half] }, { url, body: half, stream: 1 }]).map((given) => () => request(given)),
  ...["/relative", "", "nonsense", "http://", "ftp://example.com/", "http://user@example.com/", "http://:pass@example.com/",
    "http://\"quoted\" \\ caf\u{e9}/", "data:text/plain,a", `${other}/echo`, "https://b\u{fc}cher.example/"].map((address) => () => request({ url: address })),
  () => request({ url, origins: [] }),
  () => request({ url, origins: [other] }),
  () => whole({ url, origins: [other, at.replace("http", "HTTP").toLowerCase()] }),
  () => whole({ url: `HTTP:${at.slice(5)}/echo?a b=caf\u{e9}&\u{1f600}#part` }),
  () => whole({ url: `${at}/a/../echo` }),
  () => whole({ url, method: "PUT", headers: { "X-Sent": "plain", "x-Other": "a:b" }, body: "caf\u{e9} \u{1f600}" }),
  () => whole({ url, method: "post", body: Uint8Array.of(0, 255, 128) }),
  () => whole({ url, method: "POST", body: "" }),
  () => request({ url, method: "a b" }),
  () => request({ url, headers: { "x-sent": "caf\u{e9}" } }),
  () => request({ url, headers: { "a b": "c" } }),
  () => request({ url: `${at}/dropped` }),
  ...["echo", "bytes", "large", "empty"].flatMap((path) => [whole, streamed].map((read) => () => read({ url: `${at}/${path}` }))),
];
const { storage } = tx;
const wrong = (value: unknown) => value as string;
const kept = (value: unknown) => async () => {
  const written = await storage.write("kept", value);
  const [one, two] = [await storage.read("kept"), await storage.read("kept")];
  return [written, one, two, typeof one === "object" && one !== null && one === two, Object.keys(one ?? {})];
};
const refused = (value: unknown) => () => storage.write("refused", value);
class Named { readonly a = 1; }
const cyclic: Record<string, unknown> = { list: [] };
(cyclic["list"] as unknown[]).push({ cyclic });
const twice = { a: 1 };
let reads = 0;
const listed = async (prefix?: string) => {
  const keys = await storage.list(prefix);
  return [keys, Object.isFrozen(keys)];
};
const stores: Case[] = [
  () => storage.read(wrong(1)),
  () => storage.write(wrong(undefined), () => 1),
  () => storage.remove(wrong(null)),
  () => storage.list(wrong(1)),
  () => storage.list(wrong(null)),
  () => storage.read("\ud800"),
  () => storage.write("\udc00a", 1),
  () => storage.write("\udc00a", undefined),
  () => storage.remove("a\ud800"),
  () => storage.list("\ud800"),
  ...[() => 1, Symbol("a"), 1n, undefined, Number.NaN, -Infinity, new Date(0), new Map(), new Named(), new (class {})(), Uint8Array.of(1),
    Object.create({}), Object.create(null, { constructor: { value: Named } }), { a: [{ b: undefined }] }, { a: undefined, b: { c: () => 1 } }, [1, , 2], [[Number.NaN]], cyclic,
    lying([() => 1], none), lying([1, undefined], none), long("1"), Object.assign([1], { extra: 1 }), Object.assign([], { "-1": 1 }), new (class extends Array {})(), { "a.b": [Symbol()] }, Promise.resolve(1),
  ].map(refused),
  refused({ get a() { throw new RangeError("own"); } }),
  () => storage.read("refused"),
  () => storage.remove("refused"),
  ...[null, true, "", 0, -0, 1e300, [], {}, [1, [null, "\ud800"]], { b: 1, a: { "": [] }, 1: 2 }, JSON.parse("{\"__proto__\":{\"a\":1}}"),
    Object.assign(Object.create(null), { a: 1 }), [twice, twice], "caf\u{e9} \u{1f600}", new Proxy({ a: 1 }, {}), lying([1, 2], none), lying([1, [lying([3], throwing)]], throwing), long(0), long(1), long(-1), long(Number.NaN)].map(kept),
  kept({ get a() { reads += 1; return reads; } }),
  async () => {
    const value = { a: 1 };
    const writing = storage.write("kept", value);
    value.a = 2;
    await writing;
    return storage.read("kept");
  },
  () => Promise.all([storage.write("order", 1), storage.write("order", 2), storage.read("order"), storage.remove("order"), storage.read("order")]),
  () => storage.remove("absent"),
  () => storage.remove("kept"),
  () => storage.read("kept"),
  () => Promise.all(["b", "a", "\uffff", "\u{10000}", "\u{10001}", "ab", "a\0", "caf\u{e9}", "a", ""].map((key) => storage.write(key, key))),
  () => storage.read(""),
  () => listed(),
  () => listed(undefined),
  () => listed(""),
  () => listed("a"),
  () => listed("none"),
  () => Promise.all(["b", "a", "\uffff", "\u{10000}", "\u{10001}", "ab", "a\0", "caf\u{e9}", ""].map((key) => storage.remove(key))),
  () => listed(),
];
export const report = async (): Promise<readonly string[]> => {
  const outcomes: string[] = [];
  for (const call of [...fetches, ...stores]) {
    outcomes.push(`${call} ${await outcome(call)}`);
  }
  return outcomes;
};
"#;

const COMMAND: &str = r#"import { report } from "./cases.ts";
tx.command(async ({ out }) => out(JSON.stringify(await report())));
"#;

const FAILING: &str = r#"import { useState } from "react";
import { navigate } from "tx:web";
import { at } from "./at.ts";
const whole = tx.fetch({ url: `${at}/silent/whole/PLACE` }).catch(String);
const stream = await tx.fetch({ url: `${at}/silent/stream/PLACE`, stream: true });
const part = (await stream.body.next()).value?.text;
const pending = stream.body.next();
const queued = await tx.fetch({ url: `${at}/large`, stream: true });
await queued.body.next();
Object.assign(globalThis, { at, whole, part, pending, stream, queued, navigate });
MODULE
export default ({ args }: { args: readonly string[] }) => {
  const [broken, setBroken] = useState(false);
  Object.assign(globalThis, { fail: () => setBroken(true) });
  if (broken) {
    throw new Error("broken");
  }
  return <>drawn {args.length}</>;
};
"#;

const LOADING: &str = r#"await new Promise((resolve) => Object.assign(globalThis, { fail: resolve }));
throw new Error("broken");"#;

const ASKER: &str = r#"import { report } from "./cases.ts";
Object.assign(globalThis, { report });
export default () => "asker";
"#;

const NAMED: &str = r#"import "tx:web";
export default () => "ready";
"#;

pub fn write_asking(root: &Path, [open, guarded]: [&Origin; 2]) -> Result<PathBuf, String> {
    let asking = root.join("asking");
    let fetch = json!([open.address(), guarded.address()]);
    let declared = json!({ "plugins": [
        { "name": "asker", "web": "asker.ts", "entry": "command.ts", "capabilities": { "fetch": fetch, "storage": true } },
        { "name": "drawing", "web": "drawing.tsx", "capabilities": { "fetch": fetch } },
        { "name": "loading", "web": "loading.tsx", "capabilities": { "fetch": fetch } },
        { "name": "keeper", "web": "named.ts", "capabilities": { "storage": true } },
        { "name": "borrowing", "web": "named.ts", "uses": { "lending": "^1.0.0" } },
        { "name": "lending", "web": "named.ts", "provides": { "version": "1.0.0" }, "capabilities": { "fetch": fetch, "storage": true } },
    ] });
    for (name, text) in [
        (".tx/config.json", declared.to_string().as_str()),
        (
            "at.ts",
            &format!("export const at = {};\n", json!(open.address())),
        ),
        ("cases.ts", CASES),
        ("command.ts", COMMAND),
        ("asker.ts", ASKER),
        (
            "drawing.tsx",
            &FAILING.replace("PLACE", "drawing").replace("MODULE", ""),
        ),
        (
            "loading.tsx",
            &FAILING
                .replace("PLACE", "loading")
                .replace("MODULE", LOADING),
        ),
        ("named.ts", NAMED),
    ] {
        write(&asking.join(name), text.as_bytes())?;
    }
    Ok(asking)
}

const FLOWING: &str = r#"globalThis.flow = async (pull) => {
  const { flowing } = await import("/-/shell/live/shell/stream.ts");
  const seen = { read: 0, dropped: 0 };
  const bytes = new ReadableStream({ pull: (controller) => {
    seen.read += 1;
    pull(controller, seen.read);
  } }, { highWaterMark: 0 });
  const drop = () => {
    seen.dropped += 1;
  };
  return { seen, ...flowing({ bytes, drop, unread: (cause) => new Error(cause) }) };
};"#;

fn asker<'a>(context: &'a mut Context<'_>) -> Result<Face<'a>, String> {
    let prepared = format!(
        "globalThis.at = {}; globalThis.outcome = (promise) => promise.then((value) => value, String); {FLOWING}",
        json!(context.web.open.address())
    );
    let mut face = context.prepared("/asker", &[&prepared])?;
    face.shows("asker")?;
    Ok(face)
}

fn shared(context: &mut Context<'_>) -> Result<(), String> {
    let output = command(context.executable, context.web.root.path())
        .arg("asker")
        .output()
        .map_err(|error| format!("cannot start tx asker: {error}"))?;
    let wanted: Vec<String> = serde_json::from_slice(&output.stdout).map_err(|error| {
        format!(
            "tx asker reported nothing: {error}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    let mut face = asker(context)?;
    face.is(
        "(() => { const { buffer } = new WebAssembly.Memory({ initial: 1, maximum: 1, shared: true }); const body = new Uint8Array(buffer, 0, 3); body.set([97, 98, 99]); return tx.fetch({ url: `${at}/echo`, method: \"POST\", body }).then(({ text }) => [buffer instanceof ArrayBuffer, text.split(\"\\n\").at(-1)]); })()",
        &json!([false, "abc"]),
    )?;
    let found = face.evaluate("report()")?;
    let found = found.as_array().ok_or("the face reported nothing")?;
    let apart: Vec<String> = wanted
        .iter()
        .zip(found)
        .filter(|(wanted, found)| *found != wanted.as_str())
        .map(|(wanted, found)| format!("command {wanted}\nface    {found}"))
        .collect();
    if found.len() != wanted.len() || !apart.is_empty() {
        return Err(format!(
            "{} of {} outcomes differ\n{}",
            apart.len(),
            wanted.len(),
            apart.join("\n")
        ));
    }
    face.unlogged()
}

fn paced(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = asker(context)?;
    face.evaluate("tx.fetch({ url: `${at}/paced`, stream: true }).then((answer) => { globalThis.answer = answer; }).then(() => 0)")?;
    face.evaluate("globalThis.steps = Array.from({ length: 5 }, () => answer.body.next()); steps.forEach((step, index) => step.then((given) => { (globalThis.given ??= []).push([index, given.done, given.value?.text]); })); 0")?;
    let mut wanted = Vec::new();
    for (step, text) in [Some("caf"), Some("\u{e9}"), Some(" au"), None]
        .into_iter()
        .enumerate()
    {
        face.is("globalThis.given ?? []", &json!(wanted))?;
        face.evaluate(&format!(
            "tx.fetch({{ url: `${{at}}/step/{step}` }}).then(({{ status }}) => status)"
        ))?;
        wanted.push(json!([step, text.is_none(), text]));
        if text.is_none() {
            wanted.push(json!([step + 1, true, null]));
        }
        let wanted = Value::from(wanted.clone());
        face.until("globalThis.given ?? []", |given| *given == wanted)?;
    }
    face.quiet()
}

fn closed(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = asker(context)?;
    for (name, leave) in [
        (
            "close",
            "const waiting = [body.next(), body.next(), body.next()]; const first = await waiting[0]; close(); close(); return [first.value.text, ...await Promise.all([...waiting.slice(1), body.next()])];",
        ),
        (
            "held",
            "await tx.sleep(200); close(); return [\"part\", ...await Promise.all([body.next(), body.next(), body.next()])];",
        ),
        (
            "return",
            "const { value } = await body.next(); const waiting = body.next(); return [value.text, await body.return(), await waiting, await body.next()];",
        ),
        (
            "break",
            "let text; for await (const chunk of body) { text = chunk.text; break; } return [text, await body.next(), await body.next(), await body.return()];",
        ),
        (
            "throw",
            "let text; try { for await (const chunk of body) { text = chunk.text; throw new Error(); } } catch {} return [text, await body.next(), await body.next(), await body.next()];",
        ),
    ] {
        let done = json!({ "done": true });
        face.is(
            &format!("(async () => {{ const {{ body, close }} = await tx.fetch({{ url: `${{at}}/silent/{name}`, stream: true }}); {leave} }})()"),
            &json!(["part", done, done, done]),
        )?;
        origin.closed(&format!("/silent/{name}"))?;
    }
    face.evaluate("tx.fetch({ url: `${at}/silent/gone`, stream: true }).then(() => 0)")?;
    face.quiet()?;
    origin.closed("/silent/gone")
}

fn cut(context: &mut Context<'_>) -> Result<(), String> {
    let address = context.web.open.address();
    let mut face = asker(context)?;
    let broken = |target: &str| {
        format!(
            "Error: tx.fetch failed: the response to {address}{target} could not be read: TypeError: "
        )
    };
    let (late, broken) = (
        format!("{}network error", broken("/cut?late")),
        broken("/cut"),
    );
    let done = json!({ "done": true });
    face.is(
        "(async () => { const { body } = await tx.fetch({ url: `${at}/cut?late`, stream: true }); const { value } = await body.next(); const waiting = Array.from({ length: 3 }, () => outcome(body.next())); await tx.fetch({ url: `${at}/cut/now` }); return [value.text, ...await Promise.all(waiting), await body.next()]; })()",
        &json!(["part", late, done, done, done]),
    )?;
    face.evaluate("globalThis.breaking = async () => { const made = await flow((controller, read) => { if (read === 1) { controller.enqueue(Uint8Array.of(1)); } else { controller.error(\"broken\"); } }); await tx.sleep(50); return made; }; 0")?;
    face.is(
        "(async () => { const { seen, body, close } = await breaking(); const given = [await outcome(body.next()), await outcome(body.next())]; close(); return [...given, seen.dropped]; })()",
        &json!(["Error: broken", done, 0]),
    )?;
    face.is(
        "(async () => { const { seen, body, close } = await breaking(); close(); return [await outcome(body.next()), seen.read]; })()",
        &json!([done, 2]),
    )?;
    let whole = face.evaluate("outcome(tx.fetch({ url: `${at}/cut` }))")?;
    let whole = whole.as_str().unwrap_or_default();
    if !whole.starts_with(&broken) {
        return Err(format!("a whole response that breaks off gave {whole:?}"));
    }
    face.evaluate("tx.sleep(100)")?;
    face.unlogged()
}

fn failed(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let late = "tx.fetch({ url: `${at}/late`, stream: true }).catch(String)";
    let done = json!({ "done": true });
    let refused = json!("Error: tx.fetch failed: the request was closed: the face failed");
    for (name, shown) in [
        ("loading", "This page cannot be loaded.\n"),
        ("drawing", "This page failed while it was drawn.\n"),
    ] {
        let mut face = context.open(&format!("/{name}"))?;
        let targets = ["whole", "stream"].map(|kind| format!("/silent/{kind}/{name}"));
        origin.until(&format!("{targets:?}"), |origin| {
            targets
                .iter()
                .all(|target| !origin.asked(target).is_empty())
        })?;
        face.until("typeof fail", |kind| kind == "function")?;
        face.evaluate(&format!("{FLOWING} globalThis.outcome = (promise) => promise.then((value) => value, String); flow((controller, read) => read === 1 ? controller.enqueue(new Uint8Array(200000)) : controller.close()).then(async (made) => {{ globalThis.tail = made; await tx.sleep(50); return made.seen.read; }})"))?;
        face.evaluate("fail(); 0")?;
        for target in &targets {
            origin.closed(target)?;
        }
        let failure = |shown_now: &Value| {
            shown_now
                .as_str()
                .is_some_and(|text| text.starts_with(shown) && text.contains("Error: broken"))
        };
        face.until(super::fixtures::SHOWN, failure)?;
        face.is(late, &refused)?;
        face.is(
            "(async () => [part, await pending, await stream.body.next(), await queued.body.next(), await outcome(tail.body.next())])()",
            &json!(["part", done, done, done, done]),
        )?;
        face.is("whole", &refused)?;
        face.until(super::fixtures::SHOWN, failure)?;
        if !origin.asked("/late").is_empty() {
            return Err(String::from("a failed face reached the origin"));
        }
        if name == "drawing" {
            face.evaluate("navigate([\"again\"])")?;
            face.shows("drawn 1")?;
            face.is(
                "tx.fetch({ url: `${at}/again` }).then(({ status }) => status)",
                &json!(200),
            )?;
        }
        face.close()?;
    }
    Ok(())
}

fn ended(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = asker(context)?;
    let whole = "const { seen, body, close } = await flow((controller, read) => read === 1 ? controller.enqueue(new Uint8Array(200000)) : controller.close()); await tx.sleep(50); const read = seen.read;";
    let done = json!({ "done": true });
    for leave in [
        "const { value } = await body.next(); close();",
        "let value; for await (value of body) { break; }",
        "const { value } = await body.next(); await body.return();",
    ] {
        face.is(
            &format!("(async () => {{ {whole} {leave} return [read, value.bytes.length, await body.next(), await body.next()]; }})()"),
            &json!([2, 65_536, done, done]),
        )?;
    }
    face.quiet()
}

fn forgotten(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = asker(context)?;
    face.evaluate("globalThis.left = {}; globalThis.leave = async (name, path) => { const body = new Uint8Array(1000); left[`${name} upload`] = new WeakRef(body); const answer = await tx.fetch({ url: `${at}/${path}`, method: \"POST\", body, stream: true }); left[name] = new WeakRef(answer.body); return answer; }; 0")?;
    for (name, path) in [
        ("ended", "large"),
        ("failed", "cut"),
        ("waiting", "endless"),
        ("reading", "silent/forgotten"),
    ] {
        face.evaluate(&format!("leave(\"{name}\", \"{path}\").then(() => 0)"))?;
    }
    face.evaluate(
        "leave(\"kept\", \"endless?kept\").then((answer) => { globalThis.kept = answer; }).then(() => 0)",
    )?;
    let started = Instant::now();
    loop {
        face.collect()?;
        let alive =
            face.evaluate("Object.keys(left).filter((name) => left[name].deref() !== undefined)")?;
        if alive == json!(["reading", "kept"]) {
            break;
        }
        if started.elapsed() > PATIENCE {
            return Err(format!("still held: {alive}"));
        }
        thread::sleep(STEP);
    }
    origin.closed("/endless")?;
    face.is(
        "kept.body.next().then(({ value }) => value.bytes.length > 0)",
        &json!(true),
    )?;
    face.evaluate("kept.close()")?;
    origin.closed("/endless?kept")?;
    face.unlogged()
}

fn held(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = asker(context)?;
    for (size, wanted) in [
        (1_048_576, json!([4, 5, 5, 1])),
        (1, json!([256, 257, 258, 1])),
    ] {
        face.is(
            &format!("(async () => {{ const {{ seen, body, close }} = await flow((controller) => controller.enqueue(new Uint8Array({size}))); await tx.sleep(100); const read = [seen.read]; for (let take = 0; take < 2; take += 1) {{ await body.next(); await tx.sleep(20); read.push(seen.read); }} close(); await tx.sleep(20); return [...read, seen.dropped]; }})()"),
            &wanted,
        )?;
    }
    face.is(
        "(async () => { const { body, close } = await flow((controller) => controller.enqueue(new TextEncoder().encode(\"\u{20ac}\".repeat(50000)))); const { bytes, text } = (await body.next()).value; close(); return [bytes.length, text.length, text.includes(\"\u{fffd}\")]; })()",
        &json!([65_535, 21_845, false]),
    )?;
    face.quiet()
}

fn bounded(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = asker(context)?;
    let body = "Error: tx.fetch is refused: the body of a request is at most 8388608 bytes";
    let head =
        "Error: tx.fetch is refused: the address and headers of a request are at most 32768 bytes";
    face.is(
        "Promise.all([{ body: new Uint8Array(8388609) }, { body: \"\\u{e9}\".repeat(4194305) }, { headers: { \"x-long\": \"a\".repeat(32768) } }, { headers: { \"x-long\": \"\\u{e9}\".repeat(5500) } }].map((given) => outcome(tx.fetch({ url: `${at}/over`, method: \"POST\", ...given }))))",
        &json!([body, body, head, head]),
    )?;
    face.is(
        "performance.getEntriesByType(\"resource\").filter(({ name }) => name.includes(\"/-/fetch/\")).length",
        &json!(0),
    )?;
    face.is(
        "tx.fetch({ url: `${at}/most`, method: \"POST\", body: new Uint8Array(8388608) }).then(({ status }) => status)",
        &json!(200),
    )?;
    let sent = (origin.asked("/over").len(), origin.asked("/most").len());
    if sent != (0, 1) {
        return Err(format!("the origin was asked {sent:?} times, not (0, 1)"));
    }
    face.quiet()
}

fn borrowed(context: &mut Context<'_>) -> Result<(), String> {
    let address = context.web.open.address();
    let mut face = context.open("/borrowing")?;
    face.shows("ready")?;
    face.is(
        &format!("tx.fetch({{ url: \"{address}/empty\" }}).then(({{ status }}) => status)"),
        &json!(200),
    )?;
    face.is(
        "Promise.all([tx.storage.read(\"a\"), tx.storage.write(\"a\", 1), tx.storage.remove(\"a\"), tx.storage.list()].map((made) => made.catch(String))).then((said) => [...new Set(said)])",
        &json!(["Error: tx.storage is refused: the plugin has not declared the storage capability, or it was not approved"]),
    )?;
    face.quiet()
}

fn credential(context: &mut Context<'_>) -> Result<(), String> {
    const SECRET: &str = "Bearer placeholder-of-a-token";
    let origin = context.web.guarded.clone();
    context.web.credential(
        context.executable,
        &["set", &origin.address()],
        &format!("{SECRET}\n"),
    )?;
    let mut face = context.open("/asker")?;
    face.shows("asker")?;
    let answers = face.evaluate(&format!(
        "Promise.all([undefined, true].map(async (stream) => {{ const answer = await tx.fetch({{ url: \"{}/empty\", stream, headers: {{ authorization: \"own\" }} }}); const own = JSON.stringify([answer, typeof answer.close]); for await (const chunk of answer.body ?? []) {{ }} return own; }}))",
        origin.address()
    ))?;
    let asked = origin.asked("/empty");
    let with = |head: &str| {
        let lines = head.lines().filter_map(|line| line.split_once(": "));
        lines
            .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.to_owned())
            .collect::<Vec<_>>()
    };
    if asked.len() != 2 || asked.iter().any(|asked| with(&asked.head) != [SECRET]) {
        return Err(format!("the origin was asked {asked:?}"));
    }
    let page = face.evaluate("(async () => { const files = await Promise.all(performance.getEntriesByType(\"resource\").filter(({ name }) => !name.includes(\"/-/fetch/\")).map(async ({ name }) => `${name} ${await (await fetch(name)).text()}`)); return [document.documentElement.outerHTML, document.cookie, JSON.stringify([{ ...localStorage }, { ...sessionStorage }, performance.getEntries()]), ...files]; })()")?;
    for part in [&answers, &page] {
        if part.to_string().contains("placeholder-of-a-token") {
            return Err(format!("the page holds the credential: {part}"));
        }
    }
    face.quiet()?;
    context
        .web
        .credential(context.executable, &["remove", &origin.address()], "")
}
