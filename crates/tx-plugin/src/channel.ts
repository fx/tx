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

export interface Received {
  readonly data: unknown;
}

export interface Scope {
  readonly postMessage: (message: string) => void;
  onmessage: ((event: Received) => void) | null;
  onunhandledrejection: ((event: Rejection) => void) | null;
}

export class Channel {
  readonly #post: (message: string) => void;
  readonly #waiting: (() => void)[] = [];
  readonly #tick: () => void;
  readonly #rejections: unknown[] = [];
  readonly #runner: Runner;

  constructor(scope: Scope, runner: Runner) {
    this.#post = scope.postMessage.bind(scope);
    const pair = intrinsic.read(scope, "MessageChannel") as Pair;
    const { port1, port2 } = new pair();
    port1.onmessage = (): void => {
      this.#waiting.shift()?.();
    };
    this.#tick = (): void => port2.postMessage(null);
    scope.onunhandledrejection = (event: Rejection): void => {
      this.#rejections.push(event.reason);
      event.preventDefault();
    };
    this.#runner = runner;
  }

  after(then: () => void): void {
    this.#waiting.push(then);
    this.#tick();
  }

  forget(): void {
    this.#rejections.length = 0;
  }

  unhandled(): { readonly reason: unknown } | undefined {
    if (this.#rejections.length === 0) {
      return undefined;
    }
    const [reason] = this.#rejections;
    this.#rejections.length = 0;
    return { reason };
  }

  send(kind: string, payload: string): void {
    this.#post(`{"${kind}":${payload}}`);
  }

  fail(cause: string, value: unknown): void {
    const refused = this.#runner.refusal(value);
    if (refused !== undefined) {
      this.send("failure", intrinsic.stringify({ refused }));
      return;
    }
    const { message, stack } = described(value);
    this.send("failure", intrinsic.stringify({ cause, message, stack: stack ?? null }));
  }

  problem(cause: string, message: string): void {
    this.send("failure", intrinsic.stringify({ cause, message, stack: null }));
  }
}
