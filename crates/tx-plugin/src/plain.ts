const intrinsic = Object.freeze({
  keys: Object.keys,
  create: Object.create,
  descriptor: Object.getOwnPropertyDescriptor,
  prototypeOf: Reflect.getPrototypeOf,
  detach: Reflect.setPrototypeOf,
  read: Reflect.get,
  number: Number,
  finite: Number.isFinite,
  same: Object.is,
  apply: Reflect.apply,
  wellFormed: String.prototype.isWellFormed,
  isArray: Array.isArray,
  arrayPrototype: Array.prototype,
  objectPrototype: Object.prototype,
});

type Checked = readonly [string | undefined, unknown];

interface Depth {
  readonly levels: number;
  readonly reason: string;
}

const unbounded: Depth = Object.freeze({ levels: Number.POSITIVE_INFINITY, reason: "" });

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

const listed = (value: object, path: string, holding: object[], depth: Depth): Checked => {
  const length: unknown = intrinsic.read(value, "length");
  if (typeof length !== "number" || !indexed(intrinsic.keys(value), length)) {
    return refused(path, "is not a plain array");
  }
  const copy: unknown[] = [];
  intrinsic.detach(copy, null);
  for (let index = 0; index < length; index += 1) {
    const checked = plain(intrinsic.read(value, index), `${path}[${index}]`, holding, depth);
    if (checked[0] !== undefined) {
      return checked;
    }
    copy[index] = checked[1];
  }
  return [undefined, copy];
};

const named = (value: object, path: string, holding: object[], depth: Depth): Checked => {
  const names = intrinsic.keys(value);
  const copy: Copy = intrinsic.create(null);
  let index = 0;
  while (index < names.length) {
    const name = names[index] ?? "";
    const checked = plain(intrinsic.read(value, name), `${path}.${name}`, holding, depth);
    if (checked[0] !== undefined) {
      return checked;
    }
    copy[name] = checked[1];
    index += 1;
  }
  return [undefined, copy];
};

const structure = (value: object, path: string, holding: object[], depth: Depth): Checked => {
  const prototype: object | null = intrinsic.prototypeOf(value);
  if (intrinsic.isArray(value)) {
    if (prototype !== intrinsic.arrayPrototype) {
      return refused(path, "is not a plain array");
    }
    return listed(value, path, holding, depth);
  }
  if (prototype !== intrinsic.objectPrototype && prototype !== null) {
    return refused(path, construction(prototype));
  }
  return named(value, path, holding, depth);
};

function plain(value: unknown, path: string, holding: object[], depth: Depth): Checked {
  const kind = primitive(value);
  if (kind !== undefined) {
    return refused(path, kind);
  }
  if (typeof value !== "object" || value === null) {
    return [undefined, value];
  }
  if (holding.length >= depth.levels) {
    return refused(path, depth.reason);
  }
  if (contains(holding, value)) {
    return refused(path, "refers to a node that contains it");
  }
  holding[holding.length] = value;
  const checked = structure(value, path, holding, depth);
  holding.length -= 1;
  return checked;
}

interface Copied {
  problem: string | undefined;
  copy: unknown;
}

type Leaf = (value: unknown, path: string) => string | undefined;

const json: Leaf = (value: unknown, path: string): string | undefined => {
  if (value === undefined) {
    return `${path} is undefined`;
  }
  if (typeof value === "number" && !intrinsic.finite(value)) {
    return `${path} is not a finite number`;
  }
  return undefined;
};

const exact: Leaf = (value, path) => {
  if (typeof value === "number" && intrinsic.same(value, -0)) {
    return `${path} is negative zero`;
  }
  if (typeof value === "string" && !intrinsic.apply(intrinsic.wellFormed, value, [])) {
    return `${path} holds an unpaired surrogate`;
  }
  return json(value, path);
};

const unrepresented = (value: unknown, path: string, leaf: Leaf): string | undefined => {
  const found = leaf(value, path);
  if (found !== undefined || typeof value !== "object" || value === null) {
    return found;
  }
  const inArray = intrinsic.isArray(value);
  for (const name of intrinsic.keys(value)) {
    let inner = `${path}.${name}`;
    if (inArray) {
      inner = `${path}[${name}]`;
    }
    const problem =
      leaf(name, `a key of ${path}`) ?? unrepresented(intrinsic.read(value, name), inner, leaf);
    if (problem !== undefined) {
      return problem;
    }
  }
  return undefined;
};

const bounded = (value: unknown, path: string, depth: Depth): Copied => {
  const checked = plain(value, path, [], depth);
  const result: Copied = intrinsic.create(null);
  result.problem = checked[0];
  result.copy = checked[1];
  return result;
};

export const copied = (value: unknown, path = "root"): Copied => bounded(value, path, unbounded);

export const stored = (value: unknown, path = "root"): Copied => {
  const result = copied(value, path);
  result.problem ??= unrepresented(result.copy, path, json);
  return result;
};

export const carried = (value: unknown, path: string, depth: Depth): Copied => {
  const result = bounded(value, path, depth);
  result.problem ??= unrepresented(result.copy, path, exact);
  return result;
};
