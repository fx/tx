type Method = (...args: readonly unknown[]) => unknown;

type Genuine = (value: unknown) => value is Uint8Array;

interface Natives {
  readonly measure: (text: string) => number;
}

interface Source {
  readonly value: string | Uint8Array;
  readonly length: number;
  offset: number;
}

interface Part {
  readonly more: boolean;
  readonly text: string | null;
  readonly bytes: Uint8Array | undefined;
}

interface Reply {
  readonly status: number;
  readonly headers: readonly (readonly [string, string])[];
  readonly form: "empty" | "whole" | "streamed";
  readonly length: number | null;
  readonly source: Source | undefined;
  readonly unsent: boolean;
  readonly gzip: boolean;
}

interface Replies {
  readonly iterator: (body: unknown) => object | undefined;
  readonly reply: (method: string, answer: object, body: unknown) => Reply;
  readonly part: (source: Source) => Part;
  readonly given: (value: unknown) => Source;
}

const typed = Reflect.getPrototypeOf(Uint8Array.prototype) as object;

const getter = (name: string): Method =>
  (Reflect.getOwnPropertyDescriptor(typed, name) as PropertyDescriptor).get as Method;

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  construct: Reflect.construct,
  keys: Object.keys,
  orphan: Object.setPrototypeOf,
  isArray: Array.isArray,
  isInteger: Number.isInteger,
  min: Math.min,
  freeze: Object.freeze,
  error: Error,
  typeError: TypeError,
  bytes: Uint8Array,
  iterator: Symbol.asyncIterator,
  buffer: getter("buffer"),
  offset: getter("byteOffset"),
  length: getter("length"),
  values: Uint8Array.prototype.values as Method,
  slice: String.prototype.slice as Method,
  code: String.prototype.charCodeAt as Method,
  formed: String.prototype.toWellFormed as Method,
});

const PIECE = 65_536;
const UNITS = 21_845;
const LEAST = 200;
const MOST = 599;
const NO_CONTENT = 204;
const RESET_CONTENT = 205;
const NOT_MODIFIED = 304;
const HIGH = 0xd8_00;
const LOW = 0xdc_00;
const PAST = 0xe0_00;
const DETACHED = "an array of the answer was detached before it was sent";
const HEADERS = "the answer's headers are not an object of strings and arrays of strings";

const cut = (text: string, start: number): number => {
  const end = start + UNITS;
  if (end >= text.length) {
    return text.length;
  }
  const before = intrinsic.apply(intrinsic.code, text, [end - 1]) as number;
  const after = intrinsic.apply(intrinsic.code, text, [end]) as number;
  if (before >= HIGH && before < LOW && after >= LOW && after < PAST) {
    return end - 1;
  }
  return end;
};

const sliced = (text: string, start: number, end: number): string => {
  const part = intrinsic.apply(intrinsic.slice, text, [start, end]);
  return intrinsic.apply(intrinsic.formed, part, []) as string;
};

const sized = (value: string | Uint8Array): number => {
  if (typeof value === "string") {
    return value.length;
  }
  return intrinsic.apply(intrinsic.length, value, []) as number;
};

const measured = (natives: Natives | undefined, value: string | Uint8Array): number => {
  if (typeof value !== "string") {
    return sized(value);
  }
  let total = 0;
  for (let start = 0; start < value.length; ) {
    const end = cut(value, start);
    total += natives?.measure(sliced(value, start, end)) ?? 0;
    start = end;
  }
  return total;
};

const sourced = (value: string | Uint8Array): Source => {
  if (typeof value !== "string") {
    try {
      intrinsic.apply(intrinsic.values, value, []);
    } catch (cause) {
      throw new intrinsic.error(DETACHED, { cause });
    }
  }
  return { value, length: sized(value), offset: 0 };
};

const part = (source: Source): Part => {
  const { value, offset, length } = source;
  if (typeof value === "string") {
    source.offset = cut(value, offset);
    const text = sliced(value, offset, source.offset);
    return { more: source.offset < length, text, bytes: undefined };
  }
  if (sized(value) !== length) {
    throw new intrinsic.error(DETACHED);
  }
  const start = (intrinsic.apply(intrinsic.offset, value, []) as number) + offset;
  const size = intrinsic.min(PIECE, length - offset);
  source.offset = offset + size;
  const buffer = intrinsic.apply(intrinsic.buffer, value, []);
  const bytes: Uint8Array = intrinsic.construct(intrinsic.bytes, [buffer, start, size]);
  return { more: source.offset < length, text: null, bytes };
};

const given = (genuine: Genuine, value: unknown): Source => {
  if (typeof value === "string" || genuine(value)) {
    return sourced(value);
  }
  if (typeof value === "object" && value !== null) {
    const bytes: unknown = intrinsic.read(value, "bytes");
    if (genuine(bytes) && typeof intrinsic.read(value, "text") === "string") {
      return sourced(bytes);
    }
  }
  throw new intrinsic.typeError(
    "the answer's body gave something that is not a string, a Uint8Array or a chunk of a stream",
  );
};

const listed = (headers: unknown): (readonly [string, string])[] => {
  const fields: (readonly [string, string])[] = intrinsic.orphan([], null);
  if (headers === undefined) {
    return fields;
  }
  if (typeof headers !== "object" || headers === null || intrinsic.isArray(headers)) {
    throw new intrinsic.typeError(HEADERS);
  }
  const add = (name: string, value: unknown): void => {
    if (typeof value !== "string") {
      throw new intrinsic.typeError(HEADERS);
    }
    fields[fields.length] = intrinsic.orphan([name, value], null);
  };
  for (const name of intrinsic.keys(headers)) {
    const value: unknown = intrinsic.read(headers, name);
    if (intrinsic.isArray(value)) {
      const { length } = value;
      for (let index = 0; index < length; index += 1) {
        add(name, value[index]);
      }
    } else {
      add(name, value);
    }
  }
  return fields;
};

const iterated = (body: unknown): object => {
  let method: unknown;
  if (typeof body === "object" && body !== null) {
    method = intrinsic.read(body, intrinsic.iterator);
  }
  if (typeof method !== "function") {
    throw new intrinsic.typeError(
      "the answer's body is not a string, a Uint8Array or an async iterable",
    );
  }
  const iterator: unknown = intrinsic.apply(method, body, []);
  if (typeof iterator !== "object" || iterator === null) {
    throw new intrinsic.typeError("the answer's body gave an iterator that is not an object");
  }
  return iterator;
};

const coded = (status: unknown): number => {
  if (status === undefined) {
    return LEAST;
  }
  if (!intrinsic.isInteger(status) || (status as number) < LEAST || (status as number) > MOST) {
    throw new intrinsic.typeError("the answer's status is not a whole number from 200 to 599");
  }
  return status as number;
};

const asked = (gzip: unknown): boolean => {
  if (gzip !== undefined && typeof gzip !== "boolean") {
    throw new intrinsic.typeError("the answer's gzip is not a boolean");
  }
  return gzip === true;
};

const bodiless = (status: number): boolean =>
  status === NO_CONTENT || status === RESET_CONTENT || status === NOT_MODIFIED;

const formed = (
  status: number,
  method: string,
  size: number | undefined,
): Pick<Reply, "form" | "length"> => {
  if (status === NO_CONTENT || status === NOT_MODIFIED) {
    return { form: "empty", length: null };
  }
  if (method === "HEAD") {
    if (status === RESET_CONTENT) {
      return { form: "empty", length: 0 };
    }
    return { form: "empty", length: size ?? null };
  }
  if (status === RESET_CONTENT || size === 0) {
    return { form: "empty", length: null };
  }
  if (size === undefined) {
    return { form: "streamed", length: null };
  }
  return { form: "whole", length: size };
};

const replying =
  (natives?: Natives) =>
  (genuine: Genuine): Replies => {
    const whole = (body: unknown): body is string | Uint8Array | undefined =>
      body === undefined || typeof body === "string" || genuine(body);
    return intrinsic.freeze({
      iterator: (body: unknown): object | undefined => {
        if (whole(body)) {
          return undefined;
        }
        return iterated(body);
      },
      reply: (method: string, answer: object, body: unknown): Reply => {
        const status = coded(intrinsic.read(answer, "status"));
        const headers = listed(intrinsic.read(answer, "headers"));
        const gzip = asked(intrinsic.read(answer, "gzip"));
        let size: number | undefined;
        let source: Source | undefined;
        if (whole(body)) {
          source = sourced(body ?? "");
          size = measured(natives, source.value);
        }
        const unsent = method === "HEAD" || bodiless(status);
        if (unsent || size === 0) {
          source = undefined;
        }
        const { form, length } = formed(status, method, size);
        return { status, headers, form, length, source, unsent, gzip };
      },
      part,
      given: (value: unknown): Source => given(genuine, value),
    });
  };

export type { Replies, Source };
export { replying };
