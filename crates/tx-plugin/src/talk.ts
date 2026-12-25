import type { Received } from "./fetch.ts";
import type { Replies, Source } from "./reply.ts";

type Method = (...args: readonly unknown[]) => unknown;

type Notify = (kind: string, json: string, bytes?: Uint8Array) => void;

type Genuine = (value: unknown) => value is Uint8Array;

type Accepted = (id: number, empty: boolean) => Received;

type How = "sent" | "left";

interface Natives {
  readonly complain: (id: number, reason: unknown, slice: Method) => void;
}

interface Asked {
  readonly id: number;
  readonly request: object;
  readonly empty: boolean;
  readonly answer: Method;
  readonly finished: () => void;
}

interface Streaming {
  readonly iterator: object;
  next: unknown;
}

interface Exchange {
  readonly id: number;
  readonly method: string;
  readonly received: Received;
  readonly finished: () => void;
  over: How | undefined;
  settled: ((how: How) => void) | undefined;
  streaming: Streaming | undefined;
  source: Source | undefined;
  failed: boolean;
}

interface Wire {
  readonly natives: Natives | undefined;
  readonly notify: Notify;
  readonly replies: Replies;
  readonly accepted: Accepted;
  readonly exchanges: Map<number, Exchange>;
}

interface Talks {
  readonly begin: (asked: Asked) => void;
  readonly over: (id: number, how: How, whole: boolean) => void;
  readonly next: (id: number) => void;
  readonly take: (id: number) => void;
}

type Talker = (notify: Notify, genuine: Genuine, accepted: Accepted) => Talks;

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  freeze: Object.freeze,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  promise: Promise,
  chain: Promise.prototype.then,
  typeError: TypeError,
  slice: String.prototype.slice as Method,
});

const nothing = (): undefined => undefined;

const awaited = (
  value: unknown,
  settled: (value: unknown) => void,
  failed: (reason: unknown) => void,
): void => {
  const promise = new intrinsic.promise((resolve) => {
    resolve(value);
  });
  intrinsic.apply(intrinsic.chain, promise, [settled, failed]);
};

const closed = (iterator: object): unknown => {
  const method: unknown = intrinsic.read(iterator, "return");
  if (typeof method === "function") {
    return intrinsic.apply(method, iterator, []);
  }
  return undefined;
};

const returned = (exchange: Exchange): void => {
  const { streaming } = exchange;
  exchange.streaming = undefined;
  if (streaming !== undefined) {
    const closing = new intrinsic.promise((resolve) => {
      resolve(closed(streaming.iterator));
    });
    intrinsic.apply(intrinsic.chain, closing, [nothing, nothing]);
  }
};

const fail = (wire: Wire, exchange: Exchange, reason: unknown): void => {
  if (exchange.failed) {
    return;
  }
  exchange.failed = true;
  exchange.source = undefined;
  returned(exchange);
  if (exchange.over === undefined) {
    wire.natives?.complain(exchange.id, reason, intrinsic.slice);
  }
};

const attempt = (wire: Wire, exchange: Exchange, work: () => void): void => {
  try {
    work();
  } catch (thrown) {
    fail(wire, exchange, thrown);
  }
};

const settling = (
  wire: Wire,
  exchange: Exchange,
  value: unknown,
  work: (value: unknown) => void,
): void => {
  awaited(
    value,
    (settled) => {
      attempt(wire, exchange, () => {
        work(settled);
      });
    },
    (reason) => {
      fail(wire, exchange, reason);
    },
  );
};

const sent = (wire: Wire, exchange: Exchange): void => {
  const { id, source } = exchange;
  if (source === undefined) {
    return;
  }
  const { more, text, bytes } = wire.replies.part(source);
  if (!more) {
    exchange.source = undefined;
  }
  wire.notify("answer.part", intrinsic.stringify(intrinsic.orphan([id, more, text], null)), bytes);
};

const stepped = (wire: Wire, exchange: Exchange, step: unknown): void => {
  if (exchange.streaming === undefined) {
    return;
  }
  if (typeof step !== "object" || step === null) {
    throw new intrinsic.typeError("the iterator of the answer's body gave no result object");
  }
  if (intrinsic.read(step, "done")) {
    exchange.streaming = undefined;
    wire.notify("answer.end", intrinsic.stringify(exchange.id));
    return;
  }
  exchange.source = wire.replies.given(intrinsic.read(step, "value"));
  sent(wire, exchange);
};

const pulled = (wire: Wire, exchange: Exchange): void => {
  const { streaming } = exchange;
  if (streaming !== undefined) {
    const step = intrinsic.apply(streaming.next as Method, streaming.iterator, []);
    settling(wire, exchange, step, (value) => {
      stepped(wire, exchange, value);
    });
  }
};

const answered = (wire: Wire, exchange: Exchange, answer: unknown): void => {
  if (typeof answer !== "object" || answer === null) {
    throw new intrinsic.typeError("the listener's answer is not an object");
  }
  const { id, method } = exchange;
  const body: unknown = intrinsic.read(answer, "body");
  const iterator = wire.replies.iterator(body);
  if (iterator !== undefined) {
    exchange.streaming = { iterator, next: undefined };
    exchange.streaming.next = intrinsic.read(iterator, "next");
  }
  const { status, headers, form, length, source, unsent, gzip } = wire.replies.reply(
    method,
    answer,
    body,
  );
  if (exchange.over !== undefined) {
    returned(exchange);
    return;
  }
  if (iterator !== undefined && typeof exchange.streaming?.next !== "function") {
    throw new intrinsic.typeError("the iterator of the answer's body has no next function");
  }
  const begun = intrinsic.orphan([id, status, headers, form, length, gzip], null);
  wire.notify("answer", intrinsic.stringify(begun));
  exchange.source = source;
  if (unsent) {
    returned(exchange);
  }
};

const waited = (exchange: Exchange): (() => Promise<How>) => {
  let promise: Promise<How> | undefined;
  return () => {
    promise ??= new intrinsic.promise((resolve) => {
      if (exchange.over === undefined) {
        exchange.settled = resolve;
      } else {
        resolve(exchange.over);
      }
    });
    return promise;
  };
};

const begin = (wire: Wire, asked: Asked): void => {
  const { id, request, empty, answer, finished } = asked;
  const method = intrinsic.read(request, "method") as string;
  const received = wire.accepted(id, empty);
  const exchange: Exchange = {
    id,
    method,
    received,
    finished,
    over: undefined,
    settled: undefined,
    streaming: undefined,
    source: undefined,
    failed: false,
  };
  wire.exchanges.set(id, exchange);
  const incoming = intrinsic.freeze({
    method,
    url: intrinsic.read(request, "url"),
    headers: intrinsic.freeze(intrinsic.read(request, "headers")),
    body: received.body,
    wait: waited(exchange),
  });
  attempt(wire, exchange, () => {
    settling(wire, exchange, intrinsic.apply(answer, undefined, [incoming]), (value) => {
      answered(wire, exchange, value);
    });
  });
};

const ended = (wire: Wire, exchange: Exchange, how: How, whole: boolean): void => {
  exchange.over = how;
  exchange.source = undefined;
  wire.exchanges.delete(exchange.id);
  exchange.received.over(whole);
  exchange.settled?.(how);
  returned(exchange);
  exchange.finished();
};

const talking =
  (natives: Natives | undefined, replying: (genuine: Genuine) => Replies): Talker =>
  (notify, genuine, accepted) => {
    const replies = replying(genuine);
    const wire: Wire = { natives, notify, replies, accepted, exchanges: new Map() };
    const going =
      (work: (wire: Wire, exchange: Exchange) => void) =>
      (id: number): void => {
        const exchange = wire.exchanges.get(id);
        if (exchange !== undefined) {
          attempt(wire, exchange, () => {
            work(wire, exchange);
          });
        }
      };
    return intrinsic.freeze({
      begin: (asked: Asked): void => {
        begin(wire, asked);
      },
      over: (id: number, how: How, whole: boolean): void => {
        const exchange = wire.exchanges.get(id);
        if (exchange !== undefined) {
          ended(wire, exchange, how, whole);
        }
      },
      next: going(pulled),
      take: going(sent),
    });
  };

export type { Accepted, How, Talker, Talks };
export { talking };
