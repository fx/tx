type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Genuine = (value: unknown) => value is Uint8Array;

interface Found {
  readonly groups: { readonly port: string | undefined };
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  exec: RegExp.prototype.exec,
  number: Number,
  isInteger: Number.isInteger,
  keys: Object.keys,
  isArray: Array.isArray,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  promise: Promise,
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

const record = (value: unknown): Record<string, string> | undefined => {
  if (value === undefined) {
    return intrinsic.orphan({}, null);
  }
  if (typeof value !== "object" || value === null || intrinsic.isArray(value)) {
    return undefined;
  }
  const copy: Record<string, string> = intrinsic.orphan({}, null);
  for (const name of intrinsic.keys(value)) {
    const field: unknown = intrinsic.read(value, name);
    if (typeof field !== "string") {
      return undefined;
    }
    copy[name] = field;
  }
  return copy;
};

const HIGHEST_PORT = 65_535;

const pattern =
  /^https?:\/\/(?:[A-Za-z0-9](?:[A-Za-z0-9.-]*[A-Za-z0-9])?|\[[0-9A-Fa-f:.]+\])(?::(?<port>[0-9]{1,5}))?$/u;

const isOrigin = (value: unknown): value is string => {
  if (typeof value !== "string") {
    return false;
  }
  const found = intrinsic.apply(intrinsic.exec, pattern, [value]) as Found | null;
  if (found === null) {
    return false;
  }
  const written = found.groups.port;
  if (written === undefined) {
    return true;
  }
  const port = intrinsic.number(written);
  return port > 0 && port <= HIGHEST_PORT;
};

const unlisted = (): TypeError =>
  new intrinsic.typeError("tx.fetch expects request.origins to be an array of origins");

const narrowed = (given: unknown): readonly string[] | undefined => {
  if (given === undefined) {
    return undefined;
  }
  if (!intrinsic.isArray(given)) {
    throw unlisted();
  }
  const length: unknown = intrinsic.read(given, "length");
  if (typeof length !== "number" || !intrinsic.isInteger(length) || length < 0) {
    throw unlisted();
  }
  const copy: string[] = intrinsic.orphan([], null);
  for (let index = 0; index < length; index += 1) {
    const origin: unknown = intrinsic.read(given, index);
    if (!isOrigin(origin)) {
      throw new intrinsic.typeError(
        `tx.fetch expects request.origins[${index}] to be an http or https origin with nothing after the host and port`,
      );
    }
    copy[index] = origin;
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
  const given: unknown = intrinsic.read(request, "origins");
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
  const origins = narrowed(given);
  let kind = "fetch";
  if (stream === true) {
    kind = "stream";
  }
  if (genuine(body)) {
    return asking(
      kind,
      intrinsic.stringify(intrinsic.orphan({ url, method, headers, origins }, null)),
      body,
    );
  }
  if (!optionalText(body)) {
    return invalid("tx.fetch expects request.body to be a string or a Uint8Array");
  }
  return asking(
    kind,
    intrinsic.stringify(intrinsic.orphan({ url, method, headers, body, origins }, null)),
  );
};

const sending = (asking: Asking, genuine: Genuine): Fetch =>
  ((request: FetchRequest): Promise<unknown> =>
    guarded(() => requested(asking, genuine, request))) as Fetch;

export { sending };
