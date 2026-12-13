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

interface Copied {
  readonly problem: string | undefined;
  readonly copy: unknown;
}

type Copier = (value: unknown, path?: string) => Copied;

type Emit = (stream: number, text: string) => unknown;

interface Grid {
  readonly print: (request: unknown) => void;
  readonly select: (request: unknown) => Promise<never>;
}

interface State {
  headless: boolean;
  showing: boolean;
  answering: boolean;
  dialog: boolean;
  next: number;
  asked: Asked[];
  readonly waiting: Record<number, Waiter>;
  readonly copied: Copier;
  readonly screened: () => boolean;
  readonly emit: Emit;
}

interface Requests {
  readonly select: (request: unknown) => Promise<never>;
  readonly input: (request: unknown) => Promise<never>;
  readonly grid: Grid;
  readonly command: () => void;
  readonly request: (member: string, argument: unknown) => Promise<unknown>;
  readonly post: (member: string, argument: unknown) => void;
  readonly answering: (answering: boolean) => void;
  readonly taken: () => string;
  readonly settle: (id: number, fulfilled: boolean, outcome: unknown) => void;
  readonly delivered: (member: string, args: readonly unknown[]) => readonly unknown[];
  readonly show: (showing: boolean) => void;
}

type Asking = (
  copied: Copier,
  screened: () => boolean,
  emit: Emit,
  waiting?: Record<number, Waiter>,
) => Requests;

const intrinsic = Object.freeze({
  freeze: Object.freeze,
  stringify: JSON.stringify,
  create: Object.create,
  assign: Object.assign,
  orphan: Object.setPrototypeOf,
  remove: Reflect.deleteProperty,
  define: Reflect.defineProperty,
  own: Object.hasOwn,
  read: Reflect.get,
  isArray: Array.isArray,
  integer: Number.isInteger,
  promise: Promise,
  reject: Promise.reject.bind(Promise) as (reason: unknown) => Promise<never>,
});

const PRINTED = 3;
const UNDEFINED = "tx:undefined";
const EVENT = "event";
const UNPRINTABLE =
  "tx.grid.print is refused: a screen shows a grid as a grid node, and only a command prints one";

const detached = (): Asked[] => intrinsic.orphan([], null);

const post = (state: State, member: string, argument: unknown): void => {
  const asked: Asked = intrinsic.create(null);
  intrinsic.assign(asked, { id: state.next, member, argument });
  state.next += 1;
  state.asked[state.asked.length] = asked;
};

const ask = (state: State, member: string, argument: unknown, dialog: boolean): Promise<unknown> =>
  new intrinsic.promise((resolve, reject) => {
    const waiter: Waiter = intrinsic.create(null);
    intrinsic.assign(waiter, { resolve, reject, dialog });
    state.waiting[state.next] = waiter;
    post(state, member, argument);
  });

const unshown = (state: State): string | undefined => {
  if (state.headless) {
    return "a command cannot show a dialog";
  }
  if (state.answering) {
    return "the plugin is answering a call from another plugin, not showing its screen";
  }
  if (!state.screened()) {
    return "the plugin offers no screen";
  }
  if (!state.showing) {
    return "the plugin's screen is not being shown";
  }
  if (state.dialog) {
    return "a dialog is already open";
  }
  return undefined;
};

const shown =
  (state: State, member: string) =>
  (request: unknown): Promise<never> => {
    const reason = unshown(state);
    if (reason !== undefined) {
      return intrinsic.reject(new Error(`tx.${member} is refused: ${reason}`));
    }
    state.dialog = true;
    let checked: Copied;
    try {
      checked = state.copied(request, "request");
    } catch (error) {
      state.dialog = false;
      return intrinsic.reject(error);
    }
    if (checked.problem !== undefined) {
      state.dialog = false;
      return intrinsic.reject(new TypeError(`tx.${member} expects plain data: ${checked.problem}`));
    }
    return ask(state, member, checked.copy, true) as Promise<never>;
  };

const print =
  (state: State) =>
  (request: unknown): void => {
    if (!state.headless) {
      throw new Error(UNPRINTABLE);
    }
    const checked = state.copied(request, "request");
    if (checked.problem !== undefined) {
      throw new TypeError(`tx.grid.print expects plain data: ${checked.problem}`);
    }
    const problem = state.emit(PRINTED, intrinsic.stringify(checked.copy) ?? "null");
    if (typeof problem === "string") {
      throw new TypeError(`tx.grid.print was refused: ${problem}`);
    }
  };

const UNSET = Object.freeze({
  value: undefined,
  writable: true,
  enumerable: true,
  configurable: true,
});

const position = (held: unknown, at: unknown): boolean =>
  intrinsic.isArray(held) &&
  typeof at === "number" &&
  intrinsic.integer(at) &&
  at >= 0 &&
  at < held.length;

const cleared = (result: object, entry: unknown): void => {
  if (typeof entry === "string") {
    intrinsic.define(result, entry, UNSET);
    return;
  }
  if (
    !intrinsic.isArray(entry) ||
    typeof entry[0] !== "string" ||
    !intrinsic.own(result, entry[0])
  ) {
    return;
  }
  const held: unknown = intrinsic.read(result, entry[0]);
  const at: unknown = entry[1];
  if (position(held, at)) {
    intrinsic.define(held as object, at as number, UNSET);
  }
};

const revived = (result: unknown): unknown => {
  if (typeof result !== "object" || result === null || !intrinsic.own(result, UNDEFINED)) {
    return result;
  }
  const marked: unknown = intrinsic.read(result, UNDEFINED);
  intrinsic.remove(result, UNDEFINED);
  if (!intrinsic.isArray(marked)) {
    return result;
  }
  let index = 0;
  while (index < marked.length) {
    cleared(result, marked[index]);
    index += 1;
  }
  return result;
};

const delivered = (member: string, args: readonly unknown[]): readonly unknown[] => {
  const [happened] = args;
  if (member === EVENT && typeof happened === "object" && happened !== null) {
    revived(intrinsic.read(happened, "result"));
  }
  return args;
};

const settle = (state: State, id: number, fulfilled: boolean, outcome: unknown): void => {
  const waiter = state.waiting[id];
  if (waiter === undefined) {
    return;
  }
  intrinsic.remove(state.waiting, id);
  if (waiter.dialog) {
    state.dialog = false;
    revived(outcome);
  }
  if (fulfilled) {
    waiter.resolve(outcome);
  } else {
    waiter.reject(new Error(String(outcome)));
  }
};

const requests: Asking = (copied, screened, emit, waiting = intrinsic.create(null)) => {
  const state: State = intrinsic.create(null);
  intrinsic.assign(state, {
    headless: false,
    showing: false,
    answering: false,
    dialog: false,
    next: 1,
    asked: detached(),
    waiting,
    copied,
    screened,
    emit,
  });
  return intrinsic.freeze({
    select: shown(state, "select"),
    input: shown(state, "input"),
    grid: intrinsic.freeze({ print: print(state), select: shown(state, "grid.select") }),
    command: (): void => {
      state.headless = true;
    },
    request: (member: string, argument: unknown): Promise<unknown> =>
      ask(state, member, argument, false),
    post: (member: string, argument: unknown): void => {
      post(state, member, argument);
    },
    answering: (answering: boolean): void => {
      state.answering = answering;
    },
    taken: (): string => {
      const { asked } = state;
      state.asked = detached();
      return intrinsic.stringify(asked);
    },
    settle: (id: number, fulfilled: boolean, outcome: unknown): void => {
      settle(state, id, fulfilled, outcome);
    },
    delivered,
    show: (showing: boolean): void => {
      state.showing = showing === true;
      state.headless &&= !state.showing;
    },
  });
};

export type { Asking, Copier, Requests };
export { requests };
