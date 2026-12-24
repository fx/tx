const PAUSE = 50;
const ROWS = 40;
const COLUMNS = 16;
const DIGITS = 3;

let polls = 0;
let noted = 0;
let pressed = 0;
let keeping = true;
let kept: Node | undefined;

const frozen = <T>(value: T): T => {
  if (typeof value === "object" && value !== null) {
    for (const held of Object.values(value)) {
      frozen(held);
    }
    Object.freeze(value);
  }
  return value;
};

const poll = (): Promise<void> =>
  tx.sleep(PAUSE).then(() => {
    polls += 1;
    poll();
  });

const cell = (row: number, column: number): Node => ({
  type: "text",
  text: String(row * COLUMNS + column).padStart(DIGITS, "0"),
  variable: "muted",
});

const line = (row: number): Node => ({
  type: "row",
  gap: 1,
  children: Array.from({ length: COLUMNS }, (_, column) => cell(row, column)),
});

const mode = (): string => {
  if (keeping) {
    return "keeping: view returns the description it returned before";
  }
  return "rebuilding: view returns a new description each time";
};

const tally = (): string => {
  if (pressed === 0) {
    return "no key pressed yet";
  }
  return `${noted} polls before key ${pressed}`;
};

const content = (): Node => ({
  type: "col",
  children: [
    { type: "text", text: mode(), variable: "strong" },
    { type: "text", text: tally() },
    { type: "text", text: "k keep or rebuild   any other key count again", variable: "chrome" },
    { type: "box", title: "cells", children: Array.from({ length: ROWS }, (_, row) => line(row)) },
  ],
});

poll();

tx.mount({
  view: () => {
    if (!keeping) {
      return content();
    }
    kept ??= frozen(content());
    return kept;
  },
  key: ({ key }: Key) => {
    if (key === "k") {
      keeping = !keeping;
    }
    noted = polls;
    pressed += 1;
    kept = undefined;
  },
});
