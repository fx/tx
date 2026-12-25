import { indexed } from "./indexed.ts";

const UNLISTED = "is not a plain array";
const PRIMITIVES = new Map([
  ["function", "is a function"],
  ["symbol", "is a symbol"],
  ["bigint", "is a bigint"],
]);

const unstorable = (path: string, reason: string): TypeError =>
  new TypeError(`tx.storage.write cannot store the value: ${path} ${reason}`);

const construction = (prototype: object): string => {
  const made: unknown = Object.getOwnPropertyDescriptor(prototype, "constructor")?.value;
  if (typeof made === "function" && made.name !== "") {
    return `is an instance of ${made.name}`;
  }
  return "is not a plain object";
};

const isIndex = (name: string, length: number): boolean => {
  const value = Number(name);
  return String(value) === name && Number.isInteger(value) && value >= 0 && !(value >= length);
};

const refusal = (value: object, holding: ReadonlySet<object>): string | undefined => {
  if (holding.has(value)) {
    return "refers to a node that contains it";
  }
  const prototype = Object.getPrototypeOf(value) as object | null;
  if (Array.isArray(value)) {
    if (prototype !== Array.prototype) {
      return UNLISTED;
    }
  } else if (prototype !== Object.prototype && prototype !== null) {
    return construction(prototype);
  }
  return undefined;
};

const copied = (value: unknown, path: string, holding: Set<object>): unknown => {
  const primitive = PRIMITIVES.get(typeof value);
  if (primitive !== undefined) {
    throw unstorable(path, primitive);
  }
  if (typeof value !== "object" || value === null) {
    return value;
  }
  const reason = refusal(value, holding);
  if (reason !== undefined) {
    throw unstorable(path, reason);
  }
  holding.add(value);
  let copy: object;
  if (Array.isArray(value)) {
    const length: unknown = value.length;
    if (typeof length !== "number" || !Object.keys(value).every((name) => isIndex(name, length))) {
      throw unstorable(path, UNLISTED);
    }
    copy = indexed(value, length, (item, index) => copied(item, `${path}[${index}]`, holding));
  } else {
    const fields = Object.keys(value).map((name) => [
      name,
      copied(Reflect.get(value, name), `${path}.${name}`, holding),
    ]);
    copy = Object.fromEntries(fields);
  }
  holding.delete(value);
  return copy;
};

const represented = (value: unknown, path: string): void => {
  if (value === undefined) {
    throw unstorable(path, "is undefined");
  }
  if (typeof value === "number" && !Number.isFinite(value)) {
    throw unstorable(path, "is not a finite number");
  }
  if (typeof value !== "object" || value === null) {
    return;
  }
  for (const [name, item] of Object.entries(value)) {
    let inner = `${path}.${name}`;
    if (Array.isArray(value)) {
      inner = `${path}[${name}]`;
    }
    represented(item, inner);
  }
};

export const json = (value: unknown): string => {
  const copy = copied(value, "value", new Set());
  represented(copy, "value");
  return JSON.stringify(copy);
};
