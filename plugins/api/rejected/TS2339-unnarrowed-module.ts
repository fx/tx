const code = async (file: MarketplaceFile): Promise<string> => {
  const compiled = await tx.marketplaces.module(file);
  return compiled.code;
};

export { code };
