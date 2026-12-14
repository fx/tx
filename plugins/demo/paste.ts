const shownLines = 4;

let last = "";
let focused = true;

const characters = (text: string): number => [...text].length;

const lines = (text: string): number => {
  if (text === "") {
    return 0;
  }
  return text.split("\n").length;
};

const shown = (): Node[] => {
  if (last === "") {
    return [{ type: "text", text: "nothing pasted yet", variable: "muted" }];
  }
  return last
    .split("\n")
    .slice(0, shownLines)
    .map((line): TextNode => ({ type: "text", text: line.split("\t").join("  ") }));
};

const target = (): string => {
  if (focused) {
    return "the input takes a paste";
  }
  return "the screen takes a paste";
};

export const pasteView = (): Node[] => [
  {
    type: "row",
    gap: 2,
    children: [
      {
        type: "box",
        title: "pasted",
        grow: true,
        children: [
          { type: "text", text: `characters ${characters(last)}, lines ${lines(last)}` },
          ...shown(),
        ],
      },
      {
        type: "input",
        id: "paste-input",
        request: { message: "Input" },
        focus: focused,
        width: 28,
      },
    ],
  },
  { type: "text", text: target(), variable: "muted" },
  { type: "text", text: "Ctrl+V paste   F2 move focus   Tab tasks", variable: "chrome" },
];

export const pasteKey = (pressed: Key): void => {
  if (pressed.key === "f2") {
    focused = !focused;
  }
};

export const pasted = (text: string): void => {
  last = text;
};
