const intrinsic = Object.freeze({
  keys: Object.keys,
  create: Object.create,
  descriptor: Object.getOwnPropertyDescriptor,
  prototypeOf: Reflect.getPrototypeOf,
  detach: Reflect.setPrototypeOf,
  read: Reflect.get,
  number: Number,
  finite: Number.isFinite,
  isArray: Array.isArray,
  arrayPrototype: Array.prototype,
  objectPrototype: Object.prototype,
});

type Checked = readonly [string | undefined, unknown];

interface Copy {
  [key: string]: unknown;
}

const refused = (path: string, reason: string): Checked => [`${path} ${reason}`, undefined];

const primitive = (value: unknown): string | undefined => {
  if (typeof value === "function") {
    return "is a function";
  }
  if (typeof value === "symbol") {
    return "is a symbol";
  }
  if (typeof value === "bigint") {
    return "is a bigint";
  }
  return undefined;
};

const construction = (prototype: object): string => {
  const made: unknown = intrinsic.descriptor(prototype, "constructor")?.value;
  if (typeof made === "function" && made.name !== "") {
    return `is an instance of ${made.name}`;
  }
  return "is not a plain object";
};

const contains = (holding: readonly object[], value: object): boolean => {
  let index = 0;
  while (index < holding.length) {
    if (holding[index] === value) {
      return true;
    }
    index += 1;
  }
  return false;
};

const indexed = (names: readonly string[], length: number): boolean => {
  let position = 0;
  while (position < names.length) {
    const name = names[position] ?? "";
    const index = intrinsic.number(name);
    if (`${index}` !== name || index % 1 !== 0 || index < 0 || index >= length) {
      return false;
    }
    position += 1;
  }
  return true;
};

const listed = (value: object, path: string, holding: object[]): Checked => {
  const length: unknown = intrinsic.read(value, "length");
  if (typeof length !== "number" || !indexed(intrinsic.keys(value), length)) {
    return refused(path, "is not a plain array");
  }
  const copy: unknown[] = [];
  intrinsic.detach(copy, null);
  for (let index = 0; index < length; index += 1) {
    const checked = plain(intrinsic.read(value, index), `${path}[${index}]`, holding);
    if (checked[0] !== undefined) {
      return checked;
    }
    copy[index] = checked[1];
  }
  return [undefined, copy];
};

const named = (value: object, path: string, holding: object[]): Checked => {
  const names = intrinsic.keys(value);
  const copy: Copy = intrinsic.create(null);
  let index = 0;
  while (index < names.length) {
    const name = names[index] ?? "";
    const checked = plain(intrinsic.read(value, name), `${path}.${name}`, holding);
    if (checked[0] !== undefined) {
      return checked;
    }
    copy[name] = checked[1];
    index += 1;
  }
  return [undefined, copy];
};

const structure = (value: object, path: string, holding: object[]): Checked => {
  const prototype: object | null = intrinsic.prototypeOf(value);
  if (intrinsic.isArray(value)) {
    if (prototype !== intrinsic.arrayPrototype) {
      return refused(path, "is not a plain array");
    }
    return listed(value, path, holding);
  }
  if (prototype !== intrinsic.objectPrototype && prototype !== null) {
    return refused(path, construction(prototype));
  }
  return named(value, path, holding);
};

function plain(value: unknown, path: string, holding: object[]): Checked {
  const kind = primitive(value);
  if (kind !== undefined) {
    return refused(path, kind);
  }
  if (typeof value !== "object" || value === null) {
    return [undefined, value];
  }
  if (contains(holding, value)) {
    return refused(path, "refers to a node that contains it");
  }
  holding[holding.length] = value;
  const checked = structure(value, path, holding);
  holding.length -= 1;
  return checked;
}

interface Copied {
  problem: string | undefined;
  copy: unknown;
}

const unrepresented = (value: unknown, path: string): string | undefined => {
  if (value === undefined) {
    return `${path} is undefined`;
  }
  if (typeof value === "number" && !intrinsic.finite(value)) {
    return `${path} is not a finite number`;
  }
  if (typeof value !== "object" || value === null) {
    return undefined;
  }
  const inArray = intrinsic.isArray(value);
  for (const name of intrinsic.keys(value)) {
    let inner = `${path}.${name}`;
    if (inArray) {
      inner = `${path}[${name}]`;
    }
    const problem = unrepresented(intrinsic.read(value, name), inner);
    if (problem !== undefined) {
      return problem;
    }
  }
  return undefined;
};

export const copied = (value: unknown, path = "root"): Copied => {
  const checked = plain(value, path, []);
  const result: Copied = intrinsic.create(null);
  result.problem = checked[0];
  result.copy = checked[1];
  return result;
};

export const stored = (value: unknown, path = "root"): Copied => {
  const result = copied(value, path);
  result.problem ??= unrepresented(result.copy, path);
  return result;
};
