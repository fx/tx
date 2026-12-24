import type { Connection } from "./capabilities.ts";
import type { Emit, Invocations, Run, Verdict } from "./invocation.ts";
import type { Provision } from "./provided.ts";
import type { Asking, Copier, Requests } from "./requests.ts";

type Offer = "screen" | "command" | "provider" | "stop";

interface Offered {
  readonly screen: boolean;
  readonly command: boolean;
  readonly provider: boolean;
  readonly stopping: boolean;
}

type Answered = ReturnType<Copier>;

type Viewer = (value: unknown) => Answered & { readonly frozen: boolean };

interface Host extends Pick<Requests, "taken" | "settle" | "show"> {
  readonly complete: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined) => void;
  readonly waiting: () => boolean;
  readonly offered: () => Offered;
  readonly problem: () => string | undefined;
  readonly seal: () => void;
  readonly refuse: () => boolean;
  readonly call: (offer: Offer, member: string, args: readonly unknown[]) => unknown;
  readonly length: (text: string) => number;
  readonly judged: (value: unknown) => Answered | undefined;
  readonly reading: () => boolean;
  readonly deliver: (text: string | undefined) => void;
  readonly opened: () => readonly string[] | undefined;
  readonly verdict: (value: unknown) => Verdict;
}

interface Offers {
  screen: Screen | undefined;
  command: Command | undefined;
  provided: object | undefined;
  stopping: (() => unknown) | undefined;
  sealed: boolean;
  refusable: boolean;
  problem: string | undefined;
  run: Run;
  viewing: boolean;
  shown: WeakRef<object> | undefined;
  readonly emit: Emit;
  readonly requests: Requests;
  readonly opening: () => void;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  freeze: Object.freeze,
  create: Object.create,
  assign: Object.assign,
  promise: Promise,
  chain: Promise.prototype.then,
  weak: WeakRef,
  held: WeakRef.prototype.deref,
});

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

const api = (version: string, offers: Offers, hooks: Hooks): Tx =>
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
    provide: (functions: Provided): void => {
      admit(offers, "provide", offers.provided !== undefined);
      const provided = hooks.provision.offered(functions);
      admit(offers, "provide", offers.provided !== undefined);
      offers.provided = provided;
    },
    stopping: (handler: () => void | Promise<void>): void => {
      admit(offers, "stopping", offers.stopping !== undefined);
      if (typeof handler !== "function") {
        throw new TypeError("tx.stopping expects a function");
      }
      offers.stopping = handler;
    },
    use: hooks.provision.use(offers.requests, hooks.connection, () => offers.sealed),
    select: offers.requests.select,
    input: offers.requests.input,
    grid: offers.requests.grid,
    ...hooks.connection.api,
  });

const nothing = (): undefined => undefined;

const optionalMembers: ReadonlySet<string> = new Set(["key", "event", "open", "paste"]);

const screened = (offers: Offers, member: string, args: readonly unknown[]): unknown => {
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

const stopped = (offers: Offers): void => {
  offers.requests.post("stopped", null);
};

const notified = (offers: Offers): unknown => {
  const handler = offers.stopping;
  if (handler === undefined) {
    throw new Error("the plugin registered no stop handler");
  }
  const result: unknown = intrinsic.apply(handler, undefined, []);
  if (result instanceof intrinsic.promise) {
    intrinsic.apply(intrinsic.chain, result, [
      (): void => {
        stopped(offers);
      },
    ]);
  } else {
    stopped(offers);
  }
  return undefined;
};

const caller =
  (offers: Offers, hooks: Hooks) =>
  (target: Offer, member: string, args: readonly unknown[]): unknown => {
    offers.viewing = target === "screen" && member === "view";
    if (target === "stop") {
      return notified(offers);
    }
    if (target === "provider") {
      return hooks.provision.deliver(offers.requests, offers.provided, args);
    }
    if (target === "command") {
      offers.requests.command();
      if (offers.command === undefined) {
        throw new Error("the plugin offers no command");
      }
      return intrinsic.apply(offers.command, undefined, [
        hooks.invocations.invocation(args[0], offers),
      ]);
    }
    return screened(offers, member, offers.requests.delivered(member, args));
  };

const judging =
  (offers: Offers, copied: Copier, viewed: Viewer) =>
  (value: unknown): Answered | undefined => {
    if (!offers.viewing) {
      return copied(value);
    }
    if (typeof value !== "object" || value === null) {
      offers.shown = undefined;
      return copied(value);
    }
    if (offers.shown !== undefined && intrinsic.apply(intrinsic.held, offers.shown, []) === value) {
      return undefined;
    }
    const read = viewed(value);
    offers.shown = undefined;
    if (read.frozen) {
      offers.shown = new intrinsic.weak(value);
    }
    return read;
  };

interface Hooks {
  readonly viewed: Viewer;
  readonly ask: Asking;
  readonly connection: Connection;
  readonly emit: Emit;
  readonly provision: Provision;
  readonly invocations: Invocations;
}

export function install(version: string, copied: Copier, hooks: Hooks): Host {
  const { ask, connection, emit } = hooks;
  const offers: Offers = intrinsic.create(null);
  intrinsic.assign(offers, {
    screen: undefined,
    command: undefined,
    provided: undefined,
    stopping: undefined,
    sealed: false,
    refusable: true,
    problem: undefined,
    run: { readers: [], opened: undefined },
    viewing: false,
    shown: undefined,
    emit,
    requests: ask(copied, () => offers.screen !== undefined, emit),
    opening: connection.opening,
  });
  Object.defineProperty(globalThis, "tx", { value: api(version, offers, hooks) });
  return Object.freeze({
    complete: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined): void => {
      offers.refusable = true;
      connection.settle(id, ok, json, bytes);
    },
    waiting: connection.waiting,
    offered: (): Offered => ({
      screen: offers.screen !== undefined,
      command: offers.command !== undefined,
      provider: offers.provided !== undefined,
      stopping: offers.stopping !== undefined,
    }),
    problem: (): string | undefined => offers.problem,
    seal: (): void => {
      offers.sealed = true;
    },
    refuse: (): boolean => {
      const refused = offers.refusable && hooks.provision.refuse(offers.requests);
      offers.refusable = false;
      return refused;
    },
    call: caller(offers, hooks),
    length: (text: string): number => text.length,
    judged: judging(offers, copied, hooks.viewed),
    reading: (): boolean => offers.run.readers.length > 0,
    deliver: (text: string | undefined): void => {
      hooks.invocations.deliver(offers.run, text);
    },
    opened: (): readonly string[] | undefined => offers.run.opened,
    verdict: hooks.invocations.verdict,
    taken: offers.requests.taken,
    settle: offers.requests.settle,
    show: offers.requests.show,
  });
}

export type { Offer, Offered };
