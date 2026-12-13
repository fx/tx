import { described } from "./describe.ts";
import { intrinsic } from "./intrinsic.ts";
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

interface Queue<T> {
  readonly add: (value: T) => void;
  readonly take: () => T | undefined;
  readonly clear: () => void;
}

const queue = <T>(): Queue<T> => {
  const held: Record<number, T | undefined> = intrinsic.create(null);
  let first = 0;
  let next = 0;
  return {
    add: (value: T): void => {
      held[next] = value;
      next += 1;
    },
    take: (): T | undefined => {
      if (first === next) {
        return undefined;
      }
      const value = held[first];
      held[first] = undefined;
      first += 1;
      return value;
    },
    clear: (): void => {
      first = next;
    },
  };
};

const record = <Fields extends object>(): Partial<Fields> => intrinsic.create(null);

const failure = (cause: string, message: string, stack: string | null): object => {
  const fields = record<{ cause: string; message: string; stack: string | null }>();
  fields.cause = cause;
  fields.message = message;
  fields.stack = stack;
  return fields;
};

export interface Scope {
  readonly postMessage: (message: string) => void;
  readonly addEventListener: Listen;
}

export class Channel {
  readonly #post: (message: string) => void;
  readonly #waiting = queue<() => void>();
  readonly #tick: () => void;
  readonly #rejections = queue<{ readonly reason: unknown }>();
  readonly #runner: Runner;
  readonly #listen: Listen;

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
    this.#listen("message", (event: Received): void => handler(event.data));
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

export { record };
