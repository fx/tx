type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Genuine = (value: unknown) => value is Uint8Array;

interface Wire {
  readonly asking: Asking;
  readonly notify: (kind: string, json: string) => void;
  readonly genuine: Genuine;
}

interface Programs {
  readonly exec: (request: ExecRequest) => Promise<ExecResult>;
  readonly spawn: (request: SpawnRequest) => Promise<Spawned>;
  readonly spawned: (process: number, quoted: string) => Spawned;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  settle: Promise.prototype.then,
  freeze: Object.freeze,
  isArray: Array.isArray,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  promise: Promise,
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

const running = (wire: Wire, request: unknown): Promise<unknown> => {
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
  if (!optionalText(cwd)) {
    return invalid("tx.exec expects request.cwd to be a string");
  }
  if (attach !== undefined && typeof attach !== "boolean") {
    return invalid("tx.exec expects request.attach to be a boolean");
  }
  if (wire.genuine(stdin)) {
    return wire.asking(
      "exec",
      intrinsic.stringify(intrinsic.orphan({ program, args, cwd, attach }, null)),
      stdin,
    );
  }
  if (!optionalText(stdin)) {
    return invalid("tx.exec expects request.stdin to be a string or a Uint8Array");
  }
  return wire.asking(
    "exec",
    intrinsic.stringify(intrinsic.orphan({ program, args, cwd, stdin, attach }, null)),
  );
};

const spawning = (wire: Wire, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.spawn expects a request object");
  }
  const program: unknown = intrinsic.read(request, "program");
  const args: unknown = intrinsic.read(request, "args");
  const cwd: unknown = intrinsic.read(request, "cwd");
  if (typeof program !== "string") {
    return invalid("tx.spawn expects request.program to be a string");
  }
  if (!texts(args)) {
    return invalid("tx.spawn expects request.args to be an array of strings");
  }
  if (!optionalText(cwd)) {
    return invalid("tx.spawn expects request.cwd to be a string");
  }
  if (intrinsic.read(request, "stdin") !== undefined) {
    return invalid("tx.spawn takes no request.stdin: write it through the handle");
  }
  if (intrinsic.read(request, "attach") !== undefined) {
    return invalid("tx.spawn takes no request.attach: a spawned program is never attached");
  }
  return wire.asking("spawn", intrinsic.stringify(intrinsic.orphan({ program, args, cwd }, null)));
};

const writing = (wire: Wire, process: number, data: unknown): Promise<unknown> => {
  if (wire.genuine(data)) {
    return wire.asking("write", intrinsic.stringify(intrinsic.orphan({ process }, null)), data);
  }
  if (typeof data !== "string") {
    return invalid("tx.spawn expects write to be given a string or a Uint8Array");
  }
  return wire.asking("write", intrinsic.stringify(intrinsic.orphan({ process, text: data }, null)));
};

const spawned = (wire: Wire, process: number, quoted: string): Spawned => {
  const id = intrinsic.stringify(process);
  let waited: Promise<ExecResult> | undefined;
  let released = false;
  const release = (): void => {
    released = true;
    wire.notify("release", id);
  };
  const ended = (result: unknown): unknown => {
    release();
    return result;
  };
  const failed = (reason: unknown): never => {
    release();
    throw reason;
  };
  const awaited = (): Promise<ExecResult> => {
    const asked = guarded(() => wire.asking("wait", id));
    return intrinsic.apply(intrinsic.settle, asked, [ended, failed]) as Promise<ExecResult>;
  };
  return intrinsic.freeze({
    write: (data: string | Uint8Array): Promise<void> =>
      guarded(() => {
        if (released && (typeof data === "string" || wire.genuine(data))) {
          const unread = `tx.spawn failed: ${quoted} no longer reads its standard input`;
          return intrinsic.promise.reject(new intrinsic.error(unread));
        }
        return writing(wire, process, data);
      }) as Promise<void>,
    close: (): void => {
      wire.notify("end", id);
    },
    kill: (): void => {
      wire.notify("kill", id);
    },
    wait: (): Promise<ExecResult> => {
      waited ??= awaited();
      return waited;
    },
  });
};

const programs = (
  asking: Asking,
  notify: (kind: string, json: string) => void,
  genuine: Genuine,
): Programs => {
  const wire: Wire = { asking, notify, genuine };
  return intrinsic.freeze({
    exec: (request: ExecRequest): Promise<ExecResult> =>
      guarded(() => running(wire, request)) as Promise<ExecResult>,
    spawn: (request: SpawnRequest): Promise<Spawned> =>
      guarded(() => spawning(wire, request)) as Promise<Spawned>,
    spawned: (process: number, quoted: string): Spawned => spawned(wire, process, quoted),
  });
};

export type { Programs };
export { programs };
