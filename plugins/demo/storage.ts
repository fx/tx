let written = 0;
let shown = "nothing yet";

const latest = (): string => `notes/${written}`;

const reason = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

const described = (value: unknown): string => {
  if (value === undefined) {
    return `${latest()} is empty`;
  }
  return JSON.stringify(value);
};

const report = (label: string, work: Promise<string>): void => {
  work.then(
    (text) => {
      shown = `${label}: ${text}`;
    },
    (error: unknown) => {
      shown = `${label} failed: ${reason(error)}`;
    },
  );
};

const keys = (listed: readonly string[]): string => {
  if (listed.length === 0) {
    return "no keys";
  }
  return listed.join(", ");
};

export const storageView = (): Node[] => [
  {
    type: "box",
    title: "storage",
    children: [
      { type: "text", text: `last note: ${latest()}`, variable: "muted" },
      { type: "text", text: shown },
    ],
  },
  {
    type: "text",
    text: "w write   r read   l list   p list notes/   d remove   Tab stream",
    variable: "chrome",
  },
];

export const storageKey = (pressed: Key): void => {
  if (pressed.key === "w") {
    written += 1;
    const key = latest();
    report(
      "write",
      tx.storage.write(key, { note: written, words: ["kept", "between", "runs"] }).then(() => key),
    );
  }
  if (pressed.key === "r") {
    report("read", tx.storage.read(latest()).then(described));
  }
  if (pressed.key === "l") {
    report("list", tx.storage.list().then(keys));
  }
  if (pressed.key === "p") {
    report("list notes/", tx.storage.list("notes/").then(keys));
  }
  if (pressed.key === "d") {
    const key = latest();
    report(
      "remove",
      tx.storage.remove(key).then(() => key),
    );
  }
};
