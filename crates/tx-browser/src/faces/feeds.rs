use serde_json::{Value, json};

use super::{
    Context, Face,
    live::{living, released},
    origin::PIECES,
    scenarios::Scenario,
};

pub const SCENARIOS: &[(&str, Scenario)] = &[
    (
        "events reads an event stream as browsers do, with any line end, a mark at its start and fields it does not know",
        read,
    ),
    (
        "events gives the same events however a stream is cut into pieces, and each as soon as its last line has ended",
        cut,
    ),
    (
        "events gives only what is wanted, and a wish that throws ends the watch with that as its reason",
        wanted,
    ),
    (
        "events closes a stream with another status than 200, and useLive says so while loads still succeed, until a later try opens",
        limited,
    ),
    (
        "events closes the connection of a silent stream when useLive no longer wants it",
        silent,
    ),
    (
        "events closes the connection when its reader leaves early",
        left,
    ),
    (
        "events gives and asks nothing more once it is closed, however and whenever, closes the stream once and lets the body it reads clean up",
        closed,
    ),
    (
        "events closes the connection when its reader leaves before it has read anything",
        unread,
    ),
    (
        "useLive with events loads once for a wanted event in several pieces, and not for a comment or another event",
        followed,
    ),
];

const WAYS: &[&str] = &["close();", "body.return();"];

const EXITS: &[(&str, &str, [u32; 2])] = &[
    ("", "true", [0, 0]),
    ("shut = fed.end; waiting = next();", "true true", [1, 0]),
    ("waiting = next(); two();", "true true", [1, 0]),
    ("waiting = next(); fed.fail(\"cut\");", "true true", [1, 0]),
    ("two(); answers.push(await next());", "a true", [1, 0]),
    (
        "two(); fed.end(); answers.push(await next(), await next(), await next());",
        "a b true true",
        [1, 1],
    ),
    (
        "fed.fail(\"cut\"); answers.push(await next());",
        "cut true",
        [1, 1],
    ),
    (
        "wish = () => { throw \"unread\"; }; two(); answers.push(await next());",
        "unread true",
        [1, 1],
    ),
];

const INSIDE: &[(&str, &str, &str)] = &[
    (
        "two();",
        "for await (const { data } of body) { answers.push(data); break; }",
        "a true",
    ),
    (
        "two(); wish = () => { close(); return false; };",
        "answers.push(await next());",
        "true true",
    ),
    (
        "two(); wish = () => { body.return(); return false; };",
        "answers.push(await next());",
        "true true",
    ),
];

fn given(events: &[(&str, &str)]) -> Value {
    let given: Vec<_> = events
        .iter()
        .map(|(name, data)| json!([name, data, "true"]))
        .collect();
    json!(given)
}

fn read(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    for (text, events) in [
        (
            "data: a\n\ndata: b\n\n",
            &[("message", "a"), ("message", "b")][..],
        ),
        (
            "data: a\r\rdata: b\r\r",
            &[("message", "a"), ("message", "b")],
        ),
        (
            "data: a\r\n\r\ndata: b\r\n\r\n",
            &[("message", "a"), ("message", "b")],
        ),
        (
            "data: a\r\n\ndata: b\n\r\n",
            &[("message", "a"), ("message", "b")],
        ),
        ("\u{feff}data: a\n\n", &[("message", "a")]),
        ("\u{feff}\u{feff}data: a\n\n", &[]),
        ("data: a\n\n\u{feff}data: b\n\n", &[("message", "a")]),
        ("data: a\ndata:b\ndata:  c\n\n", &[("message", "a\nb\n c")]),
        (
            "data\n\ndata:\n\ndata\ndata\n\n",
            &[("message", ""), ("message", ""), ("message", "\n")],
        ),
        ("data: a: b\u{2028}c\n\n", &[("message", "a: b\u{2028}c")]),
        (
            "event: x\ndata: a\n\ndata: b\n\n",
            &[("x", "a"), ("message", "b")],
        ),
        ("event: x\n\ndata: a\n\n", &[("message", "a")]),
        ("event: x\nevent\ndata: a\n\n", &[("message", "a")]),
        ("event: x\nevent: y\ndata: a\n\n", &[("y", "a")]),
        (": data: a\n\n:\n\n", &[]),
        (
            "id: 1\nretry: 5\nother\nData: a\n data: b\ndata : c\n\n",
            &[],
        ),
        ("data: a\n\ndata: b\n", &[("message", "a")]),
        ("data: a\n\ndata: b", &[("message", "a")]),
        ("\n\n\n", &[]),
        ("", &[]),
    ] {
        face.holds(&format!("read([{}])", json!(text)), &given(events))?;
    }
    face.quiet()
}

fn cut(context: &mut Context<'_>) -> Result<(), String> {
    const TEXT: &str = "\u{feff}: ping\r\n\r\nevent: x\r\ndata: a\u{e9}\u{1f600}\r\ndata:b\r\n\r\n: ping\n\ndata: c\n\ndata\r\revent: y\rdata: d\r\n\rdata: lost";
    let whole = given(&[
        ("x", "a\u{e9}\u{1f600}\nb"),
        ("message", "c"),
        ("message", ""),
        ("y", "d"),
    ]);
    let mut face = living(context)?;
    face.evaluate(&format!("globalThis.text = {}", json!(TEXT)))?;
    face.holds("read([text])", &whole)?;
    face.holds("read([...text])", &whole)?;
    face.holds("read([...text].flatMap((one) => [\"\", one]))", &whole)?;
    face.holds(
        "(async () => { const whole = JSON.stringify(await read([text])); const wrong = []; for (let at = 0; at <= text.length; at += 1) { if (JSON.stringify(await read([text.slice(0, at), text.slice(at)])) !== whole) { wrong.push(at); } } return wrong; })()",
        &json!([]),
    )?;
    face.is(
        "(async () => { const { give, stream } = feed(); const { body } = events(stream); give(\"data: a\\r\\r\"); const first = (await body.next()).value.data; give(\"\\ndata: b\\r\"); give(\"\\n\\r\"); return [first, (await body.next()).value.data]; })()",
        &json!(["a", "b"]),
    )?;
    face.quiet()
}

fn wanted(context: &mut Context<'_>) -> Result<(), String> {
    let mut face = living(context)?;
    face.holds(
        "read([\"event: x\\ndata: a\\n\\ndata: b\\n\\nevent: x\\ndata: c\\n\\n\"], ({ type, data }) => type === \"x\" && data !== \"a\")",
        &given(&[("x", "c")]),
    )?;
    face.step(
        "globalThis.fed = feed(); set({ mounted: true, source: { watch: async () => events(fed.stream, () => { throw \"unread\"; }) } })",
        ["- -", "a", ""],
    )?;
    face.step("load().resolve(1)", ["1 -", "aa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aa", ""])?;
    face.holds("[reason(), fed.closed]", &json!(["-", 0]))?;
    face.step("fed.give(\": ping\\n\\n\")", ["2 -", "aa", ""])?;
    face.holds("[reason(), fed.closed]", &json!(["-", 0]))?;
    face.step("fed.give(\"data: a\\n\\n\")", ["2 -", "aa", ""])?;
    face.holds("[reason(), fed.closed]", &json!(["unread", 1]))?;
    face.waits(&[1000])?;
    face.quiet()
}

fn limited(context: &mut Context<'_>) -> Result<(), String> {
    let named = |status: u32| format!("Error: The stream was answered with status {status}.");
    let reason = named(429);
    let origin = context.web.open.clone();
    let mut face = living(context)?;
    face.step(
        "set({ mounted: true, source: { watch: async () => events(await tx.fetch({ url: `${at}/limited`, stream: true })) } })",
        ["- -", "a", ""],
    )?;
    face.becomes("reason()", &json!(reason))?;
    origin.closed("/limited")?;
    face.step("load().resolve(1)", ["1 -", "a", ""])?;
    face.step("reload()", ["1 -", "aa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aa", ""])?;
    face.holds("reason()", &json!(reason))?;
    face.holds("cause instanceof Error", &json!(true))?;
    face.waits(&[1000])?;
    face.evaluate("advance(1000)")?;
    face.becomes("reason()", &json!("-"))?;
    face.step("load().resolve(3)", ["3 -", "aaa", ""])?;
    face.waits(&[])?;
    face.holds(
        "(() => { const told = []; addEventListener(\"error\", (event) => { event.preventDefault(); told.push(event.error); }); for (const status of [204, 206, 429, 500]) { try { events({ ...feed().stream, status, close: () => { throw \"stuck\"; } }); } catch (error) { told.push(String(error)); } } return told; })()",
        &json!(["stuck", named(204), "stuck", named(206), "stuck", named(429), "stuck", named(500)]),
    )?;
    face.quiet()
}

fn silent(context: &mut Context<'_>) -> Result<(), String> {
    released(
        context,
        "/silent/events",
        "async (asked) => events(await tx.fetch(asked))",
    )
}

fn left(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = living(context)?;
    face.is(
        "(async () => { for (let step = 0; step < 6; step += 1) { await tx.fetch({ url: `${at}/next/pieces?left/${step}` }); } for await (const { type, data } of events(await tx.fetch({ url: `${at}/pieces?left`, stream: true })).body) { return [type, data]; } })()",
        &json!(["other", "x"]),
    )?;
    origin.closed("/pieces?left")?;
    face.quiet()
}

fn leaves(
    face: &mut Face<'_>,
    [reach, leave, answers]: [&str; 3],
    [begun, cleaned]: [u32; 2],
    after: u32,
) -> Result<(), String> {
    face.is(
        &format!("(async () => {{ const fed = feed(); const {{ stream }} = fed; let wish = () => true; let shut = () => {{}}; let waiting; const tally = [0, 0]; const wrapped = async function* () {{ tally[0] += 1; try {{ yield* stream.body; }} finally {{ tally[1] += 1; }} }}; const {{ body, close }} = events({{ ...stream, body: wrapped(), close: () => {{ stream.close(); shut(); }} }}, (event) => wish(event)); const two = () => fed.give(\"data: a\\n\\ndata: b\\n\\n\"); const next = () => Promise.race([body.next().then(({{ done, value }}) => done || value.data, String), report().then(() => \"none\")]); const counts = () => [fed.closed, ...tally]; const answers = []; {reach} const before = counts(); {leave} const now = fed.closed; await report(); const after = counts(); if (waiting) {{ answers.push(await waiting); }} answers.push(await next()); close(); body.return(); await report(); return [answers.join(\" \"), before, now, after, counts()]; }})()"),
        &json!([
            answers,
            [0, begun, cleaned],
            1,
            [1, after, after],
            [1, after, after],
        ]),
    )
    .map_err(|error| format!("with {reach} {leave} {error}"))
}

fn closed(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = living(context)?;
    face.is(
        "(async () => { const fed = feed(); const asked = []; const { body, close } = events(fed.stream, ({ data }) => asked.push(data) > 0); fed.give(\"data: a\\n\\ndata: b\\n\\n\"); const { value } = await body.next(); close(); const { done } = await body.next(); return [value.data, done, asked, fed.closed]; })()",
        &json!(["a", true, ["a"], 1]),
    )?;
    for wish in [
        "close(); return true;",
        "close(); return false;",
        "queueMicrotask(close); return true;",
    ] {
        face.is(
            &format!("(async () => {{ const fed = feed(); let asked = 0; const {{ body, close }} = events(fed.stream, () => {{ asked += 1; {wish} }}); fed.give(\"data: a\\n\\ndata: b\\n\\n\"); return [(await body.next()).done, asked, fed.closed]; }})()"),
            &json!([true, 1, 1]),
        )
        .map_err(|error| format!("with {wish} {error}"))?;
    }
    for (leave, wanted) in [("", json!("cut")), ("close();", json!(true))] {
        face.is(
            &format!("(async () => {{ const {{ promise, reject }} = Promise.withResolvers(); const {{ body, close }} = events({{ ...feed().stream, body: {{ [Symbol.asyncIterator]: () => ({{ next: () => promise }}) }} }}); const pending = body.next(); reject(\"cut\"); {leave} return pending.then(({{ done }}) => done, String); }})()"),
            &wanted,
        )?;
    }
    face.is(
        "(async () => { const { body, close } = events(await tx.fetch({ url: `${at}/silent/pending`, stream: true })); const pending = body.next(); close(); return [(await pending).done, (await body.next()).done]; })()",
        &json!([true, true]),
    )?;
    origin.closed("/silent/pending")?;
    for (reach, answers, before) in EXITS {
        for leave in WAYS {
            leaves(&mut face, [reach, leave, answers], *before, before[0])?;
        }
    }
    for (reach, leave, answers) in INSIDE {
        leaves(&mut face, [reach, leave, answers], [0, 0], 1)?;
    }
    for leave in WAYS {
        face.is(
            &format!("(async () => {{ const told = []; const listen = (event) => {{ event.preventDefault(); told.push(event.error); }}; addEventListener(\"error\", listen); for (const [cause, shut] of [[\"cut\", () => {{}}], [\"stuck\", () => {{ throw \"stuck\"; }}]]) {{ const fed = feed(); const {{ body, close }} = events({{ ...fed.stream, close: shut }}); fed.give(\"data: a\\n\\n\"); await body.next(); if (cause === \"cut\") {{ fed.fail(cause); }} try {{ {leave} }} catch (error) {{ told.push(`thrown ${{error}}`); }} await report(); told.push(fed.stream.body.locked); }} removeEventListener(\"error\", listen); return told; }})()"),
            &json!(["cut", false, "thrown stuck", false]),
        )
        .map_err(|error| format!("with {leave} {error}"))?;
        face.is(
            &format!("(async () => {{ const fed = feed(); const {{ body, close }} = events({{ ...fed.stream, close: () => {{ fed.stream.close(); throw \"stuck\"; }} }}); const waiting = [body.next(), body.next()]; const told = []; try {{ {leave} }} catch (error) {{ told.push(error); }} told.push(fed.closed); for (const step of [...waiting, body.next()]) {{ told.push((await step).done); }} fed.fail(\"late\"); close(); body.return(); await report(); told.push(fed.closed); return told; }})()"),
            &json!(["stuck", 1, true, true, true, 1]),
        )
        .map_err(|error| format!("with {leave} {error}"))?;
    }
    face.quiet()
}

fn unread(context: &mut Context<'_>) -> Result<(), String> {
    let origin = context.web.open.clone();
    let mut face = living(context)?;
    face.is(
        "(async () => { const { body } = events(await tx.fetch({ url: `${at}/silent/unread`, stream: true })); return [(await body.return()).done, (await body.next()).done]; })()",
        &json!([true, true]),
    )?;
    origin.closed("/silent/unread")?;
    face.quiet()
}

fn followed(context: &mut Context<'_>) -> Result<(), String> {
    const ENDS: usize = 4;
    let origin = context.web.open.clone();
    let mut face = living(context)?;
    face.step(
        "globalThis.heard = \"\"; globalThis.opened = false; globalThis.next = (step) => tx.fetch({ url: `${at}/next/pieces?live/${step}` }); globalThis.counted = async function* (body) { for await (const chunk of body) { heard += chunk.text; yield chunk; } }; set({ mounted: true, source: { watch: async () => { const stream = await tx.fetch({ url: `${at}/pieces?live`, stream: true }); opened = true; return events({ ...stream, body: counted(stream.body) }, ({ type }) => type === \"message\"); } } })",
        ["- -", "a", ""],
    )?;
    face.becomes("opened", &json!(true))?;
    face.step("load().resolve(1)", ["1 -", "aa", ""])?;
    face.step("load().resolve(2)", ["2 -", "aa", ""])?;
    let mut sent = Vec::new();
    let mut wanted = ["2 -", "aa", ""];
    for (step, piece) in PIECES.iter().enumerate() {
        face.evaluate(&format!("next({step})"))?;
        sent.extend_from_slice(piece);
        face.becomes("heard", &json!(String::from_utf8_lossy(&sent)))?;
        if step == ENDS {
            face.step("", ["2 -", "aaa", ""])?;
            wanted = ["3 -", "aaa", ""];
            face.step("load().resolve(3)", wanted)?;
        } else {
            face.step("", wanted)?;
        }
    }
    face.holds("reason()", &json!("-"))?;
    face.step("set({ mounted: false })", ["none", "aaa", ""])?;
    origin.closed("/pieces?live")?;
    face.quiet()
}
