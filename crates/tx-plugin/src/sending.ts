type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Genuine = (value: unknown) => value is Uint8Array;

const intrinsic = Object.freeze({
  read: Reflect.get,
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
    return asking(
      kind,
      intrinsic.stringify(intrinsic.orphan({ url, method, headers }, null)),
      body,
    );
  }
  if (!optionalText(body)) {
    return invalid("tx.fetch expects request.body to be a string or a Uint8Array");
  }
  return asking(kind, intrinsic.stringify(intrinsic.orphan({ url, method, headers, body }, null)));
};

const sending = (asking: Asking, genuine: Genuine): Fetch =>
  ((request: FetchRequest): Promise<unknown> =>
    guarded(() => requested(asking, genuine, request))) as Fetch;

export { sending };
