const short = 7;

let marketplaces: readonly InstalledMarketplace[] = [];
let status = "listing the installed marketplaces";

const state = (marketplace: InstalledMarketplace): string => {
  if (marketplace.problem !== undefined) {
    return marketplace.problem;
  }
  if (marketplace.withheld.length > 0) {
    return `withheld: ${marketplace.withheld.join(", ")}`;
  }
  return "";
};

const version = (marketplace: InstalledMarketplace): string => {
  if (marketplace.live) {
    return "live";
  }
  return marketplace.commit?.slice(0, short) ?? "commit unknown";
};

const described = (marketplace: InstalledMarketplace): Node => ({
  type: "row",
  gap: 1,
  children: [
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

const look = (): void => {
  tx.marketplaces.list().then(
    (listed) => {
      marketplaces = listed;
      status = "no marketplace is installed";
    },
    (error: unknown) => {
      marketplaces = [];
      status = String(error);
    },
  );
};

look();

tx.mount({
  view: () => ({
    type: "col",
    gap: 1,
    children: [
      { type: "box", title: "marketplaces", children: shelves() },
      { type: "text", text: "r list again", variable: "chrome" },
    ],
  }),
  key: (pressed: Key) => {
    if (pressed.key === "r") {
      look();
    }
  },
});
