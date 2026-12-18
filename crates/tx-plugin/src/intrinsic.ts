const typed = Reflect.getPrototypeOf(Uint8Array.prototype) as object;

const measured = Reflect.getOwnPropertyDescriptor(typed, "length") as PropertyDescriptor;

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
  bytes: Uint8Array,
  construct: Reflect.construct,
  string: String,
  hasOwn: Object.hasOwn,
  create: Object.create,
  freeze: Object.freeze,
  objectPrototype: Object.prototype,
  error: Error,
  promise: Promise,
  resolve: (value: object): Promise<object> => Promise.resolve(value),
  reject: (reason: unknown): Promise<never> => Promise.reject(reason),
  isInteger: Number.isInteger,
  isArray: Array.isArray,
});
