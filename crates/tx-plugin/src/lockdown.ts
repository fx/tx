import { intrinsic } from "./intrinsic.ts";

const present = (read: () => unknown): unknown => {
  try {
    return read();
  } catch {
    return undefined;
  }
};

const named = (name: string): unknown => intrinsic.read(globalThis, name);

const language: ReadonlySet<unknown> = new Set<unknown>([
  globalThis,
  undefined,
  Number.NaN,
  Number.POSITIVE_INFINITY,
  named("eval"),
  named("isFinite"),
  named("isNaN"),
  named("parseFloat"),
  named("parseInt"),
  named("escape"),
  named("unescape"),
  decodeURI,
  decodeURIComponent,
  encodeURI,
  encodeURIComponent,
  AggregateError,
  Array,
  ArrayBuffer,
  Atomics,
  BigInt,
  BigInt64Array,
  BigUint64Array,
  Boolean,
  DataView,
  Date,
  Error,
  EvalError,
  FinalizationRegistry,
  Float32Array,
  Float64Array,
  Function,
  Int8Array,
  Int16Array,
  Int32Array,
  JSON,
  Map,
  Math,
  Number,
  Object,
  Promise,
  Proxy,
  RangeError,
  ReferenceError,
  Reflect,
  RegExp,
  Set,
  String,
  Symbol,
  SyntaxError,
  TypeError,
  Uint8Array,
  Uint8ClampedArray,
  Uint16Array,
  Uint32Array,
  URIError,
  WeakMap,
  WeakRef,
  WeakSet,
  present(() => SharedArrayBuffer),
  named("Float16Array"),
  present(() => Iterator),
  present(() => SuppressedError),
  present(() => DisposableStack),
  present(() => AsyncDisposableStack),
]);

const inert = (value: unknown): boolean =>
  value === null || (typeof value !== "object" && typeof value !== "function");

const constant = (scope: object, key: PropertyKey): boolean => {
  const found = intrinsic.descriptor(scope, key);
  return (
    found !== undefined &&
    intrinsic.hasOwn(found, "value") &&
    found.writable === false &&
    found.configurable === false &&
    inert(found.value)
  );
};

const kept = (scope: object, key: PropertyKey): boolean => {
  if (scope !== globalThis) {
    return false;
  }
  const found = intrinsic.descriptor(scope, key);
  return found !== undefined && intrinsic.hasOwn(found, "value") && language.has(found.value);
};

export const lockdown = (): string | undefined => {
  let scope: object | null = globalThis;
  while (scope !== null && scope !== intrinsic.objectPrototype) {
    for (const key of intrinsic.ownKeys(scope)) {
      if (!(kept(scope, key) || intrinsic.deleteProperty(scope, key) || constant(scope, key))) {
        return intrinsic.string(key);
      }
    }
    scope = intrinsic.getPrototypeOf(scope);
  }
  return undefined;
};
