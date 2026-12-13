interface Scenario {
  readonly id: string;
  readonly label: string;
  readonly node?: (id: string) => Node;
  readonly ask?: () => Promise<string>;
}

const text = (name: string, message: string, initialValue?: string): TextField => {
  if (initialValue === undefined) {
    return { type: "text", name, message };
  }
  return { type: "text", name, message, initialValue };
};

const labelled = (labels: readonly string[]): SelectOption<string>[] =>
  labels.map((label) => ({ label, value: label }));

const branches: SelectRequest<string> = {
  message: "Which branch?",
  options: labelled([
    "main",
    "release/0.9-with-a-long-name-for-its",
    "release/1.4",
    "release/1.5",
    "release/1.6",
    "release/2.0-rc",
    "release/2.1",
    "release/2.2",
    "release/3.0",
    "release/3.1",
    ...Array.from({ length: 20 }, (_, index) => `feature/${index + 1}`),
  ]),
};

const clone: SelectRequest<string> = {
  message: "Clone from",
  options: [
    { label: "fx/tx", value: "fx/tx" },
    { label: "fx/ux", value: "fx/ux" },
    {
      label: "Other…",
      value: "other",
      fields: [text("owner", "Owner"), text("repository", "Repository", "tx")],
    },
  ],
};

const remotes = (expand: "enter" | "tab"): SelectRequest<string> => ({
  message: "Remote",
  expand,
  options: [
    {
      label: "origin",
      value: "origin",
      dialog: {
        message: "Branch",
        options: [
          ...labelled(["main", "dev"]),
          {
            label: "Other…",
            value: "other",
            fields: [text("first", "First"), text("second", "Second")],
          },
        ],
      },
    },
    {
      label: "upstream",
      value: "upstream",
      dialog: {
        message: "Line",
        options: [
          {
            label: "release-candidates-of-the-next-version",
            value: "release",
            dialog: {
              message: "Version",
              options: labelled(["1.4.0-release-candidate-one", "1.5.0-release-candidate-two"]),
            },
          },
        ],
      },
    },
    { label: "tag", value: "tag", dialog: text("tag", "Tag name") },
    { label: "none", value: "none" },
  ],
});

const hosts: SelectRequest<string> = {
  message: "Which hosts?",
  multiple: true,
  options: [
    ...labelled(["alpha"]),
    { label: "beta", value: "beta", selected: true },
    ...labelled(["gamma", "delta"]),
    {
      label: "edge",
      value: "edge",
      dialog: {
        message: "Edge hosts",
        multiple: true,
        options: labelled(["edge-1", "edge-2", "edge-3"]),
      },
    },
  ],
};

const table: SelectRequest<string> = {
  message: "Branches",
  headers: ["name", "age", "author"],
  filter: "always",
  options: [
    { cells: ["main", "2d", "ada"], value: "main" },
    { cells: ["release/1.4", "3w", "grace"], value: "release/1.4" },
    { cells: ["feature/columns", "1h", "linus"], value: "feature/columns" },
    {
      cells: ["topic", "-", "-"],
      value: "topic",
      dialog: { message: "Topic", options: labelled(["dialogs", "themes"]) },
    },
  ],
};

const quiet: SelectRequest<string> = {
  message: "No key hints",
  options: [
    ...labelled(["one", "two"]),
    { label: "Other…", value: "other", fields: [text("name", "Name")] },
  ],
};

const select =
  (request: SelectRequest<string>, keyHints = true) =>
  (id: string): Node => ({
    type: "select",
    id,
    request,
    focus: true,
    keyHints,
  });

const input =
  (request: InputRequest, keyHints = true) =>
  (id: string): Node => ({
    type: "input",
    id,
    request,
    focus: true,
    keyHints,
  });

const refused = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

const answered = (member: string, answer: unknown): string => {
  if (answer === undefined) {
    return `${member}: cancelled`;
  }
  return `${member}: ${JSON.stringify(answer)}`;
};

const scenarios: readonly Scenario[] = [
  { id: "branches", label: "pick a branch", node: select(branches) },
  { id: "clone", label: "provide a value", node: select(clone) },
  { id: "columns", label: "browse columns", node: select(remotes("enter")) },
  { id: "tab", label: "open with Tab", node: select(remotes("tab")) },
  { id: "hosts", label: "tick hosts", node: select(hosts) },
  { id: "table", label: "a table of cells", node: select(table) },
  { id: "name", label: "type a name", node: input({ message: "Name", initialValue: "tx" }) },
  { id: "quiet-select", label: "select without hints", node: select(quiet, false) },
  { id: "quiet-input", label: "input without hints", node: input({ message: "Quiet" }, false) },
  {
    id: "ask-select",
    label: "ask with tx.select",
    ask: async () => {
      const chosen = await tx.select({
        message: "Pick a colour",
        options: labelled(["red", "green", "blue"]),
      });
      return answered("tx.select", chosen);
    },
  },
  {
    id: "ask-input",
    label: "ask with tx.input",
    ask: async () => {
      const typed = await tx.input({ message: "Commit message" });
      return answered("tx.input", typed);
    },
  },
  {
    id: "ask-twice",
    label: "ask twice at once",
    ask: async () => {
      const first = tx.input({ message: "First question" });
      const second = await tx
        .select({ message: "Second", options: labelled(["x"]) })
        .then(() => "answered", refused);
      const reply = await first;
      return `${second}; first: ${JSON.stringify(reply)}`;
    },
  },
  {
    id: "ask-invalid",
    label: "ask with no options",
    ask: async () => tx.select({ message: "Empty", options: [] }).then(() => "answered", refused),
  },
];

const list: SelectRequest<string> = {
  message: "Dialogs",
  options: scenarios.map((scenario) => ({ label: scenario.label, value: scenario.id })),
};

let round = 0;
let active: Scenario | undefined;
let outcome = "choose a scenario";

const said = (happened: NodeEvent): string => {
  if (happened.type === "cancel") {
    return `${happened.id}: cancelled`;
  }
  return `${happened.id}: ${JSON.stringify(happened.result)}`;
};

export const dialogsView = (): Node[] => {
  const shown = active?.node?.(`${active.id}-${round}`) ?? select(list)(`scenarios-${round}`);
  return [
    shown,
    { type: "text", text: outcome, variable: "muted" },
    { type: "text", text: "Esc back   Tab tasks", variable: "chrome" },
  ];
};

export const dialogsEvent = (happened: NodeEvent): boolean => {
  round += 1;
  if (active !== undefined) {
    outcome = said(happened);
    active = undefined;
    return true;
  }
  if (happened.type === "cancel") {
    return false;
  }
  const chosen = scenarios.find(
    (scenario) => scenario.id === (happened.result as SelectResult<string>).value,
  );
  if (chosen?.ask !== undefined) {
    outcome = "asking…";
    chosen.ask().then(
      (answer) => {
        outcome = answer;
      },
      (error: unknown) => {
        outcome = refused(error);
      },
    );
    return true;
  }
  active = chosen;
  return true;
};
