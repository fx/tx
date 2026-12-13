type Offer = "screen" | "command";

interface Offered {
  readonly screen: boolean;
  readonly command: boolean;
}

interface Verdict {
  readonly status: number;
  readonly problem: string | undefined;
}

interface Host {
  readonly offered: () => Offered;
  readonly problem: () => string | undefined;
  readonly seal: () => void;
  readonly call: (offer: Offer, member: string, args: readonly unknown[]) => unknown;
  readonly length: (text: string) => number;
  readonly copied: Copier;
  readonly reading: () => boolean;
  readonly deliver: (text: string | undefined) => void;
  readonly opened: () => readonly string[] | undefined;
  readonly verdict: (value: unknown) => Verdict;
  readonly taken: () => string;
  readonly settle: (id: number, fulfilled: boolean, outcome: unknown) => void;
  readonly show: (showing: boolean) => void;
}

type Emit = (stream: number, text: string) => void;

type Reader = (text: string | undefined) => void;

interface Run {
  readonly readers: Reader[];
  opened: readonly string[] | undefined;
}

interface Asked {
  readonly id: number;
  readonly member: string;
  readonly argument: unknown;
}

interface Waiter {
  readonly resolve: (value: unknown) => void;
  readonly reject: (reason: Error) => void;
  readonly dialog: boolean;
}

interface Offers {
  screen: Screen | undefined;
  command: Command | undefined;
  sealed: boolean;
  problem: string | undefined;
  run: Run;
  readonly emit: Emit;
  headless: boolean;
  showing: boolean;
  dialog: boolean;
  next: number;
  asked: Asked[];
  readonly waiting: Record<number, Waiter | undefined>;
  readonly copied: Copier;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  freeze: Object.freeze,
  isArray: Array.isArray,
  isInteger: Number.isInteger,
  stringify: JSON.stringify,
  create: Object.create,
  assign: Object.assign,
  orphan: Object.setPrototypeOf,
  promise: Promise,
  reject: Promise.reject.bind(Promise) as (reason: unknown) => Promise<never>,
});

const OUT = 1;
const ERR = 2;
const LOWEST = 0;
const HIGHEST = 255;

const detached = (): Asked[] => intrinsic.orphan([], null);

interface Copied {
  readonly problem: string | undefined;
  readonly copy: unknown;
}

type Copier = (value: unknown, path?: string) => Copied;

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

const ask = (
  offers: Offers,
  member: string,
  argument: unknown,
  dialog: boolean,
): Promise<unknown> => {
  const id = offers.next;
  offers.next += 1;
  return new intrinsic.promise((resolve, reject) => {
    const waiter: Waiter = intrinsic.create(null);
    const asked: Asked = intrinsic.create(null);
    intrinsic.assign(waiter, { resolve, reject, dialog });
    intrinsic.assign(asked, { id, member, argument });
    offers.waiting[id] = waiter;
    offers.asked[offers.asked.length] = asked;
  });
};

const unshown = (offers: Offers): string | undefined => {
  if (offers.headless) {
    return "a command cannot show a dialog";
  }
  if (offers.screen === undefined) {
    return "the plugin offers no screen";
  }
  if (!offers.showing) {
    return "the plugin's screen is not being shown";
  }
  if (offers.dialog) {
    return "a dialog is already open";
  }
  return undefined;
};

const shown =
  (offers: Offers, member: string) =>
  (request: unknown): Promise<never> => {
    const reason = unshown(offers);
    if (reason !== undefined) {
      return intrinsic.reject(new Error(`tx.${member} is refused: ${reason}`));
    }
    offers.dialog = true;
    let checked: Copied;
    try {
      checked = offers.copied(request, "request");
    } catch (error) {
      offers.dialog = false;
      return intrinsic.reject(error);
    }
    if (checked.problem !== undefined) {
      offers.dialog = false;
      return intrinsic.reject(new TypeError(`tx.${member} expects plain data: ${checked.problem}`));
    }
    return ask(offers, member, checked.copy, true) as Promise<never>;
  };

const api = (version: string, offers: Offers): Tx =>
  Object.freeze({
    version,
    mount: (screen: Screen): void => {
      admit(offers, "mount", offers.screen !== undefined);
      if (typeof screen !== "object" || screen === null || typeof screen.view !== "function") {
        throw new TypeError("tx.mount expects a screen: an object with a view function");
      }
      admit(offers, "mount", offers.screen !== undefined);
      offers.screen = screen;
    },
    command: (run: Command): void => {
      admit(offers, "command", offers.command !== undefined);
      if (typeof run !== "function") {
        throw new TypeError("tx.command expects a function");
      }
      offers.command = run;
    },
    select: shown(offers, "select"),
    input: shown(offers, "input"),
    ...capabilities,
  });

const fields = (data: unknown): object => {
  if (typeof data === "object" && data !== null) {
    return data;
  }
  return {};
};

const written = (emit: Emit, stream: number, member: string, text: unknown): void => {
  if (typeof text !== "string") {
    throw new TypeError(`invocation.${member} expects a string`);
  }
  emit(stream, text);
};

const strings = (args: unknown): readonly string[] => {
  if (args === undefined) {
    return intrinsic.freeze([]);
  }
  const copy: string[] = [];
  if (intrinsic.isArray(args)) {
    const length: unknown = intrinsic.read(args, "length");
    for (let index = 0; typeof length === "number" && index < length; index += 1) {
      const arg: unknown = intrinsic.read(args, index);
      if (typeof arg !== "string") {
        throw new TypeError("invocation.open expects an array of strings");
      }
      copy[index] = arg;
    }
    return intrinsic.freeze(copy);
  }
  throw new TypeError("invocation.open expects an array of strings");
};

const opening = (offers: Offers, run: Run, args: unknown): void => {
  if (offers.screen === undefined) {
    const found = "invocation.open was called, but the plugin offers no screen to open";
    offers.problem ??= found;
    throw new Error(found);
  }
  const copy = strings(args);
  run.opened ??= copy;
};

const invocation = (data: unknown, offers: Offers): unknown => {
  const run: Run = { readers: [], opened: undefined };
  offers.run = run;
  return intrinsic.freeze({
    ...fields(data),
    read: (): Promise<string | undefined> =>
      new Promise<string | undefined>((resolve) => {
        run.readers[run.readers.length] = resolve;
      }),
    out: (text: string): void => {
      written(offers.emit, OUT, "out", text);
    },
    err: (text: string): void => {
      written(offers.emit, ERR, "err", text);
    },
    open: (args?: readonly string[]): void => {
      opening(offers, run, args);
    },
  });
};

const deliver = (run: Run, text: string | undefined): void => {
  const next = run.readers.shift();
  if (next !== undefined) {
    next(text);
  }
};

const described = (value: unknown): string => {
  if (value === null) {
    return "null";
  }
  if (typeof value === "number" || typeof value === "boolean") {
    return `${value}`;
  }
  if (intrinsic.isArray(value)) {
    return "an array";
  }
  if (typeof value === "object") {
    return "an object";
  }
  return `a ${typeof value}`;
};

const verdict = (value: unknown): Verdict => {
  if (value === undefined) {
    return intrinsic.freeze({ status: LOWEST, problem: undefined });
  }
  if (
    typeof value === "number" &&
    intrinsic.isInteger(value) &&
    value >= LOWEST &&
    value <= HIGHEST
  ) {
    return intrinsic.freeze({ status: value, problem: undefined });
  }
  return intrinsic.freeze({
    status: LOWEST,
    problem: `the command returned ${described(value)}, which is not an exit status: a command returns nothing or an integer from ${LOWEST} to ${HIGHEST}`,
  });
};

const nothing = (): undefined => undefined;

const optionalMembers: ReadonlySet<string> = new Set(["key", "event", "open"]);

const call = (offers: Offers, target: Offer, member: string, args: readonly unknown[]): unknown => {
  if (target === "command") {
    offers.headless = true;
    if (offers.command === undefined) {
      throw new Error("the plugin offers no command");
    }
    return intrinsic.apply(offers.command, undefined, [invocation(args[0], offers)]);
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

const discard: Emit = (): void => undefined;

export function install(version: string, copied: Copier, emit: Emit = discard): Host {
  const offers: Offers = intrinsic.create(null);
  intrinsic.assign(offers, {
    screen: undefined,
    command: undefined,
    sealed: false,
    problem: undefined,
    run: { readers: [], opened: undefined },
    emit,
    headless: false,
    showing: false,
    dialog: false,
    next: 1,
    asked: detached(),
    waiting: intrinsic.create(null),
    copied,
  });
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
    reading: (): boolean => offers.run.readers.length > 0,
    deliver: (text: string | undefined): void => {
      deliver(offers.run, text);
    },
    opened: (): readonly string[] | undefined => offers.run.opened,
    verdict,
    taken: (): string => {
      const { asked } = offers;
      offers.asked = detached();
      return intrinsic.stringify(asked);
    },
    settle: (id: number, fulfilled: boolean, outcome: unknown): void => {
      const waiter = offers.waiting[id];
      if (waiter === undefined) {
        return;
      }
      offers.waiting[id] = undefined;
      if (waiter.dialog) {
        offers.dialog = false;
      }
      if (fulfilled) {
        waiter.resolve(outcome);
      } else {
        waiter.reject(new Error(String(outcome)));
      }
    },
    show: (showing: boolean): void => {
      offers.showing = showing === true;
    },
  });
}
