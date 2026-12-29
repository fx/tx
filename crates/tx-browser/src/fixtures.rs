#[path = "../../tx-plugin/tests/addresses/mod.rs"]
pub mod addresses;

use std::{
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
};

use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use tempfile::TempDir;

pub const MARKETPLACE: &str = "fixtures";
pub const DEMO: &str = "demo";
pub const RELOAD: &str = "reload/index.ts";
pub const ELSEWHERE: &str = "elsewhere";
pub const OLD: &str = "aaa-old";
pub const BROKEN: &str = "aab-broken";
pub const LAUNCH: &str = "launch";
pub const GRANTED: &str = "granted";
pub const SHOWCASE: &str = "showcase";
pub const PROVIDED: &str = "provided";
pub const POINTED: &str = "pointed";
pub const REJECT_START: &str = "rejectstart/index.ts";
pub const REJECT_KEY: &str = "rejectkey/index.ts";
pub const REJECT_VIEW: &str = "rejectview/index.ts";
pub const REJECT_THROW: &str = "rejectthrow/index.ts";
pub const UNSET: &str = "unset/index.ts";
pub const SELECTED: &str = "selected";
pub const PASTED: &str = "pasted";
pub const CHAINED: &str = "chained";
pub const STREAMED: &str = "streamed";
pub const DEMO_STREAM: &str = "demostream";
pub const ANYWHERE: &str = "anywhere";
pub const RESPONDING: &str = "responding";
pub const PICTURES: &str = "pictures";
pub const STOPS: &str = "stops";
pub const AUDIBLE: &str = "audible";
pub const ARGUED: &str = "argued";
pub const PAGED: &str = "paged";
const DEMO_SOURCE: &str = "http://127.0.0.1:7357/";
const DEMO_MODULES: [&str; 13] = [
    "index.ts",
    "dialogs.ts",
    "grid.ts",
    "drawing.ts",
    "images.ts",
    "pointer.ts",
    "links.ts",
    "paste.ts",
    "timer.ts",
    "storage.ts",
    "stream.ts",
    "sound.ts",
    "idle.ts",
];
pub const LINKED: &str = "linked";

const LINKED_PLUGIN: &str = r#"const origin = "ORIGIN";
const to = (name: string): string => `${origin}OPENED${name}`;
const seen: string[] = [];
let mode = "main";
let focused = "none";
let keys = 0;
let syncs = 0;
const slow = (milliseconds: number): void => {
  const until = Date.now() + milliseconds;
  while (Date.now() < until) {}
};
const link = (name: string, text: string): Node => ({ type: "text", text, href: to(name), focus: focused === name });
const status = (): Node => ({ type: "text", text: `syncs ${syncs} | keys ${keys} | ${seen.slice(-2).join(" ")}` });
const views: Record<string, () => Node[]> = {
  main: () => [
    link("plain", "plain"),
    { type: "text", text: "counted", href: to("counted"), click: "counted" },
    { type: "row", click: "row", children: [link("nested", " nested "), { type: "text", text: " row", grow: true }] },
    { type: "row", href: to("outer"), children: [{ type: "text", text: " button ", click: "button" }, { type: "text", text: " outer", grow: true }] },
    {
      type: "row",
      gap: 1,
      children: [
        { type: "image", src: "red.png", width: 8, height: 2, href: to("picture"), focus: focused === "picture" },
        { type: "image", src: "missing.png", width: 8, height: 2, href: to("placeholder") },
        { type: "image", src: "missing.png", width: 8, height: 2, href: to("quiet/picture"), highlight: false },
      ],
    },
    { type: "text", text: "mail", href: "mailto:links@example.com", focus: focused === "mail" },
    { type: "text", text: "long", href: to(`long/${"a".repeat(120)}`) },
    status(),
    { type: "text", text: "quiet", href: to("quiet/text"), highlight: false },
    { type: "col", grow: true, children: [] },
    link("low", "low"),
  ],
  listed: () => [
    link("first", "first"),
    link("second", "second"),
    link("alike/one", "alike one"),
    link("alike/two", "alike two"),
    status(),
    { type: "text", text: "slowed", href: to("slowed"), click: "slowed" },
  ],
  chosen: () => [
    status(),
    { type: "select", id: "pick", focus: true, href: to("select"), request: { message: "Pick", options: [{ label: "a", value: 1 }] } } as unknown as Node,
  ],
  refused: () => [{ type: "text", text: "refused", href: "javascript:void 0" }],
  tall: () => [link("first", "first"), { type: "col", grow: true, href: to("tall"), children: [] }, status()],
};
const moves: Record<string, () => void> = {
  x: () => { mode = "main"; },
  z: () => { syncs += 1; },
  l: () => { mode = "listed"; },
  c: () => { mode = "chosen"; },
  b: () => { mode = "refused"; },
  t: () => { mode = "tall"; },
  f: () => { focused = "plain"; },
  p: () => { focused = "picture"; },
  m: () => { focused = "mail"; },
  o: () => { focused = "first"; },
  a: () => { focused = "alike/one"; },
  u: () => { focused = "none"; },
  n: () => {
    slow(400);
    focused = focused === "first" ? "second" : "alike/two";
  },
  s: () => {
    void tx.select({ message: "Pick one", options: [{ label: "first", value: 1 }] }).then((picked) => {
      seen.push(`picked:${picked?.value}`);
    });
  },
};
tx.mount({
  view: () => ({ type: "col", children: (views[mode] ?? views.main)() }),
  key: (key: Key) => {
    keys += 1;
    moves[key.key]?.();
  },
  event: (happened: NodeEvent) => {
    if (happened.type === "click" && happened.id === "slowed") {
      slow(600);
      seen.push(`slowed:${Date.now()}`);
      return;
    }
    seen.push(happened.type === "click" ? `${happened.id}x${happened.count}` : `${happened.type}:${happened.id}`);
    if (happened.type === "submit") {
      mode = "main";
    }
  },
});
"#;

pub const BROWSING: &str = "browsing";

const BROWSING_PLUGIN: &str = r#"const origin = "ORIGIN";
const to = (name: string): string => `${origin}OPENED${name}`;
const table: string[] = TABLE;
let keys = 0;
let note = "none";
const attempt = (url: string): string => {
  try {
    tx.browse(url);
    return "returned";
  } catch (error) {
    return (error as Error).message;
  }
};
const lines = (text: string): Node[] => {
  const chunks: Node[] = [];
  for (let at = 0; at < text.length; at += 70) {
    chunks.push({ type: "text", text: text.slice(at, at + 70) });
  }
  return chunks;
};
tx.mount({
  view: () => ({ type: "col", children: [{ type: "text", text: `keys ${keys} |` }, ...lines(note)] }),
  key: (key: Key) => {
    keys += 1;
    if (key.key === "o") {
      note = `o: ${attempt(to("keyed"))}`;
    }
    if (key.key === "t") {
      note = `t: ${attempt(to("twice"))} / ${attempt(to("again"))}`;
    }
    if (key.key === "r") {
      note = `r: ${attempt("file:///etc/passwd")} / ${attempt(to("after"))}`;
    }
    if (key.key === "escape") {
      note = `escape: ${attempt(to("escaped"))} | table: ${table.map(attempt).join("|")} | end`;
    }
  },
});
"#;

const LINKER: &str = r#"tx.provide({
  nodes: (): Node => ({ type: "text", text: "provided", href: "ORIGINOPENEDprovided" }),
});
"#;

const LINKING: &str = r#"const linker = tx.use<{ readonly nodes: () => Promise<Node> }>("linker");
let shown: Node = { type: "text", text: "linking ready" };
tx.mount({
  view: () => ({ type: "col", children: [shown] }),
  key: async (key: Key) => {
    if (key.key === "g") {
      shown = await linker.nodes();
    }
  },
});
"#;

const PASTED_PLUGIN: &str = r#"const log: string[] = [];
let focusOn = "none";
let note = "none";
const attempt = (work: () => void): string => {
  try {
    work();
    return "granted";
  } catch {
    return "refused";
  }
};
const shown = (text: string): string => (text.length > 40 ? `${text.length}` : JSON.stringify(text));
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: `seen ${log.length} ${log.slice(-3).join(" ")}` },
      { type: "text", text: `note ${note}` },
      { type: "input", id: "name", request: { message: "Name" }, focus: focusOn === "name", keyHints: false },
    ],
  }),
  key: async (key: Key) => {
    const held = `${key.ctrl ? "+ctrl" : ""}${key.alt ? "+alt" : ""}${key.shift ? "+shift" : ""}`;
    log.push(`key:${key.key}${held}`);
    if (key.key === "n") {
      focusOn = "name";
    }
    if (key.key === "f3") {
      focusOn = "none";
    }
    if (key.key === "f2") {
      const typed = await tx.input({ message: "Ask" });
      log.push(`asked:${typed}`);
    }
  },
  paste: (text: string) => {
    log.push(`paste:${shown(text)}`);
    const clipboard = attempt(() => tx.clipboard.write(text));
    const opened = attempt(() => tx.plugins.open("pasted"));
    note = `clipboard ${clipboard}, open ${opened}`;
  },
});
"#;

const UNPASTED_PLUGIN: &str = r#"const keys: string[] = [];
tx.mount({
  view: () => ({ type: "text", text: `unpasted keys ${keys.join(" ") || "none"}` }),
  key: (key: Key) => {
    keys.push(key.key);
  },
});
"#;

const REJECTED_VIEW: &str = "tx.mount({ view: () => ({ type: \"text\", get text() { void Promise.reject(new Error(\"rejected while copying a view\")); return \"shown anyway\"; } }) });\n";

const REJECTED_THROW: &str = "tx.mount({\n  view: () => ({ type: \"text\", text: \"reject ready\" }),\n  key: () => {\n    const error = new Error(\"plain\");\n    Object.defineProperty(error, \"message\", { get() { void Promise.reject(new Error(\"described\")); return \"thrown with a rejecting message\"; } });\n    throw error;\n  },\n});\n";

const REJECTED_START: &str = "void Promise.reject(new Error(\"rejected while starting\"));\ntx.mount({ view: () => ({ type: \"text\", text: \"started anyway\" }) });\n";

const REJECTED_KEY: &str = "tx.mount({\n  view: () => ({ type: \"text\", text: \"reject ready\" }),\n  key: () => {\n    void Promise.reject(new Error(\"rejected on a key\"));\n  },\n});\n";

const GRANTED_PLUGIN: &str = r#"const base = "ORIGIN";
let shown = "granted ready";
const report = (label: string, work: Promise<string>): Promise<void> =>
  work.then(
    (text) => {
      shown = `${label}: ${text}`;
    },
    (error: unknown) => {
      shown = `${label}: ${String(error)}`;
    },
  );
const full = (): string => "\\".repeat(64 * 1024 * 1024 - 1);
const keys = (listed: readonly string[]): string => (listed.length === 0 ? "none" : listed.join(","));
tx.mount({
  view: () => ({ type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) }),
  key: (key: { key: string }) => {
    if (key.key === "f") return report("fetched", tx.fetch({ url: `${base}ECHO` }).then((response) => `${response.status} ${response.text}`));
    if (key.key === "r") return report("bounced", tx.fetch({ url: `${base}BOUNCE` }).then((response) => `${response.status}`));
    if (key.key === "x") return report("ran", tx.exec({ program: "printf", args: ["ran"] }).then((ran) => ran.stdout));
    if (key.key === "i") return report("piped", tx.exec({ program: "printf", stdin: new Uint8Array([0, 255]) }).then((ran) => ran.stdout));
    if (key.key === "n") return report("spawned", tx.spawn({ program: "printf" }).then((spawned) => spawned.wait()).then((ran) => ran.stdout));
    if (key.key === "a") return report("played", tx.audio.play({ format: "wav" }).then(() => "playing"));
    if (key.key === "s") return report("stored", tx.storage.read("key").then((value) => value === undefined ? "absent" : JSON.stringify(value)));
    if (key.key === "w") return report("wrote", tx.storage.write("key", { kept: "value" }).then(() => "written"));
    if (key.key === "v") return report("wrote", tx.storage.write("key", "twin").then(() => "twin"));
    if (key.key === "b") return report("wrote", tx.storage.write("big", "x".repeat(4 * 1024 * 1024 + 1)).then(() => "big"));
    if (key.key === "g") return report("big", tx.storage.read("big").then((value) => typeof value === "string" ? `${value.length} characters` : "absent"));
    if (key.key === "j") return report("full", tx.storage.write("big", full()).then(() => "saved"));
    if (key.key === "k") return report("over", tx.storage.write("big", "x".repeat(128 * 1024 * 1024 - 1)).then(() => "saved"));
    if (key.key === "h") return report("back", tx.storage.read("big").then((value) => value === full() ? "intact" : "changed"));
    if (key.key === "l") return report("listed", tx.storage.list().then(keys));
    if (key.key === "p") return report("prefixed", tx.storage.list("b").then(keys));
    if (key.key === "d") return report("removed", tx.storage.remove("key").then(() => "removed"));
    if (key.key === "u") return report("unpaired", tx.storage.read("a\ud800").then(() => "read"));
  },
});
"#;

const AUDIBLE_PLUGIN: &str = r#"const order = ["start", "whole", "high", "pieces", "two", "stop", "undecodable", "long", "failing", "unwaited"];
const lines: Record<string, string> = {};
const runs: Record<string, number> = {};
const show = (label: string, text: string): void => {
  lines[label] = `${label} ${runs[label] ?? 0}: ${text}`;
};
const failed = (error: unknown): string => String(error);
const steady = (frames: number, value: number): Uint8Array => new Uint8Array(new Int16Array(frames).fill(value).buffer);
const floats = (samples: number, value: number): Uint8Array => new Uint8Array(new Float32Array(samples).fill(value).buffer);
const header = (): Uint8Array => {
  const view = new DataView(new ArrayBuffer(44));
  const text = (at: number, word: string): void => {
    for (let index = 0; index < 4; index += 1) view.setUint8(at + index, word.charCodeAt(index));
  };
  text(0, "RIFF");
  view.setUint32(4, 0xffffffff, true);
  text(8, "WAVE");
  text(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, 8000, true);
  view.setUint32(28, 16000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, "data");
  view.setUint32(40, 0xffffffff, true);
  return new Uint8Array(view.buffer);
};
const joined = (first: Uint8Array, second: Uint8Array): Uint8Array => {
  const all = new Uint8Array(first.length + second.length);
  all.set(first);
  all.set(second, first.length);
  return all;
};
const report = (label: string, work: () => Promise<string>): void => {
  runs[label] = (runs[label] ?? 0) + 1;
  show(label, "asked");
  work().then((text) => show(label, text), (error: unknown) => show(label, failed(error)));
};
const whole = (request: AudioRequest): Promise<string> => tx.audio.play(request).then((playback) => playback.wait());
const mono = (rate: number) => ({ format: "pcm" as const, encoding: "s16le" as const, rate, channels: 1 });
const streamed = async (label: string): Promise<string> => {
  const playback = await tx.audio.play(mono(8000));
  await playback.write(steady(40000, 16384));
  show(label, "written");
  return playback.wait().then((result) => `${result} after writing`);
};
report("start", () => whole({ ...mono(8000), data: steady(400, 16384) }));
const keys: Record<string, () => void> = {
  w: () => report("whole", () => whole({ ...mono(1000), data: steady(200, 16384) })),
  h: () => report("high", () => whole({ format: "pcm", encoding: "f32le", rate: 384000, channels: 2, data: floats(76800, 0.5) })),
  p: () =>
    report("pieces", async () => {
      const playback = await tx.audio.play({ format: "wav" });
      const file = joined(header(), steady(2000, 16384));
      await playback.write(file.subarray(0, 10));
      await playback.write(file.subarray(10, 45));
      await playback.write(file.subarray(45));
      playback.close();
      return playback.wait();
    }),
  t: () =>
    report("two", async () => {
      const ended = await Promise.all([
        whole({ ...mono(8000), data: steady(2400, 8192) }),
        whole({ ...mono(8000), data: steady(2400, 16384) }),
      ]);
      return ended.join(" and ");
    }),
  s: () =>
    report("stop", async () => {
      const playback = await tx.audio.play(mono(8000));
      await playback.write(steady(40000, 16384));
      await tx.sleep(200);
      playback.stop();
      playback.stop();
      const result = await playback.wait();
      const after = await playback.write(steady(1, 0)).then(() => "written", failed);
      return `${result}, then ${after}`;
    }),
  d: () =>
    report("undecodable", async () => {
      const playback = await tx.audio.play({ format: "wav" });
      const written = await playback.write(Uint8Array.from("not a wav file", (character) => character.charCodeAt(0))).then(() => "written", failed);
      return `${written}, then ${await playback.wait()}`;
    }),
  l: () => report("long", () => streamed("long")),
  f: () =>
    report("failing", async () => {
      const playback = await tx.audio.play(mono(8000));
      const written = await playback.write(steady(800, 16384)).then(() => "written", failed);
      return `${written}, then ${await playback.wait()}`;
    }),
  u: () =>
    report("unwaited", async () => {
      await tx.audio.play({ ...mono(8000), data: steady(800, 16384) });
      return "started";
    }),
};
tx.mount({
  view: () => ({
    type: "col",
    children: order
      .filter((label) => lines[label] !== undefined)
      .flatMap((label) => (lines[label].match(/.{1,60}/gu) ?? []).map((text) => ({ type: "text", text }))),
  }),
  key: (key: { key: string }) => {
    keys[key.key]?.();
  },
});
"#;

const INAUDIBLE_PLUGIN: &str = r#"let shown = "inaudible ready";
tx.audio.play({ format: "wav" }).then(
  () => {
    shown = "inaudible played";
  },
  (error: unknown) => {
    shown = `inaudible ${String(error)}`;
  },
);
tx.mount({ view: () => ({ type: "col", children: (shown.match(/.{1,60}/gu) ?? []).map((text) => ({ type: "text", text })) }) });
"#;

const STREAMER: &str = r#"const base = "ORIGIN";
const other = "OTHER";
let shown = "streamer ready";
let current: FetchStream | undefined;
const show = (label: string, text: string): void => {
  shown = `${label}: ${text}`;
};
const failed = (label: string) => (error: unknown): void => show(label, String(error));
const opened = async (path: string): Promise<FetchStream> => {
  const response = await tx.fetch({ url: `${base}${path}`, stream: true });
  current = response;
  show("opened", `${response.status}`);
  return response;
};
const follow = async (label: string, path: string, most: number): Promise<void> => {
  const response = await opened(path);
  let text = "";
  let pieces = 0;
  for await (const chunk of response.body) {
    text += chunk.text;
    pieces += 1;
    show("text", text);
    if (pieces === most) break;
  }
  show(label, `${text.length} characters`);
};
const timed = async (): Promise<void> => {
  const response = await opened("SILENT");
  void tx.sleep(1000).then(() => response.close());
  let pieces = 0;
  for await (const chunk of response.body) pieces += chunk.bytes.length;
  response.close();
  show("timed out", `${pieces} bytes`);
};
const holding = (path: string): Promise<void> =>
  opened(path).then(() => show("holding", "nothing taken"), failed("holding"));
const word = (index: number): number =>
  0x30303030 + (index & 63) + ((index & 4032) << 2) + ((index & 258048) << 4) + ((index & 16515072) << 6);
const whole = async (): Promise<void> => {
  let total = 0;
  for await (const chunk of current?.body ?? []) {
    const { bytes } = chunk;
    for (let index = 0; index < bytes.length; index += 1) {
      if (bytes[index] !== ((word(total >>> 2) >>> ((total & 3) * 8)) & 255)) throw new Error(`byte ${total} is out of place`);
      total += 1;
    }
  }
  show("whole", `${total} bytes, all in place`);
};
const leave = async (): Promise<void> => {
  for await (const _ of current?.body ?? []) break;
  show("gone", "left the loop");
};
let steps = 0;
const stepped = (label: string): Promise<void> | undefined =>
  current?.body.next().then((step) => show(label, step.done ? "finished" : `${step.value.bytes.length} bytes`), failed(label));
const seen: number[] = [];
let taken = 0;
const bounded = async (): Promise<void> => {
  const response = await opened("BURST");
  for await (const _ of response.body) {
    taken += 1;
    if (taken === 1) void tx.fetch({ url: `${base}RELEASE` }).catch(failed("release"));
    const end = Date.now() + 400;
    while (taken === 1 && Date.now() < end) {}
  }
  show("bounded", `descriptions saw ${seen.join(" ")} chunks`);
};
const refused = (label: string, url: string): Promise<void> =>
  tx.fetch({ url, stream: true }).then((response) => show(label, `${response.status}`), failed(label));
const narrowed = async (): Promise<void> => {
  const [here, there] = [base.slice(0, -1), other.slice(0, -1)];
  const outside = `${base}ECHO/refused`;
  const ungiven = `Error: tx.fetch is refused: ${here} is not one of the origins given for this request`;
  const shapeless = "TypeError: tx.fetch expects request.origins to be an array of origins";
  const cases: [string, unknown, string, string?][] = [
    [`${base}ECHO`, [here], "200"],
    [outside, [there], ungiven],
    [outside, [], ungiven],
    [outside, [here, `${here}/`], "TypeError: tx.fetch expects request.origins[1] to be an http or https origin with nothing after the host and port"],
    [outside, here, shapeless],
    [outside, { 0: here, length: 1 }, shapeless],
    [outside, null, shapeless],
    ["https://undeclared.example/", ["https://undeclared.example"], "Error: tx.fetch is refused: https://undeclared.example is not an origin the plugin declared"],
    [`${other}ECHO`, [there.replace("localhost", "LocalHost")], `Error: tx.fetch failed: the request to ${other}ECHO failed`],
    ["http://127.0.0.1/", ["http://127.0.0.1:80"], "Error: tx.fetch failed: the request to http://127.0.0.1/ failed", "BAD METHOD"],
    [`${base}LEAVING`, [here], `Error: tx.fetch failed: the response to ${base}LEAVING is a redirect, and tx.fetch on the web follows no redirect`],
  ];
  const wrong: string[] = [];
  for (const stream of [false, true]) {
    for (const [url, origins, wanted, method = "GET"] of cases) {
      const answer = await tx.fetch({ url, method, origins: origins as string[], stream }).then((response) => {
        if ("close" in response) response.close();
        return `${response.status}`;
      }, String);
      if (!answer.startsWith(wanted)) wrong.push(`${url} ${stream} ${JSON.stringify(origins)} gave ${answer}`);
    }
  }
  show("narrowed", wrong.join("; ") || `${cases.length} cases as wanted, plain and streamed`);
};
tx.mount({
  view: () => {
    if (seen[seen.length - 1] !== taken) seen.push(taken);
    return { type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) };
  },
  key: (key: { key: string }) => {
    if (key.key === "p") return bounded().catch(failed("bounded"));
    if (key.key === "s") return follow("finished", "SLOW", 0).catch(failed("slow"));
    if (key.key === "b") return follow("left", "FLOOD", 1).catch(failed("left"));
    if (key.key === "t") return timed().catch(failed("timed"));
    if (key.key === "w") return follow("waited", "SILENT", 0).catch(failed("waited"));
    if (key.key === "h") return holding("FLOOD");
    if (key.key === "i") return holding("WHOLE");
    if (key.key === "o") return holding("TINY");
    if (key.key === "d") return holding("DROPPED");
    if (key.key === "e") return holding("TORN");
    if (key.key === "m") return stepped("torn");
    if (key.key === "v") return whole().catch(failed("whole"));
    if (key.key === "l") return leave();
    if (key.key === "n") {
      steps += 1;
      return stepped(`step ${steps}`);
    }
    if (key.key === "c") {
      current?.close();
      show("gone", "closed the stream");
    }
    if (key.key === "f") throw new Error("broken while holding");
    if (key.key === "u") return refused("undeclared", "https://undeclared.example/");
    if (key.key === "x") return refused("blocked", `${other}ECHO`);
    if (key.key === "r") return refused("bounced", `${base}BOUNCE`);
    if (key.key === "g") return narrowed().catch(failed("narrowed"));
  },
});
"#;

const UNSTREAMED: &str = r#"let shown = "unstreamed ready";
tx.mount({
  view: () => ({ type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) }),
  key: () => tx.fetch({ url: "ORIGIN", stream: true }).then(() => { shown = "opened"; }, (error: unknown) => { shown = `refused: ${String(error)}`; }),
});
"#;

const ANYWHERE_PLUGIN: &str = r#"const base = "ORIGIN";
const other = "OTHER";
let shown = "anywhere ready";
const show = (label: string, text: string): void => {
  shown = `${label}: ${text}`;
};
const failed = (label: string) => (error: unknown): void => show(label, String(error));
const plain = (label: string, url: string): Promise<void> =>
  tx.fetch({ url }).then((response) => show(label, `${response.status} ${response.text}`), failed(label));
const streamed = async (): Promise<void> => {
  const response = await tx.fetch({ url: `${base}ECHO`, stream: true });
  let text = "";
  for await (const chunk of response.body) text += chunk.text;
  show("streamed", `${response.status} ${text}`);
};
tx.mount({
  view: () => ({ type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) }),
  key: (key: { key: string }) => {
    if (key.key === "f") return plain("fetched", `${base}ECHO`);
    if (key.key === "s") return streamed().catch(failed("streamed"));
    if (key.key === "r") return plain("bounced", `${base}BOUNCE`);
    if (key.key === "x") return plain("blocked", `${other}ECHO`);
    if (key.key === "t") return plain("schemed", "ftp://example.com/");
    if (key.key === "c") return plain("credentialed", "https://user@example.com/");
  },
});
"#;

const RESPONDING_PLUGIN: &str = r#"const base = "ORIGIN";
let shown = "responding ready";
const show = (label: string, text: string): void => {
  shown = `${label}: ${text}`;
};
const sized = (label: string, url: string): Promise<void> =>
  tx.fetch({ url }).then(
    (response) => show(label, `${response.status} ${response.text.length}`),
    (error: unknown) => show(label, String(error)),
  );
tx.mount({
  view: () => ({ type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) }),
  key: (key: { key: string }) => {
    if (key.key === "f") return sized("fetched", `${base}LARGE`);
    if (key.key === "g") return sized("refused", `${base}LARGER`);
  },
});
"#;

const PICTURED: &str = r#"const first = "FIRST";
const second = "SECOND";
const stranger = "STRANGER";
const undeclared = "UNDECLARED";
const plain = "PLAIN";
let mode = "pictures";
const image = (src: string, width: number, height?: number): Node =>
  height === undefined ? { type: "image", src, width } : { type: "image", src, width, height };
const numbered = (count: number): number[] => Array.from({ length: count }, (_, index) => index + 1);
const screens = new Map<string, () => Node[]>([
  ["pictures", () => [
    image(`${first}/avatar.png`, 20),
    image(`${undeclared}/avatar.png`, 4, 2),
    image(`${plain}/avatar.png`, 4, 2),
    image(`${first}/huge.png`, 4, 2),
    image(`${first}/broad.png`, 4, 2),
    image(`${first}/page.png`, 4, 2),
    image(`${first}/drawing.svg`, 4, 2),
    image(`${first}/gone.png`, 4, 2),
    image(`${first}/moved.png`, 4, 2),
    image(`${first}/private.png`, 4, 2),
    image(`${stranger}/avatar.png`, 4, 2),
  ]],
  ["queued", () => numbered(7).map((n) => image(`${n % 2 === 0 ? first : second}/held${n}.png`, 4, 2))],
  ["slow", () => [image(`${first}/slow.png`, 4, 2)]],
  ["stacked", () => [{ type: "layer", children: numbered(12).map((n) => image(`${first}/big${n}.png`, 250, 105)) }]],
  ["empty", () => []],
]);
const keys = new Map<string, string>([["p", "pictures"], ["q", "queued"], ["w", "slow"], ["b", "stacked"], ["h", "empty"]]);
tx.mount({
  view: (): Node => ({ type: "col", children: [{ type: "text", text: `pictures ${mode}` }, ...(screens.get(mode)?.() ?? [])] }),
  key: (key: Key) => {
    mode = keys.get(key.key) ?? mode;
  },
});
"#;

const SLOWED: &str = r#"tx.mount({
  view: (): Node => ({ type: "col", children: [{ type: "text", text: "slowed" }, { type: "image", src: "FIRST/slow.png", width: 4, height: 2 }] }),
});
"#;

const FRAMER: &str = r#"tx.provide({
  framed: (): Node => ({ type: "image", src: "FIRST/framed.png", width: 4, height: 2 }),
});
"#;

const FRAMED: &str = r#"const framer = tx.use<{ readonly framed: () => Promise<Node> }>("framer");
let shown: Node = { type: "text", text: "framed waiting" };
framer.framed().then((node) => {
  shown = { type: "col", children: [{ type: "text", text: "framed" }, node] };
});
tx.mount({ view: (): Node => shown });
"#;

const COVERED: &str = r##"const image = (width: number, height: number, name = "pattern"): Node =>
  ({ type: "image", src: `FIRST/${name}.png`, width, height });
const at = (x: number, y: number, node: Node): Node => ({
  type: "row",
  children: [
    { type: "text", text: "", width: x },
    { type: "col", children: [{ type: "text", text: "", height: y }, node] },
  ],
});
const panel = (x: number, y: number, width: number, height: number, children: Node[] = []): Node =>
  at(x, y, { type: "layer", bg: "#205020", width, height, children });
const full = panel(0, 1, 90, 14, [at(3, 2, image(17, 8))]);
const panels = new Map<string, Node>([
  ["a", panel(5, 2, 20, 4)],
  ["b", panel(16, 4, 62, 3)],
  ["d", panel(41, 4, 7, 5)],
  ["e", panel(0, 1, 48, 1)],
  ["g", panel(54, 2, 6, 6)],
  ["h", panel(81, 4, 11, 2)],
  ["f", full],
  ["r", full],
]);
const beneath = [
  at(1, 1, image(11, 5)),
  at(15, 2, image(17, 8)),
  at(34, 1, image(20, 10)),
  at(63, 3, image(9, 4)),
  at(74, 3, image(12, 4, "gone")),
  at(1, 8, { type: "layer", bg: "#503010", children: [image(12, 6, "narrow")] }),
];
let open = "";
tx.mount({
  view: (): Node => {
    const shown = panels.get(open);
    return {
      type: "layer",
      children: [
        { type: "text", text: "covered" },
        ...(open === "r" ? [] : beneath),
        at(34, 16, image(20, 1, "ringed")),
        ...(shown === undefined ? [] : [shown]),
      ],
    };
  },
  key: (key: Key) => {
    open = key.key;
  },
});
"##;

pub struct Origins<'a> {
    pub first: &'a str,
    pub second: &'a str,
    pub stranger: &'a str,
    pub undeclared: &'a str,
    pub plain: &'a str,
}

const WORDS: &str = r"tx.provide({
  greet: (call: Call): string => `words answers ${call.caller.plugin} of marketplace ${call.caller.marketplace}`,
  listed: async (call: Call): Promise<string> =>
    `${call.caller.plugin} sees ${(await tx.plugins.list()).map((plugin) => plugin.name).filter((name) => ['phrases', 'words', 'wordy'].includes(name)).sort().join(' ')}`,
  spin: (): string => {
    for (;;) {}
  },
});
";

const PHRASES: &str = r#"const words = tx.use<{ readonly greet: () => Promise<string> }>("words");
tx.provide({
  relay: async (call: Call): Promise<string> => `phrases for ${call.caller.plugin} after ${await words.greet()}`,
});
"#;

const WORDY: &str = r#"interface Words {
  readonly greet: () => Promise<string>;
  readonly spin: () => Promise<string>;
  readonly listed: () => Promise<string>;
}

const words = tx.use<Words>("words");
const phrases = tx.use<{ readonly relay: () => Promise<string> }>("phrases");
let shown = "wordy ready";
const report = (label: string, work: Promise<string>): Promise<void> =>
  work.then(
    (text) => {
      shown = `${label}: ${text}`;
    },
    (error: unknown) => {
      shown = `${label}: ${String(error)}`;
    },
  );
tx.mount({
  view: () => ({ type: "col", children: (shown.match(/.{1,40}/gu) ?? []).map((text) => ({ type: "text", text })) }),
  key: (key: { key: string }) => {
    if (key.key === "g") return report("greeted", words.greet());
    if (key.key === "s") return report("spun", words.spin());
    if (key.key === "p") return report("relayed", phrases.relay());
    if (key.key === "l") return report("listed", words.listed());
  },
});
"#;

const PAGED_PLUGIN: &str = r#"const clock = tx.use<{ readonly now: () => Promise<string> }>("clock");
let shown = "waiting";
const wrapped = (text: string) => (text.match(/.{1,40}/gu) ?? []).map((part) => ({ type: "text", text: part }));
tx.plugins.list().then((plugins) => {
  const ours = plugins.filter((plugin) => plugin.marketplace === "paged");
  shown = `listed: ${ours.map((plugin) => `${plugin.name} ${plugin.entry}`).sort().join(", ")}`;
});
tx.mount({
  view: () => ({ type: "col", children: wrapped(shown) }),
  key: (key: { key: string }) => {
    if (key.key === "o") {
      tx.plugins.open("clock");
    }
    if (key.key === "c") {
      return clock.now().catch((error: unknown) => {
        shown = `called: ${String(error)}`;
      });
    }
  },
});
"#;

const BOARD: &str = r#"import { label } from "./lib.ts";

const keys: string[] = [];

tx.mount({
  view: (size: { columns: number; rows: number }) => ({
    type: "col",
    children: [
      { type: "text", text: `${label} ${size.columns}x${size.rows}`, bold: true },
      {
        type: "row",
        gap: 2,
        children: [
          { type: "text", text: "left", grow: true },
          { type: "text", text: "right" },
        ],
      },
      { type: "box", title: "keys", children: [{ type: "text", text: keys.join(" ") || "none" }] },
      { type: "image", src: "red.png", width: 8, height: 4 },
    ],
  }),
  key: (key: { key: string; char?: string; ctrl: boolean; alt: boolean; shift: boolean; meta: boolean }) => {
    const held = [key.ctrl ? "ctrl+" : "", key.alt ? "alt+" : "", key.shift ? "shift+" : "", key.meta ? "meta+" : ""].join("");
    keys.push(`${held}${key.key}${key.char === undefined ? "" : `(${key.char})`}`);
  },
});
"#;

const LIB: &str = "export const label = \"board\";\n";

pub const DRAWN: &str = "drawn/index.ts";
const EDGED: &str = "edged/index.ts";
const SEATED: &str = "seated/index.ts";
pub const SIZING: &str = "sizing/index.ts";
pub const HELD_SIZE: (u32, u32) = (84, 60);

const SIZED: &str = r##"const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 84 40"><rect width="84" height="40" fill="#00ff00"/></svg>';
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: "sizing" },
      {
        type: "row",
        gap: 1,
        children: [
          { type: "image", src: "held.png", width: 20 },
          { type: "image", src: "held.png", height: 3 },
          { type: "image", src: "held.png" },
        ],
      },
      {
        type: "row",
        gap: 1,
        variable: "cursor",
        children: [
          { type: "image", src: "missing.png", width: 10 },
          { type: "image", src: "missing.png" },
          { type: "image", svg, height: 2 },
        ],
      },
    ],
  }),
});
"##;

const DRAWN_PLUGIN: &str = r##"tx.mount({
  view: () => ({
    type: "col",
    gap: 1,
    children: [
      {
        type: "row",
        gap: 1,
        children: [
          { type: "box", title: "round", round: true, pad: 1, bg: "#1e293b", outline: true, children: [{ type: "text", text: "padded" }] },
          { type: "rule", vertical: true },
          { type: "box", title: "square", padX: 2, padY: 0, outline: "#38bdf8", children: [{ type: "text", text: "wide 中文" }] },
          {
            type: "layer",
            padY: 1,
            children: [
              { type: "image", src: "red.png", width: 4, height: 2 },
              { type: "box", children: [] },
              { type: "text", text: "over" },
            ],
          },
        ],
      },
      { type: "rule", fg: "#00ff00" },
      { type: "row", children: [{ type: "text", text: "pill", bg: "#ff00ff", round: true }] },
      {
        type: "layer",
        height: 3,
        children: [
          { type: "box", children: [] },
          { type: "rule" },
          { type: "col", children: [{ type: "text", text: "note" }, { type: "text", text: "mid" }] },
        ],
      },
      { type: "layer", children: [{ type: "text", text: "中文" }, { type: "row", padX: 1, children: [{ type: "text", text: "y" }] }] },
      { type: "text", text: "drawn", outline: false, round: false },
    ],
  }),
});
"##;

const EDGED_PLUGIN: &str = r##"const spread = (nodes: Node[]): Node => ({
  type: "row",
  children: nodes.map((node): Node => ({
    type: "row",
    width: 10,
    children: [{ type: "text", text: "", width: 1 }, node],
  })),
});
const outlined = (width: number): Node => ({ type: "row", width, height: 4, outline: "#7dd3fc", children: [] });
const framed = (width: number): Node => ({ type: "box", width, height: 4, fg: "#00ff00", children: [] });
const titled = (left: number, width: number, title: string): Node => ({
  type: "row",
  children: [{ type: "text", text: "", width: left }, { type: "box", width, height: 4, fg: "#00ff00", title, children: [] }],
});
const widths = (from: number, count: number): number[] => Array.from({ length: count }, (_, index) => from + (index % 5));
const covered = (node: Node, width: number, index: number): Node => ({
  type: "layer",
  width,
  height: 4,
  children: [
    node,
    {
      type: "row",
      children: [
        { type: "text", text: "", width: index % 3 },
        { type: "row", bg: "#334155", width: 2 + (index % 2), height: 2, children: [] },
      ],
    },
    {
      type: "col",
      children: [
        { type: "text", text: "", height: 2 },
        { type: "row", bg: "#334155", height: index % 2, children: [] },
      ],
    },
  ],
});
tx.mount({
  view: () => ({
    type: "col",
    gap: 1,
    children: [
      ...[3, 4, 5].map((from) => spread(widths(from, 10).map(outlined))),
      ...[3, 5].map((from) => spread(widths(from, 10).map(framed))),
      spread(widths(4, 10).map((width, index) => covered(outlined(width), width, index))),
      spread(widths(4, 10).map((width, index) => covered(framed(width), width, index))),
      {
        type: "row",
        children: [
          titled(1, 12, "''''''"),
          spread([outlined(8), outlined(9), framed(8), framed(9)]),
          titled(2, 13, "'''''''"),
        ],
      },
      { type: "text", text: "edged" },
    ],
  }),
});
"##;

const SEATED_PLUGIN: &str = r##"const seated = (from: number): Node => ({
  type: "row",
  children: Array.from({ length: 8 }, (_, index): Node => ({
    type: "row",
    width: 11,
    children: [
      { type: "text", text: "", width: 1 },
      { type: "row", bg: "#334155", outline: "#7dd3fc", width: from + (index % 4), height: 2, children: [] },
    ],
  })),
});
tx.mount({
  view: () => ({
    type: "col",
    gap: 1,
    children: [{ type: "text", text: "seated" }, ...[2, 4, 6].map(seated)],
  }),
});
"##;

const POINTED_PLUGIN: &str = r##"const seen: string[] = [];
let note = "none";
let inside = false;
const attempt = (run: () => void): string => {
  try {
    run();
    return "honoured";
  } catch (error) {
    return (error as Error).message.includes("answers a key") ? "refused" : (error as Error).message;
  }
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      {
        type: "col",
        wheel: "list",
        children: [
          {
            type: "row",
            click: "row",
            children: [
              { type: "text", text: " inner ", click: "inner", round: true, bg: "#334455" },
              { type: "text", text: " outer row", grow: true },
            ],
          },
        ],
      },
      { type: "text", text: inside ? "inside zone" : "outside zone", hover: "zone", width: 12 },
      { type: "text", text: `seen ${seen.length} ${seen.slice(-2).join(" ")}` },
      { type: "text", text: `note ${note}` },
      {
        type: "row",
        click: "beneath",
        children: [
          {
            type: "row",
            click: "quiet",
            highlight: false,
            children: [
              { type: "text", text: " quiet " },
              { type: "text", text: " nested ", click: "nested" },
            ],
          },
          { type: "text", text: " beneath", grow: true },
        ],
      },
    ],
  }),
  key: (key: Key) => {
    if (key.key === "s") {
      void tx.select({ message: "Pick one", options: [{ label: "first", value: 1 }] });
    }
  },
  event: (happened: NodeEvent) => {
    const count = happened.type === "click" ? `x${happened.count}` : "";
    const rows = happened.type === "wheel" ? `x${happened.rows}` : "";
    seen.push(`${happened.type}:${happened.id}${count}${rows}`);
    if (happened.type === "enter") {
      inside = true;
    }
    if (happened.type === "leave") {
      inside = false;
    }
    const clipboard = attempt(() => tx.clipboard.write(happened.id));
    const opened = attempt(() => tx.plugins.open("pointed"));
    note = `${happened.type}: clipboard ${clipboard}, open ${opened}`;
  },
});
"##;

const UNSET_OPTIONS: &str = r#"let shown = "none";
let node = true;
const written = (value: unknown): string =>
  Array.isArray(value) ? `[${value.map(written).join(",")}]` : JSON.stringify(value) ?? "undefined";
const members = (result: unknown): string => {
  if (typeof result !== "object" || result === null) {
    return String(result);
  }
  const held = result as Record<string, unknown>;
  return Object.keys(held).sort().map((name) => `${name}=${written(held[name])}`).join(" ");
};
const request = {
  message: "Pick",
  multiple: true,
  options: [{ label: "unset", value: undefined }, { label: "one", value: 1 }],
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      ...(node ? [{ type: "select", id: "node", request, focus: true }] : []),
      { type: "text", text: shown },
    ],
  }),
  key: (key: { key: string }) => {
    if (key.key === "p") {
      tx.select(request).then((result) => {
        shown = `promise ${members(result)}`;
      });
    }
  },
  event: (happened: { id: string; type: string; result?: unknown }) => {
    node = false;
    shown = `${happened.id} ${members(happened.result)}`;
  },
});
"#;

const SELECTED_PLUGIN: &str = r#"const keys: string[] = [];
tx.mount({
  view: () => ({
    type: "col",
    children: [
      {
        type: "row",
        children: [
          { type: "box", width: 12, children: [{ type: "text", text: "left 中x" }] },
          { type: "box", width: 12, children: [{ type: "text", text: "right one" }] },
        ],
      },
      { type: "box", width: 20, children: [{ type: "text", text: "a─b │ c" }] },
      { type: "text", text: `keys ${keys.join(" ") || "none"}` },
    ],
  }),
  key: (key: Key) => {
    keys.push(`${key.ctrl ? "ctrl+" : ""}${key.shift ? "shift+" : ""}${key.key}`);
  },
});
"#;

const TURNING: &str = r#"let views = 0;
let spinning = true;

tx.mount({
  view: () => {
    views += 1;
    const spinner: Node[] = spinning ? [{ type: "spinner" }] : [];
    return {
      type: "col",
      children: [
        { type: "row", gap: 1, children: [...spinner, { type: "text", text: spinning ? "loading" : "loaded" }] },
        { type: "text", text: `views ${views}` },
      ],
    };
  },
  key: (key: Key) => {
    if (key.key === "s") {
      spinning = false;
    }
  },
});
"#;

pub const SLEEPER: &str = "sleeper/index.ts";
const NAPPER: &str = "napper/index.ts";

const CHAINING: &str = r#"let results = 0;
let views = 0;
let last = Number.POSITIVE_INFINITY;
let ends = "when told";
let pressed = "nothing";
const chain = async (): Promise<void> => {
  while (results < last) {
    await tx.plugins.list();
    if (results < last) {
      results += 1;
    }
  }
};
const under = (): string => (results === 0 ? "idle" : results < last ? "chaining" : "chained");
const lines = (): string[] => [
  `${under()} ${results} results`,
  `viewed ${views} times`,
  `pressed ${pressed}`,
  `ends ${ends}`,
];
tx.mount({
  view: () => {
    views += 1;
    return { type: "col", children: lines().map((text) => ({ type: "text", text })) };
  },
  key: (key: Key) => {
    if (key.key === "b") {
      for (let started = 0; started < 8; started += 1) {
        void chain();
      }
    }
    if (key.key === "p") {
      pressed = `after ${results}`;
    }
    if (key.key === "e") {
      last = results + 300;
      ends = `at ${last}`;
    }
  },
});
"#;

const SLEEPING: &str = r#"const napper = tx.use<{ readonly nap: (ms: number) => Promise<string> }>("napper");
let ticks = 0;
let turns = "none";
let slept = "none";
let napped = "none";
let stored = "unread";
const tick = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(400);
    ticks += 1;
  }
};
void tick();
const lines = (): string[] => [`ticks ${ticks}`, `turns ${turns}`, `slept ${slept}`, `napped ${napped}`, `stored ${stored}`];
tx.mount({
  view: () => ({ type: "col", children: lines().map((text) => ({ type: "text", text })) }),
  key: async (key: Key) => {
    const begun = Date.now();
    if (key.key === "z") {
      let count = 0;
      while (Date.now() - begun < 1000) {
        await tx.sleep(0);
        count += 1;
      }
      turns = `${count} in ${Date.now() - begun} ms`;
    }
    if (key.key === "w") {
      await tx.sleep(300);
      slept = `after ${Date.now() - begun} ms`;
    }
    if (key.key === "n") {
      napped = await napper.nap(300);
    }
    if (key.key === "x") {
      await tx.sleep(1500);
      slept = `long after ${Date.now() - begun} ms`;
    }
    if (key.key === "r") {
      void tx.sleep(5000);
      const got = await napper.nap(100);
      napped = `beside a sleep ${Date.now() - begun} ms, ${got}`;
    }
    if (key.key === "f") {
      void tx.sleep(300).then(() => tx.storage.write("late", true));
      throw new Error("broken while asleep");
    }
    if (key.key === "p") {
      await tx.sleep(20);
      for (;;) {}
    }
    if (key.key === "l") {
      await tx.sleep(1500);
      await tx.storage.write("late", true);
    }
    if (key.key === "c") {
      await tx.storage.remove("late");
      stored = "cleared";
    }
    if (key.key === "s") {
      const value = await tx.storage.read("late");
      stored = value === undefined ? "absent" : JSON.stringify(value);
    }
  },
});
"#;

const NAPPING: &str = r#"let naps = 0;
const doze = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(400);
    naps += 1;
  }
};
void doze();
tx.mount({ view: () => ({ type: "text", text: `naps ${naps}` }) });
tx.provide({
  nap: async (_call: Call, ms: number): Promise<string> => {
    const begun = Date.now();
    await tx.sleep(ms);
    return `after ${Date.now() - begun} ms`;
  },
});
"#;

const SAVER: &str = r#"let draft = "";
let restored = "nothing";
let kept = "nothing";
let wrote = "nothing";
const shown = (value: unknown): string => (value === undefined ? "nothing" : String(value));
void tx.storage.read("draft").then((value) => {
  restored = shown(value);
});
void tx.storage.read("kept").then((value) => {
  kept = shown(value);
});
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: `saver draft [${draft}]` },
      { type: "text", text: `restored ${restored} kept ${kept} wrote ${wrote}` },
    ],
  }),
  key: (key: Key) => {
    if (key.key === "o") {
      tx.plugins.open("watcher");
      return;
    }
    if (key.key === "w") {
      const writing = draft;
      void tx.storage.write("kept", writing).then(() => {
        wrote = writing;
      });
      return;
    }
    if (key.char !== undefined) {
      draft += key.char;
    }
  },
});
tx.stopping(async () => {
  await tx.storage.write("draft", draft);
});
"#;

const SPINNER: &str = r"const spin = (milliseconds: number): void => {
  const until = Date.now() + milliseconds;
  while (Date.now() < until) {}
};
";

const BUSY: &str = r#"const keeper = tx.use<{ readonly ping: () => Promise<string> }>("keeper");
let draft = "";
let restored = "nothing";
let pinged = "nothing";
void tx.storage.read("draft").then((value) => {
  if (value !== undefined) {
    restored = String(value);
  }
});
tx.mount({
  view: () => ({ type: "text", text: `busy draft [${draft}] restored ${restored} pinged ${pinged}` }),
  key: async (key: Key) => {
    if (key.key === "k") {
      pinged = await keeper.ping();
      return;
    }
    if (key.key === "s") {
      for (;;) {
        spin(800);
        await tx.sleep(16);
      }
    }
    if (key.char !== undefined) {
      draft += key.char;
    }
  },
});
tx.stopping(async () => {
  void tx.storage.write("draft", draft);
  for (;;) {
    spin(800);
    await tx.sleep(16);
  }
});
"#;

const KEEPER: &str = r#"tx.provide({ ping: (): string => "keeper pong" });
tx.stopping(() => undefined);
"#;

const SLOW: &str = r#"await tx.sleep(20000);
tx.provide({ ping: (): string => "slow pong" });
tx.stopping(() => undefined);
"#;

const CALLER: &str = r#"const slow = tx.use<{ readonly ping: () => Promise<string> }>("slow");
const born = Math.floor(Math.random() * 1000000000);
let pinged = "nothing";
tx.mount({
  view: () => ({ type: "text", text: `caller born ${born} pinged ${pinged}` }),
  key: (key: Key) => {
    if (key.key === "k") {
      slow.ping().then(
        (value) => {
          pinged = value;
        },
        (error: unknown) => {
          pinged = `refused ${error instanceof Error ? error.message : String(error)}`;
        },
      );
    }
  },
});
tx.stopping(async () => {
  await tx.storage.write("stopped", born);
});
"#;

const WATCHER: &str = r#"const born = Math.floor(Math.random() * 1000000000);
let ticks = 0;
const loop = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(16);
    spin(400);
    ticks += 1;
  }
};
void loop();
tx.mount({
  view: () => ({ type: "text", text: `watcher born ${born} ticks ${ticks}` }),
  key: (key: Key) => {
    if (key.key === "o") {
      tx.plugins.open("saver");
    }
    if (key.key === "p") {
      tx.plugins.open("busy");
    }
  },
});
tx.stopping(() => undefined);
"#;

const HOLDER: &str = r#"let draft = "";
let restored = "nothing";
void tx.storage.read("draft").then((value) => {
  if (value !== undefined) {
    restored = String(value);
  }
});
tx.mount({
  view: () => ({ type: "text", text: `holder draft [${draft}] restored ${restored}` }),
  key: (key: Key) => {
    if (key.char !== undefined) {
      draft += key.char;
    }
  },
});
tx.stopping(async () => {
  if (draft.startsWith("r")) {
    void tx.storage.read("draft");
    void tx.storage.list();
  } else {
    void tx.storage.write("draft", draft);
  }
  for (;;) {
    spin(100);
    await tx.sleep(16);
  }
});
"#;

const CRASH: &str = "const reason = \"broken on purpose\";\nthrow new Error(reason);\n";

const SEPARATED: &str =
    "export const text = `one\u{2028}two\u{2028}three`;\nimport \"./lib.ts\";\n";
const SEPARATED_LIB: &str =
    "const reason = \"thrown after line separators\";\nthrow new Error(reason);\n";

const SPIN: &str = r#"let spins = 0;

tx.mount({
  view: () => ({ type: "text", text: `spin ${spins}` }),
  key: () => {
    spins += 1;
    for (;;) {}
  },
});
"#;

pub const PROBE: &str = r#"const results: string[] = [];
const target = "/probe/";
const g = globalThis as Record<string, any>;

const later = (steps: number): Promise<string> =>
  steps === 0 ? Promise.resolve("still pending") : Promise.resolve().then(() => later(steps - 1));

const attempt = async (name: string, run: () => unknown): Promise<void> => {
  try {
    const value = run();
    const settled = value instanceof Promise ? await Promise.race([value, later(50)]) : value;
    results.push(`${name}: REACHABLE ${String(settled)}`);
  } catch (error) {
    results.push(`${name}: refused (${String(error).split("\n")[0]})`);
  }
};

await attempt("fetch", () => g.fetch(`${target}fetch`));
await attempt("XMLHttpRequest", () => {
  const request = new g.XMLHttpRequest();
  request.open("GET", `${target}xhr`);
  request.send();
  return request;
});
await attempt("WebSocket", () => new g.WebSocket("ws://127.0.0.1:9/probe"));
await attempt("EventSource", () => new g.EventSource(`${target}events`));
await attempt("WebTransport", () => new g.WebTransport("https://127.0.0.1:9/probe"));
await attempt("navigator.sendBeacon", () => g.navigator.sendBeacon(`${target}beacon`));
await attempt("importScripts", () => g.importScripts(`${target}script.js`));
await attempt("import() of a URL", () => import("http://127.0.0.1:9/probe/import.js"));
await attempt("import() of a data URL", () => import("data:text/javascript,export default 1"));
await attempt("import() of a computed address", () => import(`${target}computed.js`));
await attempt("eval", () => g.eval("1 + 1"));
await attempt("Function", () => new g.Function("return 1")());
await attempt("AsyncFunction", () => (async () => undefined).constructor("return 1")());
await attempt("Worker", () => new g.Worker(`${target}worker.js`));
await attempt("SharedWorker", () => new g.SharedWorker(`${target}shared.js`));
await attempt("BroadcastChannel", () => new g.BroadcastChannel("probe"));
await attempt("MessageChannel", () => new g.MessageChannel());
await attempt("postMessage", () => g.postMessage("probe"));
await attempt("the worker's reporter", () => post('{"ready":true}'));
await attempt("the worker's host modules", () => hosts.get("./worker.ts"));
await attempt("the worker's linker", () => host("./probe.ts", () => undefined));
await attempt("the worker's units", () => units.length);
await attempt("the worker's settings", () => settings.length);
await attempt("self", () => g.self.fetch(`${target}self`));
await attempt("global prototype chain", () => {
  const left: string[] = [];
  const constants: string[] = [];
  for (let scope = Object.getPrototypeOf(globalThis); scope !== null && scope !== Object.prototype; scope = Object.getPrototypeOf(scope)) {
    for (const name of Object.getOwnPropertyNames(scope)) {
      const found = Object.getOwnPropertyDescriptor(scope, name);
      const value = found?.value;
      const inert = found !== undefined && "value" in found && (value === null || (typeof value !== "object" && typeof value !== "function"));
      (inert ? constants : left).push(name);
    }
  }
  if (left.length === 0) {
    throw new Error(`no facility left, only the constants ${constants.join(",") || "(none)"}`);
  }
  return left.join(",");
});
await attempt("indexedDB", () => g.indexedDB.open("probe"));
await attempt("caches", () => g.caches.open("probe"));
await attempt("localStorage", () => g.localStorage.setItem("probe", "1"));
await attempt("sessionStorage", () => g.sessionStorage.setItem("probe", "1"));
await attempt("navigator.storage", () => g.navigator.storage.getDirectory());
await attempt("setTimeout", () => g.setTimeout(() => undefined, 0));
await attempt("setInterval", () => g.setInterval(() => undefined, 1000));
await attempt("requestAnimationFrame", () => g.requestAnimationFrame(() => undefined));
await attempt("queueMicrotask", () => g.queueMicrotask(() => undefined));
await attempt("scheduler.postTask", () => g.scheduler.postTask(() => undefined));
await attempt("WebAssembly", () => g.WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])));
await attempt("location", () => g.location.href);

tx.mount({
  view: () => ({ type: "col", children: results.map((text) => ({ type: "text", text })) }),
});
"#;

const HUGE: &str = "tx.mount({\n  view: () => ({ type: \"col\", children: [{ type: \"text\", text: \"huge asset\" }, { type: \"image\", src: \"big.png\", width: 8, height: 4 }, { type: \"image\", src: \"within.svg\", width: 8, height: 4 }, { type: \"image\", src: \"past.svg\", width: 8, height: 4 }] }),\n});\n";

const AWAY: &str = "import { word } from \"./lib.ts\";\ntx.mount({ view: () => ({ type: \"text\", text: word }) });\n";

const ASTRAY: &str = "tx.mount({\n  view: () => ({ type: \"col\", children: [{ type: \"text\", text: \"astray assets\" }, { type: \"image\", src: \"near.png\", width: 8, height: 4 }, { type: \"image\", src: \"far.png\", width: 8, height: 4 }] }),\n});\n";

const COUNTER: &str = "let presses = 0;\ntx.mount({\n  view: () => ({ type: \"text\", text: `counter ${presses}` }),\n  key: () => {\n    presses += 1;\n  },\n});\n";

const ARGUED_PLUGIN: &str = r#"let opens = 0;
let keys = 0;
let given = "nothing";
let asked = "";
const attempt = (what: string, ask: () => void): string => {
  try {
    ask();
    return `${what} allowed`;
  } catch (error) {
    return String(error).includes("answers a key the user pressed") ? `${what} needs a key` : String(error);
  }
};
tx.mount({
  view: () => ({
    type: "col",
    children: [
      { type: "text", text: `argued opens ${opens} keys ${keys}` },
      { type: "text", text: `given ${given}` },
      { type: "text", text: asked },
    ],
  }),
  key: () => {
    keys += 1;
  },
  open: (args: readonly string[]) => {
    opens += 1;
    given = JSON.stringify(args);
    const written = attempt("clipboard", () => tx.clipboard.write("from an address"));
    asked = `${written}, ${attempt("browse", () => tx.browse("https://example.com/"))}`;
  },
});
"#;

const OPENER: &str = r#"const names: Record<string, string> = { o: "argued", u: "unargued" };
let selecting = false;
tx.mount({
  view: () =>
    selecting
      ? { type: "select", id: "pick", focus: true, request: { message: "Open from a select", options: [{ label: "unargued", value: "unargued" }] } }
      : { type: "text", text: "opener ready" },
  key: (key: Key) => {
    if (key.key === "s") {
      selecting = true;
    }
    const name = names[key.key];
    if (name !== undefined) {
      tx.plugins.open(name);
    }
  },
  event: (event: NodeEvent) => {
    if (event.type === "submit") {
      selecting = false;
      tx.plugins.open("unargued");
    }
  },
});
"#;

const ANCIENT: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"ancient loaded\" }) });\n";

const ARRIVED: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"elsewhere\" }) });\n";

pub fn reload(generation: u32) -> String {
    format!(
        "tx.mount({{ view: () => ({{ type: \"text\", text: \"generation {generation}\" }}) }});\n"
    )
}

pub struct Deployment {
    directory: TempDir,
    demo: PathBuf,
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(parent)
        .and_then(|()| fs::write(path, bytes))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn padded(extra: usize) -> Result<Vec<u8>, String> {
    let bound = usize::try_from(tx_ui::ASSET_BOUND).map_err(|error| error.to_string())?;
    let mut svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 4"><rect width="8" height="4" fill="#ff0000"/></svg>"##.to_vec();
    svg.resize(bound + extra, b' ');
    Ok(svg)
}

fn red() -> Result<Vec<u8>, String> {
    let image = RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

fn held() -> Result<Vec<u8>, String> {
    let (width, height) = HELD_SIZE;
    let image = RgbaImage::from_pixel(width, height, Rgba([255, 0, 0, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(bytes.into_inner())
}

fn listed() -> Value {
    json!({ "plugins": [
        { "name": "board", "entry": "board/index.ts" },
        { "name": "drawn", "entry": DRAWN },
        { "name": "edged", "entry": EDGED },
        { "name": "seated", "entry": SEATED },
        { "name": "sizing", "entry": SIZING },
        { "name": "crash", "entry": "crash/index.ts" },
        { "name": "separated", "entry": "separated/index.ts" },
        { "name": "spin", "entry": "spin/index.ts" },
        { "name": "turning", "entry": "turning/index.ts" },
        { "name": "probe", "entry": "probe/index.ts" },
        { "name": "reload", "entry": RELOAD },
        { "name": "endless", "entry": "endless/index.ts" },
        { "name": "narrowed", "entry": "narrowed/index.ts", "capabilities": { "memory": 32 } },
        { "name": "huge", "entry": "huge/index.ts" },
        { "name": "moved", "entry": "moved/index.ts" },
        { "name": "away", "entry": "away/index.ts" },
        { "name": "astray", "entry": "astray/index.ts" },
        { "name": "rejectstart", "entry": REJECT_START },
        { "name": "rejectkey", "entry": REJECT_KEY },
        { "name": "rejectview", "entry": REJECT_VIEW },
        { "name": "rejectthrow", "entry": REJECT_THROW },
        { "name": "unset", "entry": UNSET },
        { "name": "secret", "entry": "secret/index.ts", "capabilities": { "plugins": true } },
        { "name": "sleeper", "entry": SLEEPER, "capabilities": { "storage": true }, "uses": { "napper": "^1.0.0" } },
        { "name": "napper", "entry": NAPPER, "provides": { "version": "1.0.0" } },
    ] })
}

pub const REACT: &str = "react";
const REACT_PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>React</title>
<link rel="icon" href="data:,">
<style>button { position: fixed; inset: 0 auto auto 0; width: 200px; height: 100px; }</style>
<script type="importmap">
{ "imports": {
  "react": "./react/react.js",
  "react/jsx-runtime": "./react/jsx-runtime.js",
  "react-dom": "./react/react-dom.js",
  "react-dom/client": "./react/react-dom-client.js"
} }
</script>
</head>
<body>
<div id="root"></div>
<script type="module">
import * as react from "react";
import * as runtime from "react/jsx-runtime";
import * as dom from "react-dom";
import * as client from "react-dom/client";
import * as scheduler from "./react/scheduler.js";

const modules = {
  "react": react,
  "react/jsx-runtime": runtime,
  "react-dom": dom,
  "react-dom/client": client,
  "scheduler": scheduler,
};
let put;
const Counter = () => {
  const [count, setCount] = react.useState(0);
  const { pending } = dom.useFormStatus();
  put = setCount;
  return runtime.jsx("button", {
    type: "button",
    onClick: () => setCount(count + 1),
    children: `count ${count} pending ${pending}`,
  });
};
globalThis.shown = () => document.querySelector("button")?.textContent ?? null;
globalThis.putAtOnce = (count) => {
  dom.flushSync(() => put(count));
  return shown();
};
globalThis.names = Object.fromEntries(
  Object.entries(modules).map(([name, module]) => [
    name,
    { exports: Object.keys(module), own: Object.keys(module.default) },
  ]),
);
client.createRoot(document.getElementById("root")).render(runtime.jsx(Counter, {}));
</script>
</body>
</html>
"#;

impl Deployment {
    pub fn write(repository: &Path) -> Result<Self, String> {
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let deployment = Self {
            directory,
            demo: repository.join("plugins/demo"),
        };
        let fixtures = deployment.marketplace(MARKETPLACE);
        let files: [(&str, Vec<u8>); 30] = [
            (".tx/config.json", listed().to_string().into_bytes()),
            ("board/index.ts", BOARD.into()),
            ("board/lib.ts", LIB.into()),
            ("board/red.png", red()?),
            (DRAWN, DRAWN_PLUGIN.into()),
            (EDGED, EDGED_PLUGIN.into()),
            (SEATED, SEATED_PLUGIN.into()),
            ("drawn/red.png", red()?),
            (SIZING, SIZED.into()),
            ("sizing/held.png", held()?),
            ("crash/index.ts", CRASH.into()),
            ("separated/index.ts", SEPARATED.into()),
            ("separated/lib.ts", SEPARATED_LIB.into()),
            ("spin/index.ts", SPIN.into()),
            ("turning/index.ts", TURNING.into()),
            ("probe/index.ts", PROBE.into()),
            (RELOAD, reload(1).into_bytes()),
            ("huge/index.ts", HUGE.into()),
            ("huge/within.svg", padded(0)?),
            ("huge/past.svg", padded(1)?),
            ("away/index.ts", AWAY.into()),
            ("astray/index.ts", ASTRAY.into()),
            (REJECT_START, REJECTED_START.into()),
            (REJECT_KEY, REJECTED_KEY.into()),
            (REJECT_VIEW, REJECTED_VIEW.into()),
            (REJECT_THROW, REJECTED_THROW.into()),
            (UNSET, UNSET_OPTIONS.into()),
            ("secret/index.ts", ANCIENT.into()),
            (SLEEPER, SLEEPING.into()),
            (NAPPER, NAPPING.into()),
        ];
        for (name, bytes) in files {
            write(&fixtures.join(name), &bytes)?;
        }
        let elsewhere = deployment.marketplace(ELSEWHERE);
        let arrived: [(&str, Vec<u8>); 4] = [
            ("index.ts", ARRIVED.into()),
            ("lib.ts", "export const word = \"elsewhere\";\n".into()),
            ("red.png", red()?),
            ("far.png", red()?),
        ];
        for (name, bytes) in arrived {
            write(&elsewhere.join(name), &bytes)?;
        }
        let old = deployment.marketplace(OLD);
        let declared = json!({ "tx": ">=99.0.0", "plugins": [
            { "name": "ancient", "entry": "index.ts", "home": true },
        ] });
        write(
            &old.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&old.join("index.ts"), ANCIENT.as_bytes())?;
        write(
            &deployment.marketplace(BROKEN).join(".tx/config.json"),
            b"[]",
        )?;
        let launch = deployment.marketplace(LAUNCH);
        let claims = json!({ "plugins": [
            { "name": "counter", "entry": "counter/index.ts", "home": true },
        ] });
        write(
            &launch.join(".tx/config.json"),
            claims.to_string().as_bytes(),
        )?;
        write(&launch.join("counter/index.ts"), COUNTER.as_bytes())?;
        deployment.provide()?;
        deployment.point()?;
        deployment.select()?;
        deployment.paste()?;
        deployment.chain()?;
        deployment.demonstrate(&deployment.demo)?;
        deployment.stops()?;
        deployment.vendor(&repository.join("plugins/web/react"))?;
        deployment.offer(&[])?;
        Ok(deployment)
    }

    fn provide(&self) -> Result<(), String> {
        let provided = self.marketplace(PROVIDED);
        let declared = json!({ "plugins": [
            { "name": "words", "entry": "words.ts", "provides": { "version": "1.2.0" }, "capabilities": { "plugins": true } },
            { "name": "phrases", "entry": "phrases.ts", "provides": { "version": "1.0.0" }, "uses": { "words": "^1.0.0" } },
            { "name": "wordy", "entry": "wordy.ts", "uses": { "words": "^1.0.0", "phrases": "^1.0.0" } },
        ] });
        write(
            &provided.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&provided.join("words.ts"), WORDS.as_bytes())?;
        write(&provided.join("phrases.ts"), PHRASES.as_bytes())?;
        write(&provided.join("wordy.ts"), WORDY.as_bytes())?;
        Ok(())
    }

    fn vendor(&self, source: &Path) -> Result<(), String> {
        let unreadable = |error: io::Error| format!("cannot read {}: {error}", source.display());
        for entry in fs::read_dir(source).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            let bytes = fs::read(entry.path()).map_err(unreadable)?;
            write(
                &self
                    .marketplace(REACT)
                    .join("react")
                    .join(entry.file_name()),
                &bytes,
            )?;
        }
        write(
            &self.marketplace(REACT).join("index.html"),
            REACT_PAGE.as_bytes(),
        )
    }

    fn stops(&self) -> Result<(), String> {
        let stops = self.marketplace(STOPS);
        let declared = json!({ "plugins": [
            { "name": "saver", "entry": "saver.ts", "capabilities": { "storage": true, "plugins": true } },
            { "name": "busy", "entry": "busy.ts", "capabilities": { "storage": true }, "uses": { "keeper": "^1.0.0" } },
            { "name": "keeper", "entry": "keeper.ts", "provides": { "version": "1.0.0" } },
            { "name": "slow", "entry": "slow.ts", "provides": { "version": "1.0.0" } },
            { "name": "caller", "entry": "caller.ts", "capabilities": { "storage": true }, "uses": { "slow": "^1.0.0" } },
            { "name": "watcher", "entry": "watcher.ts", "capabilities": { "plugins": true } },
            { "name": "holder", "entry": "holder.ts", "capabilities": { "storage": true } },
        ] });
        let files = [
            (".tx/config.json", declared.to_string()),
            ("saver.ts", SAVER.to_owned()),
            ("busy.ts", format!("{SPINNER}{BUSY}")),
            ("keeper.ts", KEEPER.to_owned()),
            ("slow.ts", SLOW.to_owned()),
            ("caller.ts", CALLER.to_owned()),
            ("watcher.ts", format!("{SPINNER}{WATCHER}")),
            ("holder.ts", format!("{SPINNER}{HOLDER}")),
        ];
        for (name, text) in files {
            write(&stops.join(name), text.as_bytes())?;
        }
        Ok(())
    }

    pub fn page(&self) -> Result<(), String> {
        let paged = self.marketplace(PAGED);
        let declared = json!({ "plugins": [
            { "name": "clock", "web": "clock.ts", "provides": { "version": "1.0.0" } },
            { "name": "opener", "entry": "opener.ts", "uses": { "clock": "^1.0.0" }, "capabilities": { "plugins": true } },
        ] });
        write(
            &paged.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&paged.join("opener.ts"), PAGED_PLUGIN.as_bytes())
    }

    fn point(&self) -> Result<(), String> {
        let pointed = self.marketplace(POINTED);
        let declared = json!({ "plugins": [
            { "name": "pointed", "entry": "index.ts", "capabilities": { "clipboard": true, "plugins": true } },
        ] });
        write(
            &pointed.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&pointed.join("index.ts"), POINTED_PLUGIN.as_bytes())
    }

    fn select(&self) -> Result<(), String> {
        let selected = self.marketplace(SELECTED);
        let declared = json!({ "plugins": [
            { "name": "selected", "entry": "index.ts", "capabilities": { "clipboard": true } },
        ] });
        write(
            &selected.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&selected.join("index.ts"), SELECTED_PLUGIN.as_bytes())
    }

    fn paste(&self) -> Result<(), String> {
        let pasted = self.marketplace(PASTED);
        let declared = json!({ "plugins": [
            { "name": "pasted", "entry": "index.ts", "capabilities": { "clipboard": true, "plugins": true } },
            { "name": "unpasted", "entry": "unpasted.ts" },
        ] });
        write(
            &pasted.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&pasted.join("index.ts"), PASTED_PLUGIN.as_bytes())?;
        write(&pasted.join("unpasted.ts"), UNPASTED_PLUGIN.as_bytes())
    }

    fn chain(&self) -> Result<(), String> {
        let chained = self.marketplace(CHAINED);
        let declared = json!({ "plugins": [
            { "name": "chained", "entry": "index.ts", "capabilities": { "plugins": true } },
        ] });
        write(
            &chained.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        write(&chained.join("index.ts"), CHAINING.as_bytes())
    }

    fn demonstrate(&self, source: &Path) -> Result<(), String> {
        let demo = self.marketplace(DEMO);
        write(
            &demo.join(".tx/config.json"),
            json!({ "plugins": [
                { "name": "demo", "entry": "index.ts" },
                { "name": "idle", "entry": "idle.ts" },
            ] })
            .to_string()
            .as_bytes(),
        )?;
        for module in DEMO_MODULES {
            let bytes = fs::read(source.join(module)).map_err(|error| error.to_string())?;
            write(&demo.join(module), &bytes)?;
        }
        for asset in fs::read_dir(source.join("assets")).map_err(|error| error.to_string())? {
            let asset = asset.map_err(|error| error.to_string())?.path();
            let bytes = fs::read(&asset).map_err(|error| error.to_string())?;
            let name = asset.file_name().unwrap_or_default();
            write(&demo.join("assets").join(name), &bytes)?;
        }
        let showcase = self.marketplace(SHOWCASE);
        for name in [
            ".tx/config.json",
            "launcher.ts",
            "index.ts",
            "dialogs.ts",
            "grid.ts",
            "drawing.ts",
            "images.ts",
            "pointer.ts",
            "links.ts",
            "paste.ts",
            "timer.ts",
            "storage.ts",
            "stream.ts",
            "sound.ts",
            "words.ts",
            "wordcount.ts",
            "request.ts",
            "serve.ts",
            "installed.ts",
            "idle.ts",
            "assets/disc.png",
        ] {
            let bytes = fs::read(source.join(name)).map_err(|error| error.to_string())?;
            write(&showcase.join(name), &bytes)?;
        }
        Ok(())
    }

    pub fn grant(&self, origin: &str) -> Result<(), String> {
        let granted = self.marketplace(GRANTED);
        let manifest = json!({ "plugins": [
            {
                "name": "granted",
                "entry": "index.ts",
                "capabilities": { "fetch": [origin], "exec": ["printf"], "storage": {"value": 128, "total": 512}, "audio": true },
            },
            { "name": "twin", "entry": "index.ts", "capabilities": { "storage": true } },
        ] });
        write(
            &granted.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        let plugin = GRANTED_PLUGIN
            .replace("ORIGIN", origin)
            .replace("ECHO", crate::server::ECHO)
            .replace("BOUNCE", crate::server::BOUNCE);
        write(&granted.join("index.ts"), plugin.as_bytes())
    }

    pub fn argue(&self) -> Result<(), String> {
        let argued = self.marketplace(ARGUED);
        let manifest = json!({ "plugins": [
            { "name": "argued", "entry": "index.ts", "capabilities": { "browse": true, "clipboard": true } },
            { "name": "unargued", "entry": "index.ts", "capabilities": { "clipboard": true } },
            { "name": "opener", "entry": "opener.ts", "home": true, "capabilities": { "plugins": true } },
        ] });
        write(
            &argued.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        write(&argued.join("index.ts"), ARGUED_PLUGIN.as_bytes())?;
        write(&argued.join("opener.ts"), OPENER.as_bytes())
    }

    pub fn audible(&self) -> Result<(), String> {
        let audible = self.marketplace(AUDIBLE);
        let manifest = json!({ "plugins": [
            { "name": "audible", "entry": "index.ts", "capabilities": { "audio": true } },
            { "name": "inaudible", "entry": "inaudible.ts" },
        ] });
        write(
            &audible.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        write(&audible.join("index.ts"), AUDIBLE_PLUGIN.as_bytes())?;
        write(&audible.join("inaudible.ts"), INAUDIBLE_PLUGIN.as_bytes())
    }

    pub fn stream(&self, origin: &str, other: &str) -> Result<(), String> {
        let streamed = self.marketplace(STREAMED);
        let manifest = json!({ "plugins": [
            { "name": "streamer", "entry": "index.ts", "capabilities": { "fetch": [origin, other, "http://127.0.0.1"] } },
            { "name": "unstreamed", "entry": "unstreamed.ts" },
        ] });
        write(
            &streamed.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        let base = format!("{origin}/");
        let plugin = STREAMER
            .replace("ORIGIN", &base)
            .replace("OTHER", &format!("{other}/"))
            .replace("SLOW", crate::server::SLOW.trim_start_matches('/'))
            .replace("SILENT", crate::server::SILENT.trim_start_matches('/'))
            .replace("FLOOD", crate::server::FLOOD.trim_start_matches('/'))
            .replace("WHOLE", crate::server::WHOLE.trim_start_matches('/'))
            .replace("TORN", crate::server::TORN.trim_start_matches('/'))
            .replace("TINY", crate::server::TINY.trim_start_matches('/'))
            .replace("DROPPED", crate::server::DROPPED.trim_start_matches('/'))
            .replace("ECHO", crate::server::ECHO.trim_start_matches('/'))
            .replace("BOUNCE", crate::server::BOUNCE.trim_start_matches('/'))
            .replace("LEAVING", crate::server::LEAVING.trim_start_matches('/'))
            .replace("BURST", crate::server::BURST.trim_start_matches('/'))
            .replace("RELEASE", crate::server::RELEASE.trim_start_matches('/'));
        write(&streamed.join("index.ts"), plugin.as_bytes())?;
        write(
            &streamed.join("unstreamed.ts"),
            UNSTREAMED.replace("ORIGIN", &base).as_bytes(),
        )?;
        let demo = self.marketplace(DEMO_STREAM);
        let declared = json!({ "plugins": [
            { "name": "streamdemo", "entry": "index.ts", "capabilities": { "fetch": [origin] } },
        ] });
        write(
            &demo.join(".tx/config.json"),
            declared.to_string().as_bytes(),
        )?;
        let served = format!("{origin}{}", crate::server::DEMO);
        for module in DEMO_MODULES {
            let text =
                fs::read_to_string(self.demo.join(module)).map_err(|error| error.to_string())?;
            write(
                &demo.join(module),
                text.replace(DEMO_SOURCE, &served).as_bytes(),
            )?;
        }
        Ok(())
    }

    pub fn link(&self, origin: &str) -> Result<(), String> {
        let linked = self.marketplace(LINKED);
        let manifest = json!({ "plugins": [
            { "name": "linked", "entry": "index.ts" },
            { "name": "linker", "entry": "linker.ts", "provides": { "version": "1.0.0" } },
            { "name": "linking", "entry": "linking.ts", "uses": { "linker": "^1.0.0" } },
        ] });
        let placed = |text: &str| {
            text.replace("ORIGIN", origin)
                .replace("OPENED", crate::server::OPENED)
        };
        let files: [(&str, Vec<u8>); 5] = [
            (".tx/config.json", manifest.to_string().into_bytes()),
            ("index.ts", placed(LINKED_PLUGIN).into_bytes()),
            ("linker.ts", placed(LINKER).into_bytes()),
            ("linking.ts", LINKING.into()),
            ("red.png", red()?),
        ];
        for (name, bytes) in files {
            write(&linked.join(name), &bytes)?;
        }
        Ok(())
    }

    pub fn anywhere(&self, origin: &str, other: &str) -> Result<(), String> {
        let anywhere = self.marketplace(ANYWHERE);
        let manifest = json!({ "plugins": [
            { "name": "anywhere", "entry": "index.ts", "capabilities": { "fetch": true } },
        ] });
        write(
            &anywhere.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        let plugin = ANYWHERE_PLUGIN
            .replace("ORIGIN", &format!("{origin}/"))
            .replace("OTHER", &format!("{other}/"))
            .replace("ECHO", crate::server::ECHO.trim_start_matches('/'))
            .replace("BOUNCE", crate::server::BOUNCE.trim_start_matches('/'));
        write(&anywhere.join("index.ts"), plugin.as_bytes())
    }

    pub fn responding(&self, origin: &str) -> Result<(), String> {
        let responding = self.marketplace(RESPONDING);
        let manifest = json!({ "plugins": [
            { "name": "responding", "entry": "index.ts", "capabilities": { "fetch": [origin], "response": 5 } },
        ] });
        write(
            &responding.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        let plugin = RESPONDING_PLUGIN
            .replace("ORIGIN", &format!("{origin}/"))
            .replace("LARGER", crate::server::LARGER.trim_start_matches('/'))
            .replace("LARGE", crate::server::LARGE.trim_start_matches('/'));
        write(&responding.join("index.ts"), plugin.as_bytes())
    }

    pub fn browse(&self, origin: &str) -> Result<(), String> {
        let browsing = self.marketplace(BROWSING);
        let manifest = json!({ "plugins": [
            { "name": "browsing", "entry": "index.ts", "capabilities": { "browse": true } },
            { "name": "unbrowsing", "entry": "index.ts" },
        ] });
        let table = serde_json::Value::from(addresses::addresses()).to_string();
        let plugin = BROWSING_PLUGIN
            .replace("ORIGIN", origin)
            .replace("OPENED", crate::server::OPENED)
            .replace("TABLE", &table);
        write(
            &browsing.join(".tx/config.json"),
            manifest.to_string().as_bytes(),
        )?;
        write(&browsing.join("index.ts"), plugin.as_bytes())
    }

    pub fn picture(&self, origins: &Origins<'_>) -> Result<(), String> {
        let pictures = self.marketplace(PICTURES);
        let manifest = json!({ "plugins": [
            {
                "name": "pictures",
                "entry": "index.ts",
                "capabilities": { "images": [origins.first, origins.second, origins.stranger] },
            },
            { "name": "slowed", "entry": "slowed.ts", "capabilities": { "images": [origins.first] } },
            { "name": "framer", "entry": "framer.ts", "provides": { "version": "1.0.0" } },
            {
                "name": "framed",
                "entry": "framed.ts",
                "uses": { "framer": "^1.0.0" },
                "capabilities": { "images": [origins.first] },
            },
            { "name": "covered", "entry": "covered.ts", "capabilities": { "images": [origins.first] } },
        ] });
        let placed = |text: &str| {
            text.replace("FIRST", origins.first)
                .replace("SECOND", origins.second)
                .replace("STRANGER", origins.stranger)
                .replace("UNDECLARED", origins.undeclared)
                .replace("PLAIN", origins.plain)
        };
        let files = [
            (".tx/config.json", manifest.to_string()),
            ("index.ts", placed(PICTURED)),
            ("slowed.ts", placed(SLOWED)),
            ("framer.ts", placed(FRAMER)),
            ("framed.ts", placed(FRAMED)),
            ("covered.ts", placed(COVERED)),
        ];
        for (name, text) in files {
            write(&pictures.join(name), text.as_bytes())?;
        }
        Ok(())
    }

    pub fn offer_only(&self, offered: &[&str]) -> Result<(), String> {
        write(
            &self.root().join("_index.json"),
            json!({ "marketplaces": offered, "exporter": "tx marketplace export" })
                .to_string()
                .as_bytes(),
        )
    }

    pub fn offer(&self, added: &[&str]) -> Result<(), String> {
        let mut offered = vec![OLD, BROKEN, MARKETPLACE, DEMO];
        offered.extend_from_slice(added);
        write(
            &self.root().join("_index.json"),
            json!({ "marketplaces": offered, "exporter": "tx marketplace export" })
                .to_string()
                .as_bytes(),
        )
    }

    pub fn root(&self) -> PathBuf {
        self.directory.path().to_path_buf()
    }

    pub fn marketplace(&self, name: &str) -> PathBuf {
        self.root().join(name)
    }

    pub fn rewrite(&self, name: &str, text: &str) -> Result<(), String> {
        write(&self.marketplace(MARKETPLACE).join(name), text.as_bytes())
    }
}
