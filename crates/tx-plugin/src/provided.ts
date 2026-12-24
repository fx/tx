import type { Connection } from "./capabilities.ts";
import type { Copier, Requests } from "./requests.ts";

interface Caller {
  readonly marketplace: string;
  readonly plugin: string;
}

type Delivered = readonly [number, Caller, string, readonly unknown[]];

interface Depth {
  readonly levels: number;
  readonly reason: string;
}

interface Taken {
  readonly id: number;
}

interface Calls {
  readonly requests: Requests;
  readonly connection: Connection;
  readonly copied: Carrier;
  readonly sealed: () => boolean;
}

type Carrier = (value: unknown, path: string, depth: Depth) => ReturnType<Copier>;

const intrinsic = Object.freeze({
  keys: Object.keys,
  read: Reflect.get,
  apply: Reflect.apply,
  create: Object.create,
  assign: Object.assign,
  freeze: Object.freeze,
  hasOwn: Object.hasOwn,
  isArray: Array.isArray,
  string: String,
  stringify: JSON.stringify,
  parse: JSON.parse,
  resolve: Promise.resolve.bind(Promise) as (value: unknown) => Promise<unknown>,
  reject: Promise.reject.bind(Promise) as (reason: unknown) => Promise<never>,
  settle: Promise.prototype.then,
  proxy: Proxy,
  typeError: TypeError,
  wellFormed: String.prototype.isWellFormed,
  formed: String.prototype.toWellFormed,
});

const CALL_DEPTH = 64;

const deep = `nests deeper than ${CALL_DEPTH} levels of arrays and objects, the bound on a call`;

const unanswered =
  "tx.use is answered only after the plugin's entry module has evaluated; await a provider from a command, a key or a view";

const resultDepth: Depth = Object.freeze({ levels: CALL_DEPTH, reason: deep });

const argumentsDepth: Depth = Object.freeze({ levels: CALL_DEPTH + 1, reason: deep });

const offered = (functions: unknown): object => {
  if (typeof functions !== "object" || functions === null || intrinsic.isArray(functions)) {
    throw new intrinsic.typeError("tx.provide expects an object of functions");
  }
  const copy: Record<string, unknown> = intrinsic.create(null);
  for (const name of intrinsic.keys(functions)) {
    const offer: unknown = intrinsic.read(functions, name);
    if (typeof offer !== "function") {
      throw new intrinsic.typeError(`tx.provide expects functions, but ${name} is not a function`);
    }
    copy[name] = offer;
  }
  return intrinsic.freeze(copy);
};

const reasonOf = (reason: unknown): string => {
  try {
    if (typeof reason === "object" && reason !== null) {
      const message: unknown = intrinsic.read(reason, "message");
      if (typeof message === "string") {
        return message;
      }
    }
    return intrinsic.string(reason);
  } catch {
    return "the provider failed with a reason that cannot be described";
  }
};

const answer = (requests: Requests, call: number, ok: boolean, value: unknown): void => {
  const argument = intrinsic.create(null);
  intrinsic.assign(argument, { call, ok, value });
  if (!ok) {
    intrinsic.assign(argument, { value: intrinsic.apply(intrinsic.formed, value, []) });
  }
  requests.post("answer", argument);
};

const addressed = (
  copied: Carrier,
  provider: string,
  name: string,
  args: readonly unknown[],
): object => {
  if (!intrinsic.apply(intrinsic.wellFormed, name, [])) {
    throw new intrinsic.typeError(
      `tx.use(${intrinsic.stringify(provider)}) cannot call a function whose name holds an unpaired surrogate`,
    );
  }
  const checked = copied(args, "arguments", argumentsDepth);
  if (checked.problem !== undefined) {
    throw new intrinsic.typeError(`${provider}.${name} expects plain data: ${checked.problem}`);
  }
  const argument = intrinsic.create(null);
  return intrinsic.assign(argument, { provider, function: name, args: checked.copy });
};

const unmade = (requests: Requests, provider: string, problem: unknown): Promise<unknown> => {
  const argument = intrinsic.create(null);
  intrinsic.assign(argument, { provider });
  return intrinsic.apply(intrinsic.settle, requests.request("call", argument), [
    (): never => {
      throw problem;
    },
  ]) as Promise<unknown>;
};

const calling =
  (calls: Calls, provider: string) =>
  (name: string, args: readonly unknown[]): Promise<unknown> => {
    const sealed = calls.sealed();
    if (!sealed) {
      calls.connection.reach(provider);
    }
    let argument: object;
    try {
      argument = addressed(calls.copied, provider, name, args);
    } catch (problem) {
      if (!sealed) {
        throw problem;
      }
      return unmade(calls.requests, provider, problem);
    }
    return calls.requests.request("call", argument);
  };

const unplain = "the provider returned a value that is not plain data: ";

const answered = (copied: Carrier, value: unknown): readonly [boolean, unknown] => {
  if (value === undefined) {
    return [true, undefined];
  }
  try {
    const checked = copied(value, "result", resultDepth);
    if (checked.problem === undefined) {
      return [true, checked.copy];
    }
    return [false, `${unplain}${checked.problem}`];
  } catch (error) {
    return [false, `${unplain}${reasonOf(error)}`];
  }
};

const settled = (
  requests: Requests,
  copied: Carrier,
  id: number,
  outcome: Promise<unknown>,
): void => {
  intrinsic.apply(intrinsic.settle, outcome, [
    (value: unknown) => {
      const [ok, copy] = answered(copied, value);
      answer(requests, id, ok, copy);
    },
    (reason: unknown) => {
      answer(requests, id, false, reasonOf(reason));
    },
  ]);
};

const deliver = (
  requests: Requests,
  copied: Carrier,
  provided: object | undefined,
  delivered: readonly unknown[],
): void => {
  const [id, caller, name, values] = delivered as Delivered;
  let offer: unknown;
  if (provided !== undefined && intrinsic.hasOwn(provided, name)) {
    offer = intrinsic.read(provided, name);
  }
  if (typeof offer !== "function") {
    answer(requests, id, false, `the provider offers no function named ${name}`);
    return;
  }
  const call = intrinsic.freeze({
    caller: intrinsic.freeze({ marketplace: caller.marketplace, plugin: caller.plugin }),
  });
  let outcome: Promise<unknown>;
  requests.answering(true);
  try {
    outcome = intrinsic.resolve(intrinsic.apply(offer, provided, [call, ...values]));
  } catch (error) {
    answer(requests, id, false, reasonOf(error));
    return;
  } finally {
    requests.answering(false);
  }
  settled(requests, copied, id, outcome);
};

const refuse = (requests: Requests): boolean => {
  const asked = intrinsic.parse(requests.taken()) as readonly Taken[];
  let index = 0;
  while (index < asked.length) {
    requests.settle((asked[index] as Taken).id, false, unanswered);
    index += 1;
  }
  return asked.length > 0;
};

const using =
  (calls: Calls) =>
  <T>(provider: string): T => {
    if (typeof provider !== "string") {
      throw new intrinsic.typeError("tx.use expects a plugin name");
    }
    const { connection } = calls;
    connection.permit(provider);
    const call = calling(calls, provider);
    return new intrinsic.proxy(intrinsic.freeze(intrinsic.create(null)), {
      get: (_target: object, key: string | symbol): unknown => {
        if (typeof key !== "string" || key === "then") {
          return;
        }
        return (...args: unknown[]): Promise<unknown> => connection.guarded(() => call(key, args));
      },
    }) as T;
  };

export interface Provision {
  readonly offered: typeof offered;
  readonly deliver: (
    requests: Requests,
    provided: object | undefined,
    delivered: readonly unknown[],
  ) => void;
  readonly use: (
    requests: Requests,
    connection: Connection,
    sealed: () => boolean,
  ) => <T>(provider: string) => T;
  readonly refuse: (requests: Requests) => boolean;
}

export function provision(copier: Carrier): Provision {
  return intrinsic.freeze({
    offered,
    deliver: (
      requests: Requests,
      provided: object | undefined,
      delivered: readonly unknown[],
    ): void => {
      deliver(requests, copier, provided, delivered);
    },
    use: (requests: Requests, connection: Connection, sealed: () => boolean) =>
      using({ requests, connection, copied: copier, sealed }),
    refuse,
  });
}
