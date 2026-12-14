type State = "up" | "down" | "draining";

type Action = "connect" | "logs" | undefined;

interface Host {
  readonly name: string;
  readonly state: State;
  readonly load: string;
  readonly region: string;
}

interface Scenario {
  readonly id: string;
  readonly label: string;
  readonly node?: (id: string) => Node;
  readonly ask?: () => Promise<string>;
}

const hosts: readonly Host[] = [
  { name: "alpha", state: "up", load: "0.42", region: "eu-west" },
  { name: "beta", state: "down", load: "", region: "eu-west" },
  { name: "gamma", state: "up", load: "1.07", region: "us-east" },
  { name: "delta", state: "draining", load: "12.50", region: "ap-south" },
  { name: "漢字-edge", state: "up", load: "0.03", region: "ap-east" },
];

const roles: Readonly<Record<State, ThemeVariable>> = {
  up: "positive",
  down: "danger",
  draining: "caution",
};

const headers = ["host", "state", "load", "region"];

const cells = (host: Host): GridRow => [
  host.name,
  { text: host.state, variable: roles[host.state] },
  { text: host.load, align: "end" },
  host.region,
];

const down = hosts.filter((host) => host.state === "down").length;

const fleet: GridContent = {
  headers,
  rows: hosts.map(cells),
  summary: `${hosts.length} hosts, ${down} down`,
};

const tags: GridContent = {
  layout: "flow",
  rows: [
    ["build", "deploy", "lint"],
    ["release", "review"],
    ["test", "triage", "update", "watch"],
  ],
  summary: "9 tags",
};

const none: GridContent = {
  headers,
  rows: [],
  empty: "No hosts match.",
  summary: "0 hosts",
};

const actions = (host: Host): GridAction<Action>[] => {
  if (host.state === "down") {
    return [
      { label: "open logs", value: "logs" },
      { label: "acknowledge", value: undefined },
    ];
  }
  if (host.state === "draining") {
    return [];
  }
  return [
    { label: "connect", value: "connect" },
    { label: "open logs", value: "logs" },
  ];
};

const rows: GridSelectRequest<string, Action> = {
  message: "Fleet",
  headers,
  rows: hosts.map((host) => ({ cells: cells(host), value: host.name, actions: actions(host) })),
};

const refused = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

const written = (value: unknown): string => JSON.stringify(value) ?? "undefined";

const selected = (selection: GridSelection<string, Action>): string => {
  if ("action" in selection) {
    return `value=${written(selection.value)} action=${written(selection.action)}`;
  }
  return `value=${written(selection.value)}`;
};

const answered = (answer: GridSelection<string, Action> | undefined): string => {
  if (answer === undefined) {
    return "tx.grid.select: cancelled";
  }
  return `tx.grid.select: ${selected(answer)}`;
};

const scenarios: readonly Scenario[] = [
  { id: "table", label: "a table of hosts", node: () => ({ type: "grid", ...fleet }) },
  { id: "flow", label: "tags flowing across", node: () => ({ type: "grid", ...tags }) },
  { id: "empty", label: "an empty grid", node: () => ({ type: "grid", ...none }) },
  {
    id: "rows",
    label: "pick a host, then an action",
    node: (id) => ({ type: "grid-select", id, request: rows, focus: true }),
  },
  {
    id: "ask",
    label: "ask with tx.grid.select",
    ask: async () => answered(await tx.grid.select(rows)),
  },
  {
    id: "print",
    label: "print from the screen",
    ask: () => {
      try {
        tx.grid.print(fleet);
        return Promise.resolve("printed");
      } catch (error) {
        return Promise.resolve(refused(error));
      }
    },
  },
];

const list: SelectRequest<string> = {
  message: "Grid",
  options: scenarios.map((scenario) => ({ label: scenario.label, value: scenario.id })),
};

let round = 0;
let active: Scenario | undefined;
let outcome = "choose a scenario";

const printable: ReadonlyMap<string, GridContent> = new Map([
  ["fleet", fleet],
  ["tags", tags],
  ["none", none],
]);

const said = (happened: NodeEvent): string => {
  if (happened.type === "cancel") {
    return `${happened.id}: cancelled`;
  }
  return `${happened.id}: ${selected(happened.result as GridSelection<string, Action>)}`;
};

export const gridView = (): Node[] => {
  const shown = active?.node?.(`${active.id}-${round}`) ?? {
    type: "select",
    id: `grid-${round}`,
    request: list,
    focus: true,
  };
  return [
    shown,
    { type: "text", text: outcome, variable: "muted" },
    { type: "text", text: "Esc back   Tab drawing", variable: "chrome" },
  ];
};

export const gridKey = (pressed: Key): void => {
  if (pressed.key === "escape" && active !== undefined) {
    active = undefined;
    round += 1;
  }
};

export const gridEvent = (happened: NodeEvent): boolean => {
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

export { printable };
