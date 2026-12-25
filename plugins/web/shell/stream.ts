import { splitter } from "./chunks.ts";
import { free, hold, keep } from "./life.ts";

type Step = IteratorResult<FetchChunk, undefined>;

interface Source {
  readonly bytes: ReadableStream<Uint8Array>;
  readonly drop: () => void;
  readonly unread: (cause: unknown) => Error;
}

interface Flow {
  readonly source: Source;
  readonly reader: ReadableStreamDefaultReader<Uint8Array>;
  readonly split: ReturnType<typeof splitter>;
  readonly chunks: FetchChunk[];
  readonly waiters: PromiseWithResolvers<Step>[];
  readonly stop: () => void;
  readonly forget: () => void;
  held: number;
  reading: boolean;
  over: boolean;
  settled: boolean;
  failure: Error | undefined;
}

const MOST_BYTES = 4_194_304;
const MOST_CHUNKS = 256;
const FINISHED: Step = Object.freeze({ done: true, value: undefined });

const settle = (flow: Flow): void => {
  flow.settled = true;
  free(flow.stop);
  flow.forget();
  flow.chunks.length = 0;
  for (const waiter of flow.waiters.splice(0)) {
    waiter.resolve(FINISHED);
  }
};

const fail = (flow: Flow, cause: unknown): void => {
  if (flow.settled) {
    return;
  }
  flow.over = true;
  free(flow.stop);
  flow.chunks.length = 0;
  flow.failure = flow.source.unread(cause);
  const waiter = flow.waiters.shift();
  if (waiter !== undefined) {
    waiter.reject(flow.failure);
    settle(flow);
  }
};

const arrived = (flow: Flow, bytes: Uint8Array | undefined): void => {
  if (flow.settled) {
    return;
  }
  flow.reading = false;
  free(flow.stop);
  flow.over = bytes === undefined;
  for (const value of flow.split(bytes)) {
    const waiter = flow.waiters.shift();
    if (waiter === undefined) {
      flow.held += value.bytes.length;
      flow.chunks.push(value);
    } else {
      waiter.resolve(Object.freeze({ done: false, value }));
    }
  }
  if (flow.over && flow.waiters.length > 0) {
    settle(flow);
  }
  pump(flow);
};

const pump = (flow: Flow): void => {
  const full = flow.held >= MOST_BYTES || flow.chunks.length >= MOST_CHUNKS;
  if (!(full || flow.reading || flow.over || flow.settled)) {
    flow.reading = true;
    hold(flow.stop);
    flow.reader.read().then(
      ({ value }) => arrived(flow, value),
      (cause: unknown) => fail(flow, cause),
    );
  }
};

const next = (flow: Flow): Promise<Step> => {
  const value = flow.chunks.shift();
  if (value !== undefined) {
    flow.held -= value.bytes.length;
    pump(flow);
    return Promise.resolve(Object.freeze({ done: false, value }));
  }
  if (flow.settled) {
    return Promise.resolve(FINISHED);
  }
  if (flow.over) {
    settle(flow);
    if (flow.failure !== undefined) {
      return Promise.reject(flow.failure);
    }
    return Promise.resolve(FINISHED);
  }
  const waiter = Promise.withResolvers<Step>();
  flow.waiters.push(waiter);
  return waiter.promise;
};

const close = (flow: Flow): void => {
  if (!flow.settled) {
    settle(flow);
    flow.source.drop();
  }
};

export const flowing = (source: Source): Pick<FetchStream, "body" | "close"> => {
  const stop = (): void => close(flow);
  const flow: Flow = {
    source,
    reader: source.bytes.getReader(),
    split: splitter(),
    chunks: [],
    waiters: [],
    stop,
    forget: keep(stop, source.drop),
    held: 0,
    reading: false,
    over: false,
    settled: false,
    failure: undefined,
  };
  const body: AsyncIterableIterator<FetchChunk> = Object.freeze({
    next: () => next(flow),
    return: (): Promise<Step> => {
      close(flow);
      return Promise.resolve(FINISHED);
    },
    [Symbol.asyncIterator]: () => body,
  });
  pump(flow);
  return { body, close: stop };
};
