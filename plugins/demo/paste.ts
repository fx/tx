const inputWidth = 28;
const gapAndBorders = 4;
const besideInput = inputWidth + gapAndBorders;
const aroundRows = 8;
const wideFrom = 0x2e_80;

let last = "";
let focused = true;
let top = 0;

const characters = (text: string): number => [...text].length;

const lines = (): string[] => {
  if (last === "") {
    return [];
  }
  return last.split("\n");
};

const cells = (character: string): number => {
  if ((character.codePointAt(0) ?? 0) >= wideFrom) {
    return 2;
  }
  return 1;
};

const wrapped = (line: string, width: number): string[] => {
  const rows: string[] = [];
  let row = "";
  let used = 0;
  for (const character of line.split("\t").join("  ")) {
    const needed = cells(character);
    if (used + needed > width && row !== "") {
      rows.push(row);
      row = "";
      used = 0;
    }
    row += character;
    used += needed;
  }
  rows.push(row);
  return rows;
};

interface Window {
  readonly rows: string[];
  readonly below: number;
}

const windowed = (size: Size): Window => {
  const height = Math.max(1, size.rows - aroundRows);
  const width = Math.max(1, size.columns - besideInput);
  const all = lines();
  const rows: string[] = [];
  let whole = 0;
  for (const line of all.slice(top)) {
    const parts = wrapped(line, width);
    if (rows.length + parts.length > height) {
      if (rows.length === 0) {
        rows.push(...parts.slice(0, height));
      }
      break;
    }
    rows.push(...parts);
    whole += 1;
  }
  return { rows, below: all.length - top - whole };
};

const shown = (size: Size): Node[] => {
  if (last === "") {
    return [{ type: "text", text: "nothing pasted yet", variable: "muted" }];
  }
  const window = windowed(size);
  return [
    { type: "text", text: `${top} above, ${window.below} below`, variable: "muted" },
    ...window.rows.map((row): TextNode => ({ type: "text", text: row })),
  ];
};

const target = (): string => {
  if (focused) {
    return "the input takes a paste";
  }
  return "the screen takes a paste";
};

export const pasteView = (size: Size): Node[] => [
  {
    type: "row",
    gap: 2,
    children: [
      {
        type: "box",
        title: "pasted",
        grow: true,
        children: [
          { type: "text", text: `characters ${characters(last)}, lines ${lines().length}` },
          ...shown(size),
        ],
      },
      {
        type: "input",
        id: "paste-input",
        request: { message: "Input" },
        focus: focused,
        width: inputWidth,
      },
    ],
  },
  { type: "text", text: target(), variable: "muted" },
  {
    type: "text",
    text: "Ctrl+V paste   Up/Down scroll   F2 move focus   Tab timer",
    variable: "chrome",
  },
];

export const pasteKey = (pressed: Key): void => {
  if (pressed.key === "f2") {
    focused = !focused;
  }
  if (pressed.key === "up") {
    top = Math.max(top - 1, 0);
  }
  if (pressed.key === "down") {
    top = Math.max(Math.min(top + 1, lines().length - 1), 0);
  }
};

export const pasted = (text: string): void => {
  last = text;
  top = 0;
};
