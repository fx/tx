const items = ["alpha", "beta", "gamma"];
const pinned = new Set<number>();

let chosen = 0;
let opened = "none";
let helping = false;
let pointed = false;
let heard = "-";

const pin = (index: number): TextNode => {
  if (pinned.has(index)) {
    return { type: "text", text: " pinned ", bg: "#166534", round: true, click: `pin:${index}` };
  }
  return { type: "text", text: " pin ", variable: "muted", round: true, click: `pin:${index}` };
};

const item = (name: string, index: number): RowNode => {
  const children: Node[] = [{ type: "text", text: name, grow: true }, pin(index)];
  if (index === chosen) {
    return {
      type: "row",
      gap: 1,
      variable: "cursor",
      click: `item:${index}`,
      children: [{ type: "text", text: ">" }, ...children],
    };
  }
  return {
    type: "row",
    gap: 1,
    click: `item:${index}`,
    children: [{ type: "text", text: " " }, ...children],
  };
};

const advice = (): Node[] => {
  if (helping) {
    return [
      { type: "text", text: "click a row to choose it, double click to open it" },
      { type: "text", text: "pin pins a row, clear starts again, the wheel chooses" },
    ];
  }
  return [{ type: "text", text: "point here, click, or press h", variable: "muted" }];
};

const choose = (index: number): void => {
  chosen = index;
};

const move = (rows: number): void => {
  choose(Math.max(0, Math.min(chosen + rows, items.length - 1)));
};

const open = (index: number): void => {
  chosen = index;
  opened = items[index] ?? opened;
};

const toggle = (index: number): void => {
  if (pinned.has(index)) {
    pinned.delete(index);
  } else {
    pinned.add(index);
  }
};

const clear = (): void => {
  pinned.clear();
  opened = "none";
  chosen = 0;
};

const help = (): void => {
  helping = !helping;
};

const clicked = (id: string, count: number): void => {
  const [kind, at] = id.split(":");
  const index = Number(at);
  if (kind === "item" && count === 2) {
    open(index);
  } else if (kind === "item") {
    choose(index);
  }
  if (kind === "pin") {
    toggle(index);
  }
  if (kind === "clear") {
    clear();
  }
  if (kind === "help") {
    help();
  }
};

export const pointerView = (): Node[] => [
  {
    type: "box",
    title: "pointer",
    round: true,
    padX: 1,
    children: [
      { type: "col", wheel: "items", children: items.map(item) },
      { type: "rule" },
      {
        type: "row",
        gap: 2,
        children: [
          { type: "text", text: `opened ${opened}`, grow: true },
          { type: "text", text: " clear ", bg: "#374151", round: true, click: "clear" },
        ],
      },
      {
        type: "box",
        title: "help",
        hover: "help",
        click: "help",
        highlight: false,
        outline: pointed && "#7dd3fc",
        height: 4,
        children: advice(),
      },
      { type: "text", text: `heard ${heard}`, variable: "muted" },
    ],
  },
  {
    type: "text",
    text: "j/k choose  enter open  p pin  c clear  h help  Tab links",
    variable: "chrome",
  },
];

export const pointerKey = (pressed: Key): void => {
  if (pressed.key === "j" || pressed.key === "down") {
    move(1);
  }
  if (pressed.key === "k" || pressed.key === "up") {
    move(-1);
  }
  if (pressed.key === "enter") {
    open(chosen);
  }
  if (pressed.key === "p") {
    toggle(chosen);
  }
  if (pressed.key === "c") {
    clear();
  }
  if (pressed.key === "h") {
    help();
  }
};

export const pointerEvent = (happened: NodeEvent): void => {
  if (happened.type === "click") {
    heard = `click ${happened.id} x${happened.count}`;
    clicked(happened.id, happened.count);
  }
  if (happened.type === "enter") {
    heard = `enter ${happened.id}`;
    helping = true;
    pointed = true;
  }
  if (happened.type === "leave") {
    heard = `leave ${happened.id}`;
    helping = false;
    pointed = false;
  }
  if (happened.type === "wheel") {
    heard = `wheel ${happened.id} ${happened.rows}`;
    move(happened.rows);
  }
};
