const commit = "0000000000000000000000000000000000000000";

const titles = async (): Promise<string[]> => {
  const installed: readonly InstalledMarketplace[] = await tx.marketplaces.list();
  return installed.map((marketplace) =>
    [
      marketplace.name,
      String(marketplace.live),
      marketplace.commit ?? "",
      ...marketplace.withheld,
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

export { both, titles };
