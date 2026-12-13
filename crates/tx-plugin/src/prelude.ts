type Offer = "screen" | "command";

interface Offered {
  readonly screen: boolean;
  readonly command: boolean;
}

interface Host {
  readonly offered: () => Offered;
  readonly problem: () => string | undefined;
  readonly seal: () => void;
  readonly call: (offer: Offer, member: string, args: readonly unknown[]) => unknown;
  readonly length: (text: string) => number;
  readonly copied: Copier;
}

interface Offers {
  screen: Screen | undefined;
  command: Command | undefined;
  sealed: boolean;
  problem: string | undefined;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  freeze: Object.freeze,
});

type Copier = (value: unknown) => unknown;

const refusal = (capability: string): Error =>
  new Error(
    `tx.${capability} is refused: the plugin has not declared the ${capability} capability, or it was not approved`,
  );

const rejected = (capability: string): Promise<never> => Promise.reject(refusal(capability));

const admit = (offers: Offers, what: string, already: boolean): void => {
  let found: string | undefined;
  if (offers.sealed) {
    found = `tx.${what} was called after the entry module finished evaluating`;
  } else if (already) {
    found = `tx.${what} was called more than once`;
  }
  if (found !== undefined) {
    offers.problem ??= found;
    throw new Error(found);
  }
};

const capabilities = {
  clipboard: Object.freeze({
    write: (): never => {
      throw refusal("clipboard");
    },
  }),
  storage: Object.freeze({
    read: (): Promise<never> => rejected("storage"),
    write: (): Promise<never> => rejected("storage"),
    remove: (): Promise<never> => rejected("storage"),
  }),
  fetch: (): Promise<never> => rejected("fetch"),
  exec: (): Promise<never> => rejected("exec"),
  plugins: Object.freeze({
    list: (): Promise<never> => rejected("plugins"),
    open: (): never => {
      throw refusal("plugins");
    },
  }),
};

const api = (version: string, offers: Offers): Tx =>
  Object.freeze({
    version,
    mount: (screen: Screen): void => {
      admit(offers, "mount", offers.screen !== undefined);
      if (typeof screen !== "object" || screen === null || typeof screen.view !== "function") {
        throw new TypeError("tx.mount expects a screen: an object with a view function");
      }
      offers.screen = screen;
    },
    command: (run: Command): void => {
      admit(offers, "command", offers.command !== undefined);
      if (typeof run !== "function") {
        throw new TypeError("tx.command expects a function");
      }
      offers.command = run;
    },
    ...capabilities,
  });

const unprovided = (member: string): Error =>
  new Error(`invocation.${member} is refused: this host does not provide it yet`);

const fields = (data: unknown): object => {
  if (typeof data === "object" && data !== null) {
    return data;
  }
  return {};
};

const invocation = (data: unknown): unknown =>
  intrinsic.freeze({
    ...fields(data),
    read: (): Promise<never> => Promise.reject(unprovided("read")),
    out: (): never => {
      throw unprovided("out");
    },
    err: (): never => {
      throw unprovided("err");
    },
    open: (): never => {
      throw unprovided("open");
    },
  });

const nothing = (): undefined => undefined;

const optionalMembers: ReadonlySet<string> = new Set(["key", "event", "open"]);

const call = (offers: Offers, target: Offer, member: string, args: readonly unknown[]): unknown => {
  if (target === "command") {
    if (offers.command === undefined) {
      throw new Error("the plugin offers no command");
    }
    return intrinsic.apply(offers.command, undefined, [invocation(args[0])]);
  }
  if (offers.screen === undefined) {
    throw new Error("the plugin offers no screen");
  }
  const method: unknown = intrinsic.read(offers.screen, member);
  if (method === undefined && optionalMembers.has(member)) {
    return undefined;
  }
  if (typeof method !== "function") {
    throw new TypeError(`the plugin's screen has no ${member} function`);
  }
  const result: unknown = intrinsic.apply(method, offers.screen, args);
  if (member === "view") {
    return result;
  }
  if (result instanceof Promise) {
    return result.then(nothing);
  }
  return undefined;
};

export function install(version: string, copied: Copier): Host {
  const offers: Offers = {
    screen: undefined,
    command: undefined,
    sealed: false,
    problem: undefined,
  };
  Object.defineProperty(globalThis, "tx", { value: api(version, offers) });
  return Object.freeze({
    offered: (): Offered => ({
      screen: offers.screen !== undefined,
      command: offers.command !== undefined,
    }),
    problem: (): string | undefined => offers.problem,
    seal: (): void => {
      offers.sealed = true;
    },
    call: (target: Offer, member: string, args: readonly unknown[]): unknown =>
      call(offers, target, member, args),
    length: (text: string): number => text.length,
    copied,
  });
}
