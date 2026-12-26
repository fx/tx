const short = 7;

let marketplaces: readonly InstalledMarketplace[] = [];
let status = "listing the installed marketplaces";
let shown = "";
let turn = 0;
let looked = 0;
let picked = 0;
let wanted: string | undefined;
let updated = "";
let imports: readonly string[] = [];
let code = "";

const member = (value: unknown, name: string): unknown => {
  if (typeof value === "object" && value !== null) {
    return Reflect.get(value, name);
  }
  return undefined;
};

const modulesHeld = (marketplace: InstalledMarketplace): string[] => {
  const listed = member(marketplace, "withheldWeb");
  if (!Array.isArray(listed)) {
    return [];
  }
  return listed.map((entry: unknown) => String(member(entry, "plugin")));
};

const state = (marketplace: InstalledMarketplace): string => {
  if (marketplace.problem !== undefined) {
    return marketplace.problem;
  }
  return [
    { text: "withheld", names: marketplace.withheld },
    { text: "browser modules held", names: modulesHeld(marketplace) },
  ]
    .filter(({ names }) => names.length > 0)
    .map(({ text, names }) => `${text}: ${names.join(", ")}`)
    .join("; ");
};

const version = (marketplace: InstalledMarketplace): string => {
  if (marketplace.live) {
    return "live";
  }
  return marketplace.commit?.slice(0, short) ?? "commit unknown";
};

const marker = (index: number): string => {
  if (index === picked) {
    return ">";
  }
  return " ";
};

const described = (marketplace: InstalledMarketplace, index: number): Node => ({
  type: "row",
  gap: 1,
  children: [
    { type: "text", text: marker(index) },
    { type: "text", text: marketplace.name },
    { type: "text", text: version(marketplace), variable: "muted" },
    { type: "text", text: state(marketplace), variable: "muted", grow: true },
  ],
});

const shelves = (): Node[] => {
  if (marketplaces.length === 0) {
    return [{ type: "text", text: status, variable: "muted" }];
  }
  return marketplaces.map(described);
};

const plain = (path: string): string =>
  path
    .split("/")
    .filter((part) => part !== "" && part !== ".")
    .join("/");

const modules = (marketplace: InstalledMarketplace): MarketplaceFile[] => {
  const { name, commit, manifest, withheld } = marketplace;
  const held = [...withheld, ...modulesHeld(marketplace)];
  const plugins = member(manifest, "plugins");
  if (!Array.isArray(plugins)) {
    return [];
  }
  return plugins.flatMap((plugin: unknown) => {
    const web = member(plugin, "web");
    const path = member(web, "module") ?? web;
    if (typeof path !== "string" || held.includes(String(member(plugin, "name")))) {
      return [];
    }
    const file: MarketplaceFile = { marketplace: name, path: plain(path) };
    if (commit !== undefined) {
      file.commit = commit;
    }
    return [file];
  });
};

const place = ({ line, column }: ModuleImport | ModuleProblem): string => {
  if (line === undefined || column === undefined) {
    return "";
  }
  return ` at ${line}:${column}`;
};

const compile = (): void => {
  const files = marketplaces.flatMap(modules);
  const file = files[turn % files.length];
  turn += 1;
  const asked = turn;
  imports = [];
  if (file === undefined) {
    shown = "module";
    code = "no plugin declares a browser module";
    return;
  }
  shown = `${file.marketplace}/${file.path}`;
  code = "compiling";
  const settle = (lines: readonly string[], text: string): void => {
    if (turn === asked) {
      imports = lines;
      code = text;
    }
  };
  tx.marketplaces.module(file).then(
    (answer) => {
      if ("problem" in answer) {
        settle([], `${answer.problem}${place(answer)}`);
        return;
      }
      settle(
        answer.imports.map((found) => `imports ${found.specifier}${place(found)}`),
        answer.code,
      );
    },
    (error: unknown) => {
      settle([], String(error));
    },
  );
};

const compiled = (): Node[] => {
  if (shown === "") {
    return [];
  }
  return [
    {
      type: "box",
      title: shown,
      children: [
        ...imports.map((text): Node => ({ type: "text", text, variable: "muted" })),
        { type: "text", text: code },
      ],
    },
  ];
};

const pick = (index: number): void => {
  picked = Math.max(0, Math.min(marketplaces.length - 1, index));
  wanted = marketplaces[picked]?.name ?? wanted;
};

const look = (): void => {
  looked += 1;
  const asked = looked;
  tx.marketplaces.list().then(
    (listed) => {
      if (looked !== asked) {
        return;
      }
      const kept = listed.findIndex(({ name }) => name === wanted);
      marketplaces = listed;
      if (kept < 0) {
        pick(picked);
      } else {
        pick(kept);
      }
      status = "no marketplace is installed";
    },
    (error: unknown) => {
      if (looked !== asked) {
        return;
      }
      marketplaces = [];
      status = String(error);
    },
  );
};

const outcome = ({ commit, moved, detail }: MarketplaceUpdate): string => {
  const at = commit.slice(0, short);
  let told = `nothing to move, at ${at}`;
  if (moved) {
    told = `moved to ${at}`;
  }
  return [told, detail ?? ""].filter(Boolean).join("; ");
};

const update = (): void => {
  const name = marketplaces[picked]?.name;
  if (name === undefined) {
    return;
  }
  updated = `updating ${name}`;
  tx.marketplaces.update(name).then(
    (result) => {
      updated = `${name}: ${outcome(result)}`;
      look();
    },
    (error: unknown) => {
      updated = String(error);
    },
  );
};

const progress = (): Node[] => {
  if (updated === "") {
    return [];
  }
  return [{ type: "text", text: updated }];
};

look();

tx.mount({
  view: () => ({
    type: "col",
    gap: 1,
    children: [
      { type: "box", title: "marketplaces", children: shelves() },
      ...progress(),
      ...compiled(),
      {
        type: "text",
        text: "↑↓ choose   u update   r list again   m next module",
        variable: "chrome",
      },
    ],
  }),
  key: (pressed: Key) => {
    if (pressed.key === "r") {
      look();
    }
    if (pressed.key === "m") {
      compile();
    }
    if (pressed.key === "u") {
      update();
    }
    if (pressed.key === "up") {
      pick(picked - 1);
    }
    if (pressed.key === "down") {
      pick(picked + 1);
    }
  },
});
