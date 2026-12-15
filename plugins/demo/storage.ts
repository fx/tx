const DRAFTED = ["kept", "between", "runs"];

let written = 0;
let shown = "nothing yet";
let draft: readonly string[] = [];
let restored = "no draft was restored";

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

const drafted = (): string => {
  if (draft.length === 0) {
    return "draft: empty, n adds a word";
  }
  return `draft: ${draft.join(" ")}`;
};

export const restoreDraft = (): void => {
  tx.storage.read("draft").then(
    (value) => {
      if (typeof value === "string" && value.length > 0) {
        draft = value.split(" ");
        restored = "restored the draft saved when tx last stopped";
      }
    },
    (error: unknown) => {
      restored = `draft not restored: ${reason(error)}`;
    },
  );
};

export const saveDraft = async (): Promise<void> => {
  if (draft.length > 0) {
    await tx.storage.write("draft", draft.join(" "));
  }
};

export const storageView = (): Node[] => [
  {
    type: "box",
    title: "storage",
    children: [
      { type: "text", text: `last note: ${latest()}`, variable: "muted" },
      { type: "text", text: shown },
      { type: "text", text: drafted() },
      { type: "text", text: restored, variable: "muted" },
    ],
  },
  {
    type: "text",
    text: "w write  r read  l list  p list notes/  d remove  n draft  Tab stream",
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
  if (pressed.key === "n") {
    draft = [...draft, DRAFTED[draft.length % DRAFTED.length] ?? "word"];
  }
  if (pressed.key === "d") {
    const key = latest();
    report(
      "remove",
      tx.storage.remove(key).then(() => key),
    );
  }
};
