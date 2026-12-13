import { computed, missing } from "./describe.ts";
import { intrinsic } from "./intrinsic.ts";

type Importer = (specifier: string) => Promise<object>;

type Later = (specifier: unknown) => Promise<object>;

type Parts = readonly [
  load: Importer,
  later: Later,
  exports: object,
  exportAll: (from: object) => void,
  meta: object,
];

interface Refusal {
  readonly refused: number;
  readonly message: string;
}

interface Found {
  readonly module: string;
}

type Resolution = Found | Refusal;

const isFound = (resolution: Resolution): resolution is Found =>
  intrinsic.hasOwn(resolution, "module");

interface Loaded {
  readonly exports: object;
  evaluating: boolean;
  readonly done: Promise<object>;
}

interface Chain {
  readonly name: string;
  readonly parent: Chain | undefined;
}

const within = (chain: Chain | undefined, name: string): boolean => {
  for (let link = chain; link !== undefined; link = link.parent) {
    if (link.name === name) {
      return true;
    }
  }
  return false;
};

const exporter =
  (exports: object) =>
  (from: object): void => {
    for (const key of intrinsic.ownKeys(from)) {
      if (key !== "default" && !intrinsic.hasOwn(exports, key)) {
        intrinsic.defineProperty(exports, key, {
          enumerable: true,
          configurable: true,
          get: () => intrinsic.read(from, key),
        });
      }
    }
  };

export type Body = (...parts: Parts) => Promise<void>;

export type Unit = readonly [string, Body];

export interface Configuration {
  readonly entry: string;
  readonly version: string;
  readonly limit: number;
  readonly verdicts: unknown;
  readonly resolutions: Readonly<Record<string, Readonly<Record<string, Resolution>>>>;
}

export class Runner {
  readonly #units: ReadonlyMap<string, Body>;
  readonly #configuration: Configuration;
  readonly #records = new Map<string, Loaded>();
  readonly #refusals = new WeakMap<object, number>();

  constructor(units: readonly Unit[], configuration: Configuration) {
    this.#units = new Map(units);
    this.#configuration = configuration;
  }

  refusal(value: unknown): number | undefined {
    if (typeof value !== "object" || value === null) {
      return undefined;
    }
    return this.#refusals.get(value);
  }

  load(name: string): Promise<object> {
    return this.#load(name, undefined);
  }

  #load(name: string, chain: Chain | undefined): Promise<object> {
    const known = this.#records.get(name);
    if (known !== undefined) {
      if (known.evaluating && within(chain, name)) {
        return intrinsic.resolve(known.exports);
      }
      return known.done;
    }
    const body = this.#units.get(name);
    if (body === undefined) {
      return intrinsic.reject(missing(name));
    }
    const exports: object = intrinsic.create(null);
    intrinsic.defineProperty(exports, Symbol.toStringTag, { value: "Module" });
    let settle: (value: object) => void = () => undefined;
    let fail: (reason: unknown) => void = () => undefined;
    const done = new intrinsic.promise<object>((resolve, reject) => {
      settle = resolve;
      fail = reject;
    });
    const record: Loaded = { exports, evaluating: true, done };
    this.#records.set(name, record);
    const ancestry: Chain = intrinsic.freeze({ name, parent: chain });
    const importer = (specifier: string): Promise<object> =>
      this.#import(name, specifier, ancestry);
    const later = (specifier: unknown): Promise<object> => {
      if (typeof specifier === "string") {
        return this.#import(name, specifier, undefined);
      }
      return intrinsic.reject(computed(specifier));
    };
    body(importer, later, exports, exporter(exports), intrinsic.freeze({})).then(
      () => {
        record.evaluating = false;
        settle(exports);
      },
      (reason: unknown) => {
        record.evaluating = false;
        fail(reason);
      },
    );
    return record.done;
  }

  #import(from: string, specifier: string, chain: Chain | undefined): Promise<object> {
    const table = this.#configuration.resolutions;
    if (!intrinsic.hasOwn(table, from)) {
      return intrinsic.reject(missing(specifier));
    }
    const known = table[from];
    let resolution: Resolution | undefined;
    if (known !== undefined && intrinsic.hasOwn(known, specifier)) {
      resolution = known[specifier];
    }
    if (resolution === undefined) {
      return intrinsic.reject(missing(specifier));
    }
    if (isFound(resolution)) {
      return this.#load(resolution.module, chain);
    }
    const refusal = new intrinsic.error(resolution.message);
    this.#refusals.set(refusal, resolution.refused);
    return intrinsic.reject(refusal);
  }
}
