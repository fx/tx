type Emit = (stream: number, text: string) => void;

type Reader = (text: string | undefined) => void;

interface Run {
  readonly readers: Reader[];
  opened: readonly string[] | undefined;
}

interface Invoked {
  readonly screen: unknown;
  problem: string | undefined;
  run: Run;
  readonly emit: Emit;
  readonly opening: () => void;
}

interface Verdict {
  readonly status: number;
  readonly problem: string | undefined;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  freeze: Object.freeze,
  isArray: Array.isArray,
  isInteger: Number.isInteger,
});

const OUT = 1;
const ERR = 2;
const LOWEST = 0;
const HIGHEST = 255;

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

const opening = (invoked: Invoked, run: Run, args: unknown): void => {
  invoked.opening();
  if (invoked.screen === undefined) {
    const found = "invocation.open was called, but the plugin offers no screen to open";
    invoked.problem ??= found;
    throw new Error(found);
  }
  const copy = strings(args);
  run.opened ??= copy;
};

const invocation = (data: unknown, invoked: Invoked): unknown => {
  const run: Run = { readers: [], opened: undefined };
  invoked.run = run;
  return intrinsic.freeze({
    ...fields(data),
    read: (): Promise<string | undefined> =>
      new Promise<string | undefined>((resolve) => {
        run.readers[run.readers.length] = resolve;
      }),
    out: (text: string): void => {
      written(invoked.emit, OUT, "out", text);
    },
    err: (text: string): void => {
      written(invoked.emit, ERR, "err", text);
    },
    open: (args?: readonly string[]): void => {
      opening(invoked, run, args);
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

export type { Emit, Invoked, Run, Verdict };

export interface Invocations {
  readonly invocation: typeof invocation;
  readonly deliver: typeof deliver;
  readonly verdict: typeof verdict;
}

export function invocations(): Invocations {
  return intrinsic.freeze({ invocation, deliver, verdict });
}
