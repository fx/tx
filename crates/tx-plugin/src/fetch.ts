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
  readonly empty: () => boolean;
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

interface Open {
  readonly notify: Notify;
  readonly flows: Map<number, Flow>;
}

interface Received {
  readonly body: AsyncIterableIterator<FetchChunk>;
  readonly over: (whole: boolean) => void;
}

interface Fetching {
  readonly opened: (id: number, value: object) => FetchStream;
  readonly accepted: (id: number, empty: boolean) => Received;
  readonly arrive: (arrived: Arrived) => void;
  readonly open: () => boolean;
}

const typed = Reflect.getPrototypeOf(Uint8Array.prototype) as object;

const sized = Reflect.getOwnPropertyDescriptor(typed, "length") as PropertyDescriptor;

const intrinsic = Object.freeze({
  apply: Reflect.apply,
  length: sized.get as () => number,
  read: Reflect.get,
  freeze: Object.freeze,
  create: Object.create,
  remove: Reflect.deleteProperty,
  descriptor: Object.getOwnPropertyDescriptor,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  parse: JSON.parse,
  promise: Promise,
  error: Error,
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
    empty: (): boolean => first === next,
  });
};

const UNTAKEN = "the request ended before the plugin had taken its whole body";

const finished: Step = intrinsic.freeze({ done: true, value: undefined });

const taken = (open: Open, flow: Flow, chunk: FetchChunk): Step => {
  if (open.flows.has(flow.id)) {
    const length = intrinsic.apply(intrinsic.length, chunk.bytes, []);
    open.notify("taken", intrinsic.stringify(intrinsic.orphan([flow.id, length], null)));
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

const complete = (open: Open, flow: Flow): void => {
  open.flows.delete(flow.id);
  flow.ended = true;
  release(flow);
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
    complete(open, flow);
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

const flowing = (id: number, ended: boolean): Flow => ({
  id,
  chunks: line(),
  waiters: line(),
  ended,
  failure: undefined,
  settled: false,
});

const iterated = (open: Open, flow: Flow): AsyncIterableIterator<FetchChunk> => {
  const body: AsyncIterableIterator<FetchChunk> = intrinsic.freeze({
    next: (): Promise<Step> => guarded(() => pull(open, flow)),
    return: (): Promise<Step> =>
      guarded(() => {
        shut(open, flow);
        return intrinsic.promise.resolve(finished);
      }),
    [intrinsic.iterator]: (): AsyncIterableIterator<FetchChunk> => body,
  });
  return body;
};

const opened = (open: Open, id: number, value: object): FetchStream => {
  const flow = flowing(id, false);
  open.flows.set(id, flow);
  return intrinsic.freeze({
    status: intrinsic.read(value, "status") as number,
    headers: intrinsic.freeze(intrinsic.read(value, "headers") as Record<string, string>),
    body: iterated(open, flow),
    close: (): void => {
      shut(open, flow);
    },
  });
};

const accepted = (open: Open, id: number, empty: boolean): Received => {
  const flow = flowing(id, empty);
  if (!empty) {
    open.flows.set(id, flow);
  }
  return intrinsic.freeze({
    body: iterated(open, flow),
    over: (whole: boolean): void => {
      if (whole) {
        complete(open, flow);
      }
      const settled = flow.settled || (flow.ended && flow.chunks.empty());
      if (!settled && flow.failure === undefined) {
        failed(open, flow, UNTAKEN);
      }
    },
  });
};

const fetching = (notify: Notify): Fetching => {
  const open: Open = { notify, flows: new Map() };
  return intrinsic.freeze({
    opened: (id: number, value: object): FetchStream => opened(open, id, value),
    accepted: (id: number, empty: boolean): Received => accepted(open, id, empty),
    arrive: (arrived: Arrived): void => {
      arrive(open, arrived);
    },
    open: (): boolean => open.flows.size > 0,
  });
};

export type { Fetching, Received };
export { fetching };
