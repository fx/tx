import { dialogsEvent, dialogsView } from "./dialogs.ts";
import { drawingView } from "./drawing.ts";
import { gridEvent, gridKey, gridView, printable } from "./grid.ts";
import { imagesView } from "./images.ts";
import { linksEvent, linksKey, linksView } from "./links.ts";
import { pasted, pasteKey, pasteView } from "./paste.ts";
import { pointerEvent, pointerKey, pointerView } from "./pointer.ts";
import { soundKey, soundView } from "./sound.ts";
import { restoreDraft, saveDraft, storageKey, storageView } from "./storage.ts";
import { streamKey, streamView } from "./stream.ts";
import { timerKey, timerView } from "./timer.ts";

interface Task {
  readonly label: string;
  done: boolean;
}

const tasks: Task[] = [
  { label: "describe a screen as a tree of nodes", done: true },
  { label: "lay it out in cells", done: true },
  { label: "measure 漢字 and emoji 🎉 as two cells", done: true },
  { label: "reload the plugin on screen", done: true },
  { label: "draw vector and raster images", done: true },
  { label: "resolve theme variables", done: true },
  { label: "run on the web", done: false },
];

const accent = "#7dd3fc";
const ok = "#86efac";
const track = "#374151";
const shade = "#1f2937";
const barTop = 150;
const barWidth = 44;
const tall = 120;
const short = 36;
const radius = 54;

let cursor = 0;
let status = "-";
const screens = [
  "tasks",
  "dialogs",
  "grid",
  "drawing",
  "pointer",
  "links",
  "paste",
  "timer",
  "storage",
  "stream",
  "images",
  "sound",
] as const;
let screen: (typeof screens)[number] = "tasks";

const finished = (): number => tasks.filter((task) => task.done).length;

const mark = (task: Task): TextNode => {
  if (task.done) {
    return { type: "text", text: "[x]" };
  }
  return { type: "text", text: "[ ]" };
};

const label = (task: Task): TextNode => ({ type: "text", text: task.label, grow: true });

const line = (task: Task, index: number): RowNode => {
  const children: Node[] = [mark(task), label(task)];
  if (index === cursor) {
    return {
      type: "row",
      gap: 1,
      variable: "cursor",
      children: [{ type: "text", text: ">" }, ...children],
    };
  }
  if (task.done) {
    return {
      type: "row",
      gap: 1,
      variable: "muted",
      children: [{ type: "text", text: " " }, ...children],
    };
  }
  return { type: "row", gap: 1, children: [{ type: "text", text: " " }, ...children] };
};

const fill = (task: Task, index: number): string => {
  if (index === cursor) {
    return accent;
  }
  if (task.done) {
    return ok;
  }
  return track;
};

const height = (task: Task): number => {
  if (task.done) {
    return tall;
  }
  return short;
};

const bar = (task: Task, index: number): string => {
  const x = 24 + index * barWidth;
  const y = barTop - height(task);
  return `<rect x="${x}" y="${y}" width="32" height="${height(task)}" rx="4" fill="${fill(task, index)}"/>`;
};

const chart = (): string => {
  const length = 2 * Math.PI * radius;
  const arc = (finished() / tasks.length) * length;
  return [
    '<svg xmlns="http://www.w3.org/2000/svg" width="520" height="180" viewBox="0 0 520 180">',
    `<line x1="16" y1="151" x2="336" y2="151" stroke="${track}" stroke-width="2"/>`,
    ...tasks.map(bar),
    `<circle cx="430" cy="90" r="${radius}" fill="none" stroke="${shade}" stroke-width="16"/>`,
    `<circle cx="430" cy="90" r="${radius}" fill="none" stroke="${ok}" stroke-width="16"`,
    ` stroke-linecap="round" stroke-dasharray="${arc} ${length}" transform="rotate(-90 430 90)"/>`,
    "</svg>",
  ].join("");
};

const tasksView = (size: Size): Node => ({
  type: "col",
  gap: 1,
  children: [
    { type: "box", title: "tasks", children: tasks.map(line) },
    {
      type: "row",
      gap: 2,
      children: [
        {
          type: "box",
          title: "progress (svg)",
          children: [{ type: "image", svg: chart(), width: 31, height: 5 }],
        },
        {
          type: "box",
          title: "asset (png)",
          children: [{ type: "image", src: "assets/disc.png", width: 10, height: 5 }],
        },
      ],
    },
    {
      type: "row",
      gap: 2,
      children: [
        { type: "text", text: `${finished()}/${tasks.length} done`, variable: "strong" },
        { type: "text", text: status, variable: "muted", grow: true },
        { type: "text", text: `${size.columns}x${size.rows}`, variable: "muted" },
      ],
    },
    { type: "text", text: "j/k move   space toggle   Tab dialogs", variable: "chrome" },
  ],
});

const view = (size: Size): Node => {
  if (screen === "dialogs") {
    return { type: "col", gap: 1, children: dialogsView() };
  }
  if (screen === "grid") {
    return { type: "col", gap: 1, children: gridView() };
  }
  if (screen === "drawing") {
    return { type: "col", gap: 1, children: drawingView() };
  }
  if (screen === "pointer") {
    return { type: "col", gap: 1, children: pointerView() };
  }
  if (screen === "links") {
    return { type: "col", gap: 1, children: linksView() };
  }
  if (screen === "paste") {
    return { type: "col", gap: 1, children: pasteView(size) };
  }
  if (screen === "timer") {
    return { type: "col", gap: 1, children: timerView() };
  }
  if (screen === "storage") {
    return { type: "col", gap: 1, children: storageView() };
  }
  if (screen === "stream") {
    return { type: "col", gap: 1, children: streamView(size) };
  }
  if (screen === "images") {
    return { type: "col", gap: 1, children: imagesView() };
  }
  if (screen === "sound") {
    return { type: "col", gap: 1, children: soundView() };
  }
  return tasksView(size);
};

const screenKeys: Partial<Record<(typeof screens)[number], (pressed: Key) => void>> = {
  grid: gridKey,
  pointer: pointerKey,
  links: linksKey,
  paste: pasteKey,
  timer: timerKey,
  storage: storageKey,
  stream: streamKey,
  sound: soundKey,
};

const key = (pressed: Key): void => {
  if (pressed.key === "tab") {
    screen = screens[(screens.indexOf(screen) + 1) % screens.length] ?? "tasks";
    return;
  }
  const keyed = screenKeys[screen];
  if (keyed !== undefined) {
    keyed(pressed);
    return;
  }
  if (screen === "dialogs" || screen === "drawing" || screen === "images") {
    return;
  }
  status = `key: ${pressed.key}`;
  if (pressed.key === "j" || pressed.key === "down") {
    cursor = Math.min(cursor + 1, tasks.length - 1);
  }
  if (pressed.key === "k" || pressed.key === "up") {
    cursor = Math.max(cursor - 1, 0);
  }
  const task = tasks[cursor];
  if (pressed.key === "space" && task !== undefined) {
    task.done = !task.done;
  }
};

const event = (happened: NodeEvent): void => {
  if (screen === "paste") {
    return;
  }
  if (happened.type !== "submit" && happened.type !== "cancel") {
    if (screen === "pointer") {
      pointerEvent(happened);
    }
    if (screen === "links") {
      linksEvent(happened);
    }
    return;
  }
  if (screen === "grid") {
    if (!gridEvent(happened)) {
      screen = "tasks";
    }
    return;
  }
  if (!dialogsEvent(happened)) {
    screen = "tasks";
  }
};

const open = (args: readonly string[]): void => {
  for (const name of screens) {
    if (name !== "tasks" && args.includes(name)) {
      screen = name;
    }
  }
};

const paste = (text: string): void => {
  if (screen === "paste") {
    pasted(text);
  }
};

const command = (invocation: Invocation): number | undefined => {
  if (invocation.args[0] !== "print") {
    invocation.open(invocation.args);
    return undefined;
  }
  const name = invocation.args[1] ?? "fleet";
  const content = printable.get(name);
  if (content === undefined) {
    invocation.err(`demo: no grid named ${name}; try ${[...printable.keys()].join(", ")}\n`);
    return 2;
  }
  if (invocation.args.includes("--colour")) {
    tx.grid.print({ ...content, colour: true });
  } else {
    tx.grid.print(content);
  }
  return undefined;
};

tx.mount({ view, key, event, open, paste });
tx.command(command);
tx.stopping(saveDraft);
restoreDraft();
