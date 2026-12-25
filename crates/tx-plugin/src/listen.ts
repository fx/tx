import type { Accepted, How, Talker, Talks } from "./talk.ts";

type Asking = (kind: string, json: string) => Promise<unknown>;

type Notify = (kind: string, json: string, bytes?: Uint8Array) => void;

type Genuine = (value: unknown) => value is Uint8Array;

type Method = (...args: readonly unknown[]) => unknown;

interface Settler {
  readonly resolve: () => void;
  readonly reject: (reason: unknown) => void;
}

interface Door {
  readonly id: number;
  readonly answer: Method;
  active: number;
  closed: boolean;
  failure: Error | undefined;
  settler: Settler | undefined;
}

interface Wire {
  readonly asking: Asking;
  readonly notify: Notify;
  readonly talks: Talks;
  readonly doors: Map<number, Door>;
}

interface Listening {
  readonly listen: (request: ListenRequest) => Promise<Listener>;
  readonly heard: (id: number, json: string) => void;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  freeze: Object.freeze,
  stringify: JSON.stringify,
  parse: JSON.parse,
  promise: Promise,
  chain: Promise.prototype.then,
  error: Error,
  typeError: TypeError,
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

const settle = (door: Door): void => {
  const { settler, failure } = door;
  if (settler === undefined) {
    return;
  }
  if (failure !== undefined) {
    settler.reject(failure);
  } else if (door.closed && door.active === 0) {
    settler.resolve();
  }
};

const finished = (wire: Wire, door: Door, message: string | undefined): void => {
  wire.doors.delete(door.id);
  if (door.closed) {
    return;
  }
  door.closed = true;
  if (message !== undefined) {
    door.failure = new intrinsic.error(message);
  }
  settle(door);
};

const opened = (wire: Wire, answer: Method, id: number, address: string): Listener => {
  const door: Door = {
    id,
    answer,
    active: 0,
    closed: false,
    failure: undefined,
    settler: undefined,
  };
  wire.doors.set(id, door);
  let promise: Promise<void> | undefined;
  return intrinsic.freeze({
    address,
    close: (): void => {
      if (!door.closed) {
        wire.notify("listen.close", intrinsic.stringify(id));
        finished(wire, door, undefined);
      }
    },
    wait: (): Promise<void> => {
      promise ??= new intrinsic.promise((resolve, reject) => {
        door.settler = { resolve, reject };
        settle(door);
      });
      return promise;
    },
  });
};

const listened = (wire: Wire, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.listen expects a request object");
  }
  const address: unknown = intrinsic.read(request, "address");
  const answer: unknown = intrinsic.read(request, "answer");
  if (typeof address !== "string") {
    return invalid("tx.listen expects request.address to be a string");
  }
  if (typeof answer !== "function") {
    return invalid("tx.listen expects request.answer to be a function");
  }
  const asked = wire.asking("listen", intrinsic.stringify(address));
  const bound = (value: unknown): Listener => {
    if (value === null) {
      throw new intrinsic.typeError(
        'tx.listen expects request.address to be an IP address and a port, such as "127.0.0.1:8080"',
      );
    }
    const { 0: id, 1: used } = value as readonly [number, string];
    return opened(wire, answer as Method, id, used);
  };
  return intrinsic.apply(intrinsic.chain, asked, [bound]) as Promise<unknown>;
};

type Heard =
  | readonly ["request", number, object, boolean]
  | readonly ["over", How, boolean]
  | readonly ["next"]
  | readonly ["take"]
  | readonly ["closed"]
  | readonly ["failed", string];

const requested = (wire: Wire, id: number, event: Heard & readonly ["request", ...unknown[]]) => {
  const { 1: at, 2: request, 3: empty } = event;
  const door = wire.doors.get(at);
  if (door === undefined) {
    return;
  }
  door.active += 1;
  const done = (): void => {
    door.active -= 1;
    settle(door);
  };
  wire.talks.begin({ id, request, empty, answer: door.answer, finished: done });
};

const heard = (wire: Wire, id: number, event: Heard): void => {
  if (event[0] === "request") {
    requested(wire, id, event);
  } else if (event[0] === "over") {
    wire.talks.over(id, event[1], event[2]);
  } else if (event[0] === "next") {
    wire.talks.next(id);
  } else if (event[0] === "take") {
    wire.talks.take(id);
  } else {
    const door = wire.doors.get(id);
    if (door !== undefined) {
      finished(wire, door, event[1]);
    }
  }
};

const listening =
  (_natives: object | undefined, talker: Talker) =>
  (asking: Asking, notify: Notify, genuine: Genuine, accepted: Accepted): Listening => {
    const talks = talker(notify, genuine, accepted);
    const wire: Wire = { asking, notify, talks, doors: new Map() };
    return intrinsic.freeze({
      listen: (request: ListenRequest): Promise<Listener> =>
        guarded(() => listened(wire, request)) as Promise<Listener>,
      heard: (id: number, json: string): void => {
        heard(wire, id, intrinsic.parse(json) as Heard);
      },
    });
  };

export type { Listening };
export { listening };
