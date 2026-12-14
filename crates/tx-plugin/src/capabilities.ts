interface Answer {
  readonly id: number;
  readonly ok: boolean;
  readonly json: string;
  readonly bytes: Uint8Array | undefined;
}

interface Pending {
  readonly kind: string;
  readonly resolve: (value: unknown) => void;
  readonly reject: (reason: unknown) => void;
}

interface Link {
  readonly ask: Ask;
  readonly copier: Copier;
  readonly pending: Map<number, Pending>;
  next: number;
}

type Copier = (value: unknown, path?: string) => { problem: string | undefined; copy: unknown };

const intrinsic = Object.freeze({
  read: Reflect.get,
  freeze: Object.freeze,
  keys: Object.keys,
  descriptor: Object.getOwnPropertyDescriptor,
  isArray: Array.isArray,
  stringify: JSON.stringify,
  parse: JSON.parse,
  promise: Promise,
  error: Error,
  typeError: TypeError,
  bytes: Uint8Array,
  from: Array.from,
  finite: Number.isFinite,
});

const invalid = (message: string): Promise<never> =>
  intrinsic.promise.reject(new intrinsic.typeError(message));

const guarded = (work: () => Promise<unknown>): Promise<unknown> => {
  try {
    return work();
  } catch (thrown) {
    return intrinsic.promise.reject(thrown);
  }
};

const plain = (bytes: Uint8Array | undefined): readonly number[] | undefined => {
  if (bytes === undefined) {
    return;
  }
  return intrinsic.from(bytes);
};

const ask = (link: Link, kind: string, json: string, bytes?: Uint8Array): Promise<unknown> => {
  link.next += 1;
  const id = link.next;
  return new intrinsic.promise((resolve, reject) => {
    const refused = link.ask(id, kind, json, plain(bytes));
    if (refused === undefined) {
      link.pending.set(id, { kind, resolve, reject });
    } else {
      reject(new intrinsic.error(refused));
    }
  });
};

const tell = (link: Link, kind: string, value: string): void => {
  const refused = link.ask(0, kind, intrinsic.stringify(value), undefined);
  if (refused !== undefined) {
    throw new intrinsic.error(refused);
  }
};

const optionalText = (value: unknown): boolean => value === undefined || typeof value === "string";

const texts = (value: unknown): boolean => {
  if (value === undefined) {
    return true;
  }
  if (!intrinsic.isArray(value)) {
    return false;
  }
  const length: unknown = intrinsic.read(value, "length");
  for (let index = 0; typeof length === "number" && index < length; index += 1) {
    if (typeof intrinsic.read(value, index) !== "string") {
      return false;
    }
  }
  return true;
};

const record = (value: unknown): Record<string, string> | undefined => {
  if (value === undefined) {
    return {};
  }
  if (typeof value !== "object" || value === null || intrinsic.isArray(value)) {
    return undefined;
  }
  const copy: Record<string, string> = {};
  for (const name of intrinsic.keys(value)) {
    const field: unknown = intrinsic.read(value, name);
    if (typeof field !== "string") {
      return undefined;
    }
    copy[name] = field;
  }
  return copy;
};

const fetching = (link: Link, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.fetch expects a request object");
  }
  const url: unknown = intrinsic.read(request, "url");
  const method: unknown = intrinsic.read(request, "method");
  const headers = record(intrinsic.read(request, "headers"));
  const body: unknown = intrinsic.read(request, "body");
  if (typeof url !== "string") {
    return invalid("tx.fetch expects request.url to be a string");
  }
  if (!optionalText(method)) {
    return invalid("tx.fetch expects request.method to be a string");
  }
  if (headers === undefined) {
    return invalid("tx.fetch expects request.headers to be an object of strings");
  }
  if (body instanceof intrinsic.bytes) {
    return ask(link, "fetch", intrinsic.stringify({ url, method, headers }), body);
  }
  if (!optionalText(body)) {
    return invalid("tx.fetch expects request.body to be a string or a Uint8Array");
  }
  return ask(link, "fetch", intrinsic.stringify({ url, method, headers, body }));
};

const running = (link: Link, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.exec expects a request object");
  }
  const program: unknown = intrinsic.read(request, "program");
  const args: unknown = intrinsic.read(request, "args");
  const cwd: unknown = intrinsic.read(request, "cwd");
  const stdin: unknown = intrinsic.read(request, "stdin");
  const attach: unknown = intrinsic.read(request, "attach");
  if (typeof program !== "string") {
    return invalid("tx.exec expects request.program to be a string");
  }
  if (!texts(args)) {
    return invalid("tx.exec expects request.args to be an array of strings");
  }
  if (!(optionalText(cwd) && optionalText(stdin))) {
    return invalid("tx.exec expects request.cwd and request.stdin to be strings");
  }
  if (attach !== undefined && typeof attach !== "boolean") {
    return invalid("tx.exec expects request.attach to be a boolean");
  }
  return ask(link, "exec", intrinsic.stringify({ program, args, cwd, stdin, attach }));
};

const storing = (link: Link, op: string, key: unknown, value?: unknown): Promise<unknown> => {
  if (typeof key !== "string") {
    return invalid(`tx.storage.${op} expects a string key`);
  }
  if (op !== "write") {
    return ask(link, "storage", intrinsic.stringify({ op, key }));
  }
  const checked = link.copier(value, "value");
  if (checked.problem !== undefined) {
    return invalid(`tx.storage.write cannot store the value: ${checked.problem}`);
  }
  return ask(link, "storage", intrinsic.stringify({ op, key, value: checked.copy }));
};

const sleeping = (link: Link, ms: unknown): Promise<unknown> => {
  if (!intrinsic.finite(ms)) {
    return invalid("tx.sleep expects a finite number of milliseconds");
  }
  return ask(link, "sleep", intrinsic.stringify(ms));
};

const listing = (link: Link, prefix: unknown): Promise<unknown> => {
  if (prefix === undefined) {
    return ask(link, "storage", intrinsic.stringify({ op: "list" }));
  }
  if (typeof prefix !== "string") {
    return invalid("tx.storage.list expects a string prefix");
  }
  return ask(link, "storage", intrinsic.stringify({ op: "list", prefix }));
};

const capabilities = (link: Link) => ({
  clipboard: Object.freeze({
    write: (text: string): void => {
      if (typeof text !== "string") {
        throw new intrinsic.typeError("tx.clipboard.write expects a string");
      }
      tell(link, "clipboard", text);
    },
  }),
  storage: Object.freeze({
    read: (key: string): Promise<unknown> => guarded(() => storing(link, "read", key)),
    write: (key: string, value: unknown): Promise<void> =>
      guarded(() => storing(link, "write", key, value)) as Promise<void>,
    remove: (key: string): Promise<void> =>
      guarded(() => storing(link, "remove", key)) as Promise<void>,
    list: (prefix?: string): Promise<readonly string[]> =>
      guarded(() => listing(link, prefix)) as Promise<readonly string[]>,
  }),
  fetch: (request: FetchRequest): Promise<FetchResponse> =>
    guarded(() => fetching(link, request)) as Promise<FetchResponse>,
  exec: (request: ExecRequest): Promise<ExecResult> =>
    guarded(() => running(link, request)) as Promise<ExecResult>,
  sleep: (ms: number): Promise<void> => guarded(() => sleeping(link, ms)) as Promise<void>,
  plugins: Object.freeze({
    list: (): Promise<readonly PluginInfo[]> =>
      guarded(() => ask(link, "list", "null")) as Promise<readonly PluginInfo[]>,
    open: (name: string): void => {
      if (typeof name !== "string") {
        throw new intrinsic.typeError("tx.plugins.open expects a plugin name");
      }
      tell(link, "open", name);
    },
  }),
});

const frozenEach = (values: unknown): unknown => {
  if (intrinsic.isArray(values)) {
    for (const value of values) {
      intrinsic.freeze(value);
    }
  }
  return intrinsic.freeze(values);
};

const delivered = (kind: string, json: string, bytes: Uint8Array | undefined): unknown => {
  if (kind === "sleep") {
    return undefined;
  }
  const value: unknown = intrinsic.parse(json);
  if (kind === "storage") {
    const keys: unknown = intrinsic.descriptor(value as object, "keys")?.value;
    if (intrinsic.isArray(keys)) {
      return intrinsic.freeze(keys);
    }
    const text: unknown = intrinsic.descriptor(value as object, "text")?.value;
    if (typeof text !== "string") {
      return undefined;
    }
    return intrinsic.parse(text);
  }
  if (kind === "fetch" && typeof value === "object" && value !== null) {
    return intrinsic.freeze({
      status: intrinsic.read(value, "status"),
      headers: intrinsic.freeze(intrinsic.read(value, "headers")),
      bytes,
      text: intrinsic.read(value, "text"),
    });
  }
  return frozenEach(value);
};

const settle = (link: Link, answer: Answer): void => {
  const waiting = link.pending.get(answer.id);
  if (waiting === undefined) {
    return;
  }
  link.pending.delete(answer.id);
  if (answer.ok) {
    waiting.resolve(
      guarded(() => intrinsic.promise.resolve(delivered(waiting.kind, answer.json, answer.bytes))),
    );
  } else {
    waiting.reject(new intrinsic.error(answer.json));
  }
};

export type Ask = (
  id: number,
  kind: string,
  json: string,
  bytes: readonly number[] | undefined,
) => string | undefined;

export interface Connection {
  readonly api: ReturnType<typeof capabilities>;
  readonly permit: (provider: string) => void;
  readonly guarded: typeof guarded;
  readonly settle: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined) => void;
  readonly waiting: () => boolean;
}

export const connect = (request: Ask, copier: Copier): Connection => {
  const link: Link = { ask: request, copier, pending: new Map(), next: 0 };
  return Object.freeze({
    api: capabilities(link),
    permit: (provider: string): void => {
      tell(link, "use", provider);
    },
    guarded,
    settle: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined): void => {
      settle(link, { id, ok, json, bytes });
    },
    waiting: (): boolean => link.pending.size > 0,
  });
};
