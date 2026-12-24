const updated = async (): Promise<string> => {
  const { commit } = await tx.marketplaces.update({ marketplace: "tools" });
  return commit;
};

export { updated };
