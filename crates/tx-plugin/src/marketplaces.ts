type Asking = (kind: string, json: string) => Promise<unknown>;

interface Library {
  readonly api: {
    readonly list: () => Promise<readonly InstalledMarketplace[]>;
    readonly read: (file: MarketplaceFile) => Promise<Uint8Array>;
    readonly module: (file: MarketplaceFile) => Promise<BrowserModule | ModuleProblem>;
    readonly update: (marketplace: string) => Promise<MarketplaceUpdate>;
  };
  readonly tells: (kind: string) => boolean;
  readonly told: (json: string) => unknown;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  freeze: Object.freeze,
  keys: Object.keys,
  parse: JSON.parse,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  promise: Promise,
  typeError: TypeError,
});

const guarded = <T>(work: () => Promise<T>): Promise<T> => {
  try {
    return work();
  } catch (thrown) {
    return intrinsic.promise.reject(thrown);
  }
};

const invalid = (message: string): Promise<never> =>
  intrinsic.promise.reject(new intrinsic.typeError(message));

const frozen = (value: unknown): unknown => {
  if (typeof value === "object" && value !== null) {
    for (const key of intrinsic.keys(value)) {
      frozen(intrinsic.read(value, key));
    }
  }
  return intrinsic.freeze(value);
};

const reading = (asking: Asking, member: string, file: unknown): Promise<unknown> => {
  const expects = `tx.marketplaces.${member} expects`;
  if (typeof file !== "object" || file === null) {
    return invalid(`${expects} a file object`);
  }
  const marketplace: unknown = intrinsic.read(file, "marketplace");
  const path: unknown = intrinsic.read(file, "path");
  const commit: unknown = intrinsic.read(file, "commit");
  if (typeof marketplace !== "string") {
    return invalid(`${expects} file.marketplace to be a string`);
  }
  if (typeof path !== "string") {
    return invalid(`${expects} file.path to be a string`);
  }
  if (commit !== undefined && typeof commit !== "string") {
    return invalid(`${expects} file.commit to be a string`);
  }
  return asking(
    `marketplaces.${member}`,
    intrinsic.stringify(intrinsic.orphan({ marketplace, path, commit }, null)),
  );
};

const updating = (asking: Asking, marketplace: unknown): Promise<unknown> => {
  if (typeof marketplace !== "string") {
    return invalid("tx.marketplaces.update expects a marketplace name");
  }
  return asking("marketplaces.update", intrinsic.stringify(marketplace));
};

const library = (asking: Asking): Library =>
  intrinsic.freeze({
    api: intrinsic.freeze({
      list: (): Promise<readonly InstalledMarketplace[]> =>
        guarded(() => asking("marketplaces.list", "null")) as Promise<
          readonly InstalledMarketplace[]
        >,
      read: (file: MarketplaceFile): Promise<Uint8Array> =>
        guarded(() => reading(asking, "read", file)) as Promise<Uint8Array>,
      module: (file: MarketplaceFile): Promise<BrowserModule | ModuleProblem> =>
        guarded(() => reading(asking, "module", file)) as Promise<BrowserModule | ModuleProblem>,
      update: (marketplace: string): Promise<MarketplaceUpdate> =>
        guarded(() => updating(asking, marketplace)) as Promise<MarketplaceUpdate>,
    }),
    tells: (kind: string): boolean =>
      kind === "marketplaces.list" ||
      kind === "marketplaces.module" ||
      kind === "marketplaces.update",
    told: (json: string): unknown => frozen(intrinsic.parse(json)),
  });

export type { Library };
export { library };
