const commit = "0000000000000000000000000000000000000000";

const titles = async (): Promise<string[]> => {
  const installed: readonly InstalledMarketplace[] = await tx.marketplaces.list();
  return installed.map((marketplace) =>
    [
      marketplace.name,
      String(marketplace.live),
      marketplace.commit ?? "",
      ...marketplace.withheld,
      ...marketplace.blocked.map(({ plugin, problem }: BlockedPlugin) => `${plugin}: ${problem}`),
      ...marketplace.withheldWeb.map(({ plugin, problem }) => `${plugin}: ${problem ?? ""}`),
      marketplace.problem ?? "",
    ].join(" "),
  );
};

const first = async (file: MarketplaceFile): Promise<number | undefined> => {
  const bytes: Uint8Array = await tx.marketplaces.read(file);
  return bytes[0];
};

const both = async (): Promise<(number | undefined)[]> => [
  await first({ marketplace: "tools", path: "docs/guide.md" }),
  await first({ marketplace: "tools", path: "docs/guide.md", commit }),
];

const place = ({ line, column }: ModuleImport | ModuleProblem): string =>
  `${line ?? ""}:${column ?? ""}`;

const imported = async (file: MarketplaceFile): Promise<string[]> => {
  const compiled: BrowserModule | ModuleProblem = await tx.marketplaces.module(file);
  if ("problem" in compiled) {
    return [`${compiled.file} ${place(compiled)} ${compiled.problem}`];
  }
  return [
    compiled.code,
    ...compiled.imports.map((found) =>
      [found.specifier, String(found.dynamic), place(found)].join(" "),
    ),
  ];
};

const updated = async (marketplace: string): Promise<string> => {
  const update: MarketplaceUpdate = await tx.marketplaces.update(marketplace);
  return [update.commit, String(update.moved), update.detail ?? ""].join(" ");
};

export { both, imported, titles, updated };
