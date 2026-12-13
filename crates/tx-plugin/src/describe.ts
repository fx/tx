import { intrinsic } from "./intrinsic.ts";

const TEXT_LIMIT = 16_384;
const TRUNCATED = " [truncated]";
const REPLACEMENT = "\uFFFD";
const ONE_BYTE_BELOW = 128;
const TWO_BYTES_BELOW = 2048;
const THREE_BYTES_BELOW = 65_536;
const THREE_BYTES = 3;
const WIDEST = 4;
const PAIR = 2;

interface Described {
  readonly message: string;
  readonly stack: string | undefined;
}

const encoded = (point: number): number => {
  if (point < ONE_BYTE_BELOW) {
    return 1;
  }
  if (point < TWO_BYTES_BELOW) {
    return 2;
  }
  if (point < THREE_BYTES_BELOW) {
    return THREE_BYTES;
  }
  return WIDEST;
};

const text = (from: object, key: string): string | undefined => {
  const value = attempt(() => intrinsic.read(from, key));
  if (value === undefined || value === null) {
    return undefined;
  }
  const coerced = attempt(() => intrinsic.string(value));
  if (typeof coerced === "string") {
    return coerced;
  }
  return undefined;
};

const constructs = (value: unknown): boolean => {
  try {
    intrinsic.construct(intrinsic.string, [], value as typeof intrinsic.string);
    return true;
  } catch {
    return false;
  }
};

const objectType = (value: object): string => {
  if (intrinsic.isArray(value)) {
    return "array";
  }
  if (value instanceof intrinsic.promise) {
    return "promise";
  }
  return "object";
};

const typeName = (value: unknown): string => {
  if (value === null) {
    return "null";
  }
  switch (typeof value) {
    case "function":
      if (constructs(value)) {
        return "constructor";
      }
      return "function";
    case "bigint":
      return "big_int";
    case "number":
      if (intrinsic.isInteger(value)) {
        return "int";
      }
      return "float";
    case "boolean":
      return "bool";
    case "object":
      return objectType(value);
    default:
      return typeof value;
  }
};

const errorName = (value: Error): string | undefined => {
  const name = attempt(() => intrinsic.read(value, "name"));
  if (typeof name === "string") {
    return name;
  }
  return undefined;
};

export const capped = (whole: string): string => {
  const head = whole.slice(0, TEXT_LIMIT + 1);
  let bytes = 0;
  let index = 0;
  while (index < head.length) {
    const point = head.codePointAt(index) ?? 0;
    const width = encoded(point);
    if (bytes + width > TEXT_LIMIT) {
      let partial = "";
      if (bytes < TEXT_LIMIT) {
        partial = REPLACEMENT;
      }
      return `${head.slice(0, index)}${partial}${TRUNCATED}`;
    }
    bytes += width;
    if (width === WIDEST) {
      index += PAIR;
    } else {
      index += 1;
    }
  }
  return head;
};

export const attempt = (read: () => unknown): unknown => {
  try {
    return read();
  } catch {
    return undefined;
  }
};

export const described = (value: unknown): Described => {
  if (value instanceof intrinsic.error) {
    const parts = [errorName(value), text(value, "message")].filter(
      (part): part is string => part !== undefined && part !== "",
    );
    const stack = text(value, "stack");
    let capturedStack: string | undefined;
    if (stack !== undefined) {
      capturedStack = capped(stack);
    }
    return { message: parts.map(capped).join(": "), stack: capturedStack };
  }
  if (typeof value === "string") {
    return { message: capped(value), stack: undefined };
  }
  return { message: `a thrown ${typeName(value)}`, stack: undefined };
};

export const missing = (specifier: string): Error =>
  new intrinsic.error(
    `cannot load the import "${capped(specifier)}": on the web, a plugin imports only modules it names by a string literal`,
  );

export const computed = (wrapped: unknown): Error => {
  const value: unknown = intrinsic.read(wrapped as object, 0);
  if ((typeof value === "object" && value !== null) || typeof value === "function") {
    return missing("a value computed at run time");
  }
  return missing(intrinsic.string(value));
};
