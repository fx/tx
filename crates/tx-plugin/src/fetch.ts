interface Arrived {
  readonly id: number;
  readonly ok: boolean;
  readonly json: string;
  readonly bytes: Uint8Array | undefined;
}

type Step = IteratorResult<FetchChunk, undefined>;

interface Waiter {
  readonly resolve: (step: Step) => void;
  readonly reject: (reason: unknown) => void;
}

interface Line<T> {
  readonly add: (value: T) => void;
  readonly take: () => T | undefined;
  readonly clear: () => void;
}

interface Flow {
  readonly id: number;
  readonly chunks: Line<FetchChunk>;
  readonly waiters: Line<Waiter>;
  ended: boolean;
  failure: Error | undefined;
  settled: boolean;
}

type Notify = (kind: string, json: string) => void;

type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Genuine = (value: unknown) => value is Uint8Array;

interface Open {
  readonly notify: Notify;
  readonly flows: Map<number, Flow>;
}

interface Fetching {
  readonly fetch: Fetch;
  readonly opened: (id: number, value: object) => FetchStream;
  readonly arrive: (arrived: Arrived) => void;
  readonly open: () => boolean;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  keys: Object.keys,
  isArray: Array.isArray,
  freeze: Object.freeze,
  create: Object.create,
  remove: Reflect.deleteProperty,
  descriptor: Object.getOwnPropertyDescriptor,
  stringify: JSON.stringify,
  parse: JSON.parse,
  promise: Promise,
  error: Error,
  typeError: TypeError,
  bytes: Uint8Array,
  iterator: Symbol.asyncIterator,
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

const optionalText = (value: unknown): boolean => value === undefined || typeof value === "string";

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

const requested = (asking: Asking, genuine: Genuine, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.fetch expects a request object");
  }
  const url: unknown = intrinsic.read(request, "url");
  const method: unknown = intrinsic.read(request, "method");
  const headers = record(intrinsic.read(request, "headers"));
  const body: unknown = intrinsic.read(request, "body");
  const stream: unknown = intrinsic.read(request, "stream");
  if (typeof url !== "string") {
    return invalid("tx.fetch expects request.url to be a string");
  }
  if (!optionalText(method)) {
    return invalid("tx.fetch expects request.method to be a string");
  }
  if (headers === undefined) {
    return invalid("tx.fetch expects request.headers to be an object of strings");
  }
  if (stream !== undefined && typeof stream !== "boolean") {
    return invalid("tx.fetch expects request.stream to be a boolean");
  }
  let kind = "fetch";
  if (stream === true) {
    kind = "stream";
  }
  if (genuine(body)) {
    return asking(kind, intrinsic.stringify({ url, method, headers }), body);
  }
  if (!optionalText(body)) {
    return invalid("tx.fetch expects request.body to be a string or a Uint8Array");
  }
  return asking(kind, intrinsic.stringify({ url, method, headers, body }));
};

const line = <T>(): Line<T> => {
  const held: Record<number, T> = intrinsic.create(null);
  let first = 0;
  let next = 0;
  return intrinsic.freeze({
    add: (value: T): void => {
      held[next] = value;
      next += 1;
    },
    take: (): T | undefined => {
      if (first === next) {
        return undefined;
      }
      const value = held[first];
      intrinsic.remove(held, first);
      first += 1;
      return value;
    },
    clear: (): void => {
      while (first < next) {
        intrinsic.remove(held, first);
        first += 1;
      }
    },
  });
};

const finished: Step = intrinsic.freeze({ done: true, value: undefined });

const taken = (open: Open, flow: Flow, chunk: FetchChunk): Step => {
  if (open.flows.has(flow.id)) {
    open.notify("taken", intrinsic.stringify([flow.id, chunk.bytes.length]));
  }
  return intrinsic.freeze({ done: false, value: chunk });
};

const pull = (open: Open, flow: Flow): Promise<Step> => {
  if (flow.settled) {
    return intrinsic.promise.resolve(finished);
  }
  const chunk = flow.chunks.take();
  if (chunk !== undefined) {
    return intrinsic.promise.resolve(taken(open, flow, chunk));
  }
  if (flow.failure !== undefined) {
    flow.settled = true;
    return intrinsic.promise.reject(flow.failure);
  }
  if (flow.ended) {
    flow.settled = true;
    return intrinsic.promise.resolve(finished);
  }
  return new intrinsic.promise((resolve, reject) => {
    flow.waiters.add({ resolve, reject });
  });
};

const release = (flow: Flow): void => {
  for (let waiter = flow.waiters.take(); waiter !== undefined; waiter = flow.waiters.take()) {
    flow.settled = true;
    waiter.resolve(finished);
  }
};

const shut = (open: Open, flow: Flow): void => {
  if (flow.settled) {
    return;
  }
  flow.settled = true;
  flow.chunks.clear();
  if (open.flows.delete(flow.id)) {
    open.notify("close", intrinsic.stringify(flow.id));
  }
  release(flow);
};

const failed = (open: Open, flow: Flow, message: string): void => {
  open.flows.delete(flow.id);
  flow.chunks.clear();
  flow.failure = new intrinsic.error(message);
  const waiter = flow.waiters.take();
  if (waiter !== undefined) {
    flow.settled = true;
    waiter.reject(flow.failure);
    release(flow);
  }
};

const arrive = (open: Open, arrived: Arrived): void => {
  const flow = open.flows.get(arrived.id);
  if (flow === undefined) {
    return;
  }
  if (!arrived.ok) {
    failed(open, flow, arrived.json);
    return;
  }
  const value: object = intrinsic.parse(arrived.json);
  if (intrinsic.descriptor(value, "end") !== undefined) {
    open.flows.delete(flow.id);
    flow.ended = true;
    release(flow);
    return;
  }
  const chunk: FetchChunk = intrinsic.freeze({
    bytes: arrived.bytes ?? new intrinsic.bytes(0),
    text: intrinsic.read(value, "text") as string,
  });
  const waiter = flow.waiters.take();
  if (waiter === undefined) {
    flow.chunks.add(chunk);
  } else {
    waiter.resolve(taken(open, flow, chunk));
  }
};

const opened = (open: Open, id: number, value: object): FetchStream => {
  const flow: Flow = {
    id,
    chunks: line(),
    waiters: line(),
    ended: false,
    failure: undefined,
    settled: false,
  };
  open.flows.set(id, flow);
  const body: AsyncIterableIterator<FetchChunk> = intrinsic.freeze({
    next: (): Promise<Step> => guarded(() => pull(open, flow)),
    return: (): Promise<Step> =>
      guarded(() => {
        shut(open, flow);
        return intrinsic.promise.resolve(finished);
      }),
    [intrinsic.iterator]: (): AsyncIterableIterator<FetchChunk> => body,
  });
  return intrinsic.freeze({
    status: intrinsic.read(value, "status") as number,
    headers: intrinsic.freeze(intrinsic.read(value, "headers") as Record<string, string>),
    body,
    close: (): void => {
      shut(open, flow);
    },
  });
};

const fetching = (asking: Asking, notify: Notify, genuine: Genuine): Fetching => {
  const open: Open = { notify, flows: new Map() };
  return intrinsic.freeze({
    fetch: ((request: FetchRequest): Promise<unknown> =>
      guarded(() => requested(asking, genuine, request))) as Fetch,
    opened: (id: number, value: object): FetchStream => opened(open, id, value),
    arrive: (arrived: Arrived): void => {
      arrive(open, arrived);
    },
    open: (): boolean => open.flows.size > 0,
  });
};

export type { Fetching };
export { fetching };
