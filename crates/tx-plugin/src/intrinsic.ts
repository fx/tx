const typed = Reflect.getPrototypeOf(Uint8Array.prototype) as object;

const measured = Reflect.getOwnPropertyDescriptor(typed, "length") as PropertyDescriptor;

const viewed = Reflect.getOwnPropertyDescriptor(typed, "buffer") as PropertyDescriptor;

const sharing = (): (() => number) | undefined => {
  if (typeof SharedArrayBuffer !== "function") {
    return undefined;
  }
  return Reflect.getOwnPropertyDescriptor(SharedArrayBuffer.prototype, "byteLength")?.get;
};

export const intrinsic = Object.freeze({
  stringify: JSON.stringify,
  parse: JSON.parse,
  ownKeys: Reflect.ownKeys,
  deleteProperty: Reflect.deleteProperty,
  getPrototypeOf: Reflect.getPrototypeOf,
  defineProperty: Reflect.defineProperty,
  descriptor: Reflect.getOwnPropertyDescriptor,
  read: Reflect.get,
  apply: Reflect.apply,
  length: measured.get as () => number,
  buffer: viewed.get as () => ArrayBufferLike,
  shared: sharing(),
  set: Reflect.get(typed, "set") as (source: ArrayLike<number>) => void,
  bytes: Uint8Array,
  construct: Reflect.construct,
  string: String,
  hasOwn: Object.hasOwn,
  create: Object.create,
  orphan: Object.setPrototypeOf,
  freeze: Object.freeze,
  objectPrototype: Object.prototype,
  error: Error,
  promise: Promise,
  resolve: (value: object): Promise<object> => Promise.resolve(value),
  reject: (reason: unknown): Promise<never> => Promise.reject(reason),
  isInteger: Number.isInteger,
  isArray: Array.isArray,
});
