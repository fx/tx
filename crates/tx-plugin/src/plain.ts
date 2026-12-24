const intrinsic = Object.freeze({
  keys: Object.keys,
  create: Object.create,
  descriptor: Object.getOwnPropertyDescriptor,
  isFrozen: Object.isFrozen,
  hasOwn: Object.hasOwn,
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

const noArguments: readonly unknown[] = Object.freeze([]);

interface Depth {
  readonly levels: number;
  readonly reason: string;
}

const unbounded: Depth = Object.freeze({ levels: Number.POSITIVE_INFINITY, reason: "" });

interface Copy {
  [key: string]: unknown;
}

type Leaf = (value: unknown) => string | undefined;

interface Walk {
  readonly holding: object[];
  readonly depth: Depth;
  readonly leaf: Leaf | undefined;
  inexact: boolean;
  frozen: boolean;
  reason: string | undefined;
  path: string;
}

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

const isIndex = (name: string, length: number): boolean => {
  const value = intrinsic.number(name);
  return `${value}` === name && value % 1 === 0 && value >= 0 && !(value >= length);
};

const indexed = (names: readonly string[], length: number): boolean => {
  let position = 0;
  while (position < names.length) {
    const name = names[position] ?? "";
    if ((name !== `${position}` || position >= length) && !isIndex(name, length)) {
      return false;
    }
    position += 1;
  }
  return true;
};

const fixed = (value: object, name?: string | number): boolean => {
  try {
    if (name === undefined) {
      return intrinsic.isFrozen(value);
    }
    const held = intrinsic.descriptor(value, name);
    return held !== undefined && intrinsic.hasOwn(held, "value");
  } catch {
    return false;
  }
};

const listed = (value: object, walk: Walk): unknown => {
  const length: unknown = intrinsic.read(value, "length");
  if (typeof length !== "number" || !indexed(intrinsic.keys(value), length)) {
    walk.reason = "is not a plain array";
    return undefined;
  }
  const copy: unknown[] = [];
  intrinsic.detach(copy, null);
  for (let position = 0; position < length; position += 1) {
    walk.frozen &&= fixed(value, position);
    copy[position] = plain(intrinsic.read(value, position), walk);
    if (walk.reason !== undefined) {
      walk.path = `[${position}]${walk.path}`;
      return undefined;
    }
  }
  return copy;
};

const named = (value: object, walk: Walk): unknown => {
  const names = intrinsic.keys(value);
  const copy: Copy = intrinsic.create(null);
  let position = 0;
  while (position < names.length) {
    const name = names[position] ?? "";
    if (walk.leaf?.(name) !== undefined) {
      walk.inexact = true;
    }
    walk.frozen &&= fixed(value, name);
    copy[name] = plain(intrinsic.read(value, name), walk);
    if (walk.reason !== undefined) {
      walk.path = `.${name}${walk.path}`;
      return undefined;
    }
    position += 1;
  }
  return copy;
};

const refusal = (value: object, walk: Walk): string | undefined => {
  if (walk.holding.length >= walk.depth.levels) {
    return walk.depth.reason;
  }
  if (contains(walk.holding, value)) {
    return "refers to a node that contains it";
  }
  const prototype: object | null = intrinsic.prototypeOf(value);
  if (intrinsic.isArray(value)) {
    if (prototype !== intrinsic.arrayPrototype) {
      return "is not a plain array";
    }
  } else if (prototype !== intrinsic.objectPrototype && prototype !== null) {
    return construction(prototype);
  }
  return undefined;
};

function plain(value: unknown, walk: Walk): unknown {
  if (typeof value !== "object" || value === null) {
    walk.reason = primitive(value);
    if (walk.leaf?.(value) !== undefined) {
      walk.inexact = true;
    }
    return value;
  }
  walk.reason = refusal(value, walk);
  if (walk.reason !== undefined) {
    return undefined;
  }
  walk.frozen &&= fixed(value);
  walk.holding[walk.holding.length] = value;
  let copy: unknown;
  if (intrinsic.isArray(value)) {
    copy = listed(value, walk);
  } else {
    copy = named(value, walk);
  }
  walk.holding.length -= 1;
  return copy;
}

const json: Leaf = (value: unknown): string | undefined => {
  if (value === undefined) {
    return "is undefined";
  }
  if (typeof value === "number" && !intrinsic.finite(value)) {
    return "is not a finite number";
  }
  return undefined;
};

const exact: Leaf = (value: unknown): string | undefined => {
  if (typeof value === "string") {
    if (!intrinsic.apply(intrinsic.wellFormed, value, noArguments)) {
      return "holds an unpaired surrogate";
    }
    return undefined;
  }
  if (typeof value === "number" && intrinsic.same(value, -0)) {
    return "is negative zero";
  }
  return json(value);
};

const unrepresented = (value: unknown, path: string, leaf: Leaf): string | undefined => {
  const found = leaf(value);
  if (found !== undefined) {
    return `${path} ${found}`;
  }
  if (typeof value !== "object" || value === null) {
    return undefined;
  }
  const inArray = intrinsic.isArray(value);
  const names = intrinsic.keys(value);
  let position = 0;
  while (position < names.length) {
    const name = names[position] ?? "";
    const key = leaf(name);
    if (key !== undefined) {
      return `a key of ${path} ${key}`;
    }
    let inner = `${path}.${name}`;
    if (inArray) {
      inner = `${path}[${name}]`;
    }
    const problem = unrepresented(intrinsic.read(value, name), inner, leaf);
    if (problem !== undefined) {
      return problem;
    }
    position += 1;
  }
  return undefined;
};

interface Copied {
  problem: string | undefined;
  copy: unknown;
}

interface Viewed extends Copied {
  frozen: boolean;
}

const walking = (depth: Depth, leaf: Leaf | undefined, frozen: boolean): Walk => ({
  holding: [],
  depth,
  leaf,
  inexact: false,
  frozen,
  reason: undefined,
  path: "",
});

const walked = (value: unknown, path: string, walk: Walk): Copied => {
  const copy = plain(value, walk);
  const result: Copied = intrinsic.create(null);
  result.problem = undefined;
  result.copy = undefined;
  if (walk.reason !== undefined) {
    result.problem = `${path}${walk.path} ${walk.reason}`;
    return result;
  }
  result.copy = copy;
  if (walk.leaf !== undefined && walk.inexact) {
    result.problem = unrepresented(copy, path, walk.leaf);
  }
  return result;
};

export const copied = (value: unknown, path = "root"): Copied =>
  walked(value, path, walking(unbounded, undefined, false));

export const viewed = (value: unknown): Viewed => {
  const walk = walking(unbounded, undefined, true);
  const result = walked(value, "root", walk) as Viewed;
  result.frozen = walk.frozen && result.problem === undefined;
  return result;
};

export const stored = (value: unknown, path = "root"): Copied =>
  walked(value, path, walking(unbounded, json, false));

export const carried = (value: unknown, path: string, depth: Depth): Copied =>
  walked(value, path, walking(depth, exact, false));
