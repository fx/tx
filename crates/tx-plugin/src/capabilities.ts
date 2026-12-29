import type { Sounds } from "./audio.ts";
import type { Fetching } from "./fetch.ts";
import type { Listening } from "./listen.ts";
import type { Asking, Genuine, Makers, Telling } from "./maker.ts";
import type { Library } from "./marketplaces.ts";
import type { Programs } from "./programs.ts";

interface Answer {
  readonly id: number;
  readonly ok: boolean;
  readonly json: string;
  readonly bytes: Uint8Array | undefined;
}

interface Pending {
  readonly kind: string;
  readonly resolve: (value: unknown) => void;
  readonly reject: (reason: unknown) => void;
}

interface Link {
  readonly decode: Makers["decode"];
  readonly ask: Ask;
  readonly copier: Copier;
  readonly pending: Map<number, Pending>;
  readonly fetch: Fetch;
  readonly fetching: Fetching;
  readonly listening: Listening;
  readonly programs: Programs;
  readonly library: Library;
  readonly sounds: Sounds;
  next: number;
}

type Copier = (value: unknown, path?: string) => { problem: string | undefined; copy: unknown };

const typed = Reflect.getPrototypeOf(Uint8Array.prototype) as object;

const tagged = Reflect.getOwnPropertyDescriptor(typed, Symbol.toStringTag) as PropertyDescriptor;

const intrinsic = Object.freeze({
  read: Reflect.get,
  apply: Reflect.apply,
  tag: tagged.get as () => string | undefined,
  freeze: Object.freeze,
  descriptor: Object.getOwnPropertyDescriptor,
  isArray: Array.isArray,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  parse: JSON.parse,
  promise: Promise,
  error: Error,
  typeError: TypeError,
  finite: Number.isFinite,
});

const invalid = (message: string): Promise<never> =>
  intrinsic.promise.reject(new intrinsic.typeError(message));

const guarded = (work: () => Promise<unknown>): Promise<unknown> => {
  try {
    return work();
  } catch (thrown) {
    return intrinsic.promise.reject(thrown);
  }
};

const genuine: Genuine = (value: unknown): value is Uint8Array => {
  try {
    return intrinsic.apply(intrinsic.tag, value, []) === "Uint8Array";
  } catch {
    return false;
  }
};

const ask = (link: Link, kind: string, json: string, bytes?: Uint8Array): Promise<unknown> => {
  link.next += 1;
  const id = link.next;
  return new intrinsic.promise((resolve, reject) => {
    const refused = link.ask(id, kind, json, bytes);
    if (refused === undefined) {
      link.pending.set(id, { kind, resolve, reject });
    } else {
      reject(new intrinsic.error(refused));
    }
  });
};

const notify = (link: Link, kind: string, json: string, bytes?: Uint8Array): void => {
  const refused = link.ask(0, kind, json, bytes);
  if (refused !== undefined) {
    throw new intrinsic.error(refused);
  }
};

const tell = (link: Link, kind: string, value: string): void => {
  notify(link, kind, intrinsic.stringify(value));
};

const storing = (link: Link, op: string, key: unknown, value?: unknown): Promise<unknown> => {
  if (typeof key !== "string") {
    return invalid(`tx.storage.${op} expects a string key`);
  }
  if (op !== "write") {
    return ask(link, "storage", intrinsic.stringify(intrinsic.orphan({ op, key }, null)));
  }
  const checked = link.copier(value, "value");
  if (checked.problem !== undefined) {
    return invalid(`tx.storage.write cannot store the value: ${checked.problem}`);
  }
  return ask(
    link,
    "storage",
    intrinsic.stringify(intrinsic.orphan({ op, key, value: checked.copy }, null)),
  );
};

const sleeping = (link: Link, ms: unknown): Promise<unknown> => {
  if (!intrinsic.finite(ms)) {
    return invalid("tx.sleep expects a finite number of milliseconds");
  }
  return ask(link, "sleep", intrinsic.stringify(ms));
};

const listing = (link: Link, prefix: unknown): Promise<unknown> => {
  if (prefix !== undefined && typeof prefix !== "string") {
    return invalid("tx.storage.list expects a string prefix");
  }
  return ask(link, "storage", intrinsic.stringify(intrinsic.orphan({ op: "list", prefix }, null)));
};

const capabilities = (link: Link) => ({
  clipboard: Object.freeze({
    write: (text: string): void => {
      if (typeof text !== "string") {
        throw new intrinsic.typeError("tx.clipboard.write expects a string");
      }
      tell(link, "clipboard", text);
    },
  }),
  browse: (url: string): void => {
    if (typeof url !== "string") {
      throw new intrinsic.typeError("tx.browse expects a string");
    }
    tell(link, "browse", url);
  },
  storage: Object.freeze({
    read: (key: string): Promise<unknown> => guarded(() => storing(link, "read", key)),
    write: (key: string, value: unknown): Promise<void> =>
      guarded(() => storing(link, "write", key, value)) as Promise<void>,
    remove: (key: string): Promise<void> =>
      guarded(() => storing(link, "remove", key)) as Promise<void>,
    list: (prefix?: string) => guarded(() => listing(link, prefix)) as Promise<readonly string[]>,
  }),
  fetch: link.fetch,
  listen: link.listening.listen,
  exec: link.programs.exec,
  spawn: link.programs.spawn,
  audio: Object.freeze({
    play: link.sounds.play,
  }),
  sleep: (ms: number): Promise<void> => guarded(() => sleeping(link, ms)) as Promise<void>,
  plugins: Object.freeze({
    list: (): Promise<readonly PluginInfo[]> =>
      guarded(() => ask(link, "list", "null")) as Promise<readonly PluginInfo[]>,
    open: (name: string): void => {
      if (typeof name !== "string") {
        throw new intrinsic.typeError("tx.plugins.open expects a plugin name");
      }
      tell(link, "open", name);
    },
  }),
  marketplaces: link.library.api,
});

const frozenEach = (values: unknown): unknown => {
  if (intrinsic.isArray(values)) {
    for (const value of values) {
      intrinsic.freeze(value);
    }
  }
  return intrinsic.freeze(values);
};

const delivered = (link: Link, answer: Answer, kind: string): unknown => {
  if (kind === "sleep" || kind === "write" || kind === "audio.write") {
    return undefined;
  }
  if (kind === "spawn") {
    return link.programs.spawned(answer.id, intrinsic.parse(answer.json) as string);
  }
  if (kind === "play") {
    return link.sounds.played(answer.id);
  }
  const { json, bytes } = answer;
  if (kind === "marketplaces.read") {
    return bytes;
  }
  if (link.library.tells(kind)) {
    return link.library.told(json);
  }
  if (kind === "storage" && bytes !== undefined && link.decode !== undefined) {
    return intrinsic.parse(link.decode(bytes));
  }
  const value: unknown = intrinsic.parse(json);
  if (kind === "stream") {
    return link.fetching.opened(answer.id, value as object);
  }
  if (kind === "storage" && !intrinsic.isArray(value)) {
    const text: unknown = intrinsic.descriptor(value as object, "text")?.value;
    if (typeof text !== "string") {
      return undefined;
    }
    return intrinsic.parse(text);
  }
  if (kind === "fetch" && typeof value === "object" && value !== null) {
    return intrinsic.freeze({
      status: intrinsic.read(value, "status"),
      headers: intrinsic.freeze(intrinsic.read(value, "headers")),
      bytes,
      text: intrinsic.read(value, "text"),
    });
  }
  return frozenEach(value);
};

const settle = (link: Link, answer: Answer): void => {
  const waiting = link.pending.get(answer.id);
  if (waiting === undefined) {
    if (answer.ok && answer.json[0] === "[") {
      link.listening.heard(answer.id, answer.json);
    } else {
      link.fetching.arrive(answer);
    }
    return;
  }
  link.pending.delete(answer.id);
  if (answer.ok) {
    waiting.resolve(
      guarded(() => intrinsic.promise.resolve(delivered(link, answer, waiting.kind))),
    );
  } else {
    waiting.reject(new intrinsic.error(answer.json));
  }
};

export type Ask = (
  id: number,
  kind: string,
  json: string,
  bytes: Uint8Array | undefined,
) => string | undefined;

export interface Connection {
  readonly api: ReturnType<typeof capabilities>;
  readonly permit: (provider: string) => void;
  readonly reach: (provider: string) => void;
  readonly opening: () => void;
  readonly guarded: typeof guarded;
  readonly settle: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined) => void;
  readonly waiting: () => boolean;
}

export const connect = (request: Ask, copier: Copier, makers: Makers): Connection => {
  const asking: Asking = (kind, json, bytes) => ask(link, kind, json, bytes);
  const telling: Telling = (kind, json, bytes) => {
    notify(link, kind, json, bytes);
  };
  const fetching = makers.fetching(telling);
  const link: Link = {
    ask: request,
    decode: makers.decode,
    copier,
    pending: new Map(),
    fetch: makers.sending(asking, genuine),
    fetching,
    listening: makers.listening(asking, telling, genuine, fetching.accepted),
    programs: makers.programs(asking, telling, genuine),
    library: makers.library(asking),
    sounds: makers.sounds(asking, telling, genuine),
    next: 0,
  };
  return Object.freeze({
    api: capabilities(link),
    permit: (provider: string): void => {
      tell(link, "use", provider);
    },
    reach: (provider: string): void => {
      tell(link, "reach", provider);
    },
    opening: (): void => {
      notify(link, "opening", "null");
    },
    guarded,
    settle: (id: number, ok: boolean, json: string, bytes: Uint8Array | undefined): void => {
      settle(link, { id, ok, json, bytes });
    },
    waiting: (): boolean => link.pending.size > 0 || link.fetching.open(),
  });
};
