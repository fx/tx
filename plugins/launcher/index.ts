let lines: readonly string[] = ["Listing the installed plugins"];
let options: readonly SelectOption<string>[] = [];
let refusal: readonly string[] = [];
let round = 0;

const launcher = (): Node => {
  if (options.length === 0) {
    return { type: "col", children: lines.map((text): Node => ({ type: "text", text })) };
  }
  return {
    type: "select",
    id: `plugins-${round}`,
    focus: true,
    request: { message: refusal[0] ?? "Plugins", options, filter: "always" },
  };
};

const list = (): void => {
  tx.plugins.list().then(
    (installed) => {
      options = installed
        .filter((plugin) => plugin.entry && plugin.name !== "launcher")
        .map(({ name, description = "" }) => ({ cells: [name, description], value: name }));
      lines = [
        ...refusal,
        "No other plugin with a screen is installed.",
        "On the desktop, tx marketplace add <source> adds plugins. Then press F8.",
      ];
    },
    (error: unknown) => {
      options = [];
      lines = ["The installed plugins cannot be listed.", String(error)];
    },
  );
};

const answered = (event: NodeEvent): void => {
  refusal = [];
  if (event.type === "submit") {
    try {
      tx.plugins.open((event.result as SelectResult<string>).value);
    } catch (error) {
      refusal = [(error as Error).message];
    }
  }
  round += 1;
  list();
};

list();
tx.mount({ view: launcher, event: answered });
