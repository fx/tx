import { described } from "./describe.ts";
import { intrinsic } from "./intrinsic.ts";
import { queue } from "./queue.ts";
import type { Runner } from "./runner.ts";

interface Rejection {
  readonly reason: unknown;
  readonly preventDefault: () => void;
}

interface Port {
  onmessage: (() => void) | null;
  readonly postMessage: (message: null) => void;
}

type Pair = new () => { readonly port1: Port; readonly port2: Port };

interface Received {
  readonly data: unknown;
}

interface Events {
  message: Received;
  unhandledrejection: Rejection;
}

type Listen = <Kind extends keyof Events>(
  kind: Kind,
  listener: (event: Events[Kind]) => void,
) => void;

const BEGIN = '["begin"]';

const record = <Fields extends object>(): Partial<Fields> => intrinsic.create(null);

const failure = (cause: string, message: string, stack: string | null): object => {
  const fields = record<{ cause: string; message: string; stack: string | null }>();
  fields.cause = cause;
  fields.message = message;
  fields.stack = stack;
  return fields;
};

type Settled =
  | { readonly state: "pending" }
  | { readonly state: "fulfilled"; readonly value: unknown }
  | { readonly state: "rejected"; readonly reason: unknown };

const promised = (value: unknown): value is Promise<unknown> => {
  try {
    return value instanceof intrinsic.promise;
  } catch {
    return false;
  }
};

const watch = (outcome: unknown): (() => Settled) => {
  if (!promised(outcome)) {
    return () => ({ state: "fulfilled", value: outcome });
  }
  let settled: Settled = { state: "pending" };
  outcome.then(
    (value: unknown) => {
      settled = { state: "fulfilled", value };
    },
    (reason: unknown) => {
      settled = { state: "rejected", reason };
    },
  );
  return () => settled;
};

const shared = (buffer: ArrayBufferLike): boolean => {
  const measure = intrinsic.shared;
  if (measure === undefined) {
    return false;
  }
  try {
    intrinsic.apply(measure, buffer, []);
    return true;
  } catch {
    return false;
  }
};

const cloneable = (given: Uint8Array): Uint8Array => {
  const length = intrinsic.apply(intrinsic.length, given, []);
  if (length === 0) {
    return new intrinsic.bytes();
  }
  if (!shared(intrinsic.apply(intrinsic.buffer, given, []))) {
    return given;
  }
  const copy = new intrinsic.bytes(length);
  intrinsic.apply(intrinsic.set, copy, [given]);
  return copy;
};

type Message = string | object;

export interface Scope {
  readonly postMessage: (message: Message) => void;
  readonly addEventListener: Listen;
}

export class Channel {
  readonly #post: (message: Message) => void;
  readonly #waiting = queue<() => void>();
  readonly #tick: () => void;
  readonly #rejections = queue<{ readonly reason: unknown }>();
  readonly #runner: Runner;
  readonly #listen: Listen;
  #begin: (() => void) | undefined;

  constructor(scope: Scope, runner: Runner) {
    this.#post = scope.postMessage.bind(scope);
    this.#listen = scope.addEventListener.bind(scope) as Listen;
    const pair = intrinsic.read(scope, "MessageChannel") as Pair;
    const { port1, port2 } = new pair();
    port1.onmessage = (): void => {
      this.#waiting.take()?.();
    };
    this.#tick = (): void => port2.postMessage(null);
    this.#listen("unhandledrejection", (event: Rejection): void => {
      this.#rejections.add({ reason: event.reason });
      event.preventDefault();
    });
    this.#runner = runner;
  }

  receive(handler: (data: unknown) => void): void {
    this.#listen("message", (event: Received): void => {
      if (event.data === BEGIN) {
        const begin = this.#begin;
        this.#begin = undefined;
        begin?.();
      } else if (this.#begin === undefined) {
        handler(event.data);
      }
    });
  }

  ready(begin: () => void): void {
    this.#begin = begin;
    this.send("ready", "true");
  }

  after(then: () => void): void {
    this.#waiting.add(() => {
      this.#waiting.add(then);
      this.#tick();
    });
    this.#tick();
  }

  unlessRejected(then: () => void): void {
    this.after(() => {
      const unhandled = this.unhandled();
      if (unhandled === undefined) {
        then();
      } else {
        this.fail("exception", unhandled.reason);
      }
    });
  }

  forget(): void {
    this.#rejections.clear();
  }

  unhandled(): { readonly reason: unknown } | undefined {
    const rejected = this.#rejections.take();
    if (rejected === undefined) {
      return undefined;
    }
    this.#rejections.clear();
    return { reason: rejected.reason };
  }

  send(kind: string, payload: string): void {
    this.#post(`{"${kind}":${payload}}`);
  }

  request(header: string, bytes: Uint8Array | undefined): void {
    const fields = record<{ request: string; bytes: Uint8Array }>();
    fields.request = header;
    if (bytes !== undefined) {
      fields.bytes = cloneable(bytes);
    }
    this.#post(fields);
  }

  fail(cause: string, value: unknown): void {
    const refused = this.#runner.refusal(value);
    if (refused !== undefined) {
      const fields = record<{ refused: unknown }>();
      fields.refused = refused;
      this.send("failure", intrinsic.stringify(fields));
      return;
    }
    const { message, stack } = described(value);
    this.send("failure", intrinsic.stringify(failure(cause, message, stack ?? null)));
  }

  problem(cause: string, message: string): void {
    this.send("failure", intrinsic.stringify(failure(cause, message, null)));
  }
}

export type { Settled };
export { record, watch };
