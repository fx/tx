import { STATUS } from "./answers.ts";
import { allowing } from "./policy.ts";

const FRESH = 2000;
const LONGEST = 16_384;
const HASH = 44;
const UNHASHED = "=".repeat(HASH);
const LIVE = "live";
const NAME = /^[a-z\d][\w.-]*$/iu;

interface Plugin {
  readonly name: string;
  readonly marketplace: InstalledMarketplace;
  readonly description: string | undefined;
  readonly entry: string;
  readonly module: string;
  readonly styles: readonly string[];
  readonly types: string;
  readonly sandbox: boolean;
  readonly home: boolean;
  readonly uses: readonly string[];
  readonly webUses: boolean;
  readonly images: readonly string[];
  readonly capabilities: readonly string[];
  readonly fetch: true | readonly string[];
}

interface Installed {
  readonly plugins: ReadonlyMap<string, Plugin>;
  readonly unread: readonly InstalledMarketplace[];
}

interface Listing {
  readonly latest: () => Promise<Installed>;
  readonly next: () => Promise<Installed>;
}

type State =
  | { readonly status: 200; readonly face: Plugin; readonly used: readonly Plugin[] }
  | { readonly status: 403 | 404 | 500 | 501 | 503; readonly lines: readonly string[] };

const member = (value: unknown, name: string): unknown => {
  if (typeof value === "object" && value !== null && Object.hasOwn(value, name)) {
    return Reflect.get(value, name);
  }
  return undefined;
};

const given = (value: unknown): string | undefined => {
  if (typeof value === "string") {
    return value;
  }
  return undefined;
};

const text = (value: unknown): string => given(value) ?? "";

const listed = (value: unknown): readonly unknown[] => {
  if (Array.isArray(value)) {
    return value;
  }
  return [];
};

const normalised = (path: string): string => {
  const parts: string[] = [];
  for (const part of path.split("/")) {
    if (part === "..") {
      parts.pop();
    } else if (part !== "" && part !== ".") {
      parts.push(part);
    }
  }
  return parts.join("/");
};

const origins = (images: unknown): readonly string[] => {
  if (images === true) {
    return ["https:"];
  }
  return listed(images).map(text);
};

const reached = (fetch: unknown): true | readonly string[] =>
  fetch === true || listed(fetch).map(text);

const declared = (marketplace: InstalledMarketplace): readonly Plugin[] =>
  listed(member(marketplace.manifest, "plugins"))
    .map((plugin): Plugin => {
      const web = member(plugin, "web");
      const webUses = member(plugin, "webUses");
      const capabilities = member(plugin, "capabilities") ?? {};
      return {
        name: text(member(plugin, "name")),
        marketplace,
        description: given(member(plugin, "description")),
        entry: normalised(text(member(plugin, "entry"))),
        module: normalised(text(member(web, "module") ?? web)),
        styles: listed(member(web, "styles")).map(text).map(normalised),
        types: normalised(text(member(web, "types"))),
        sandbox: member(web, "sandbox") === true,
        home: member(plugin, "home") === true,
        uses: [member(plugin, "uses"), webUses].flatMap((uses) => Object.keys(uses ?? {})),
        webUses: webUses !== undefined,
        images: origins(member(capabilities, "images")),
        capabilities: Object.keys(capabilities),
        fetch: reached(member(capabilities, "fetch")),
      };
    })
    .filter(({ name }) => NAME.test(name));

const read = async (): Promise<Installed> => {
  const marketplaces = await tx.marketplaces.list();
  const sound = marketplaces.filter(({ problem }) => problem === undefined);
  const broken = marketplaces.filter(({ problem }) => problem !== undefined);
  const plugins = new Map<string, Plugin>();
  for (const plugin of [...sound, ...broken].flatMap(declared)) {
    if (!plugins.has(plugin.name)) {
      plugins.set(plugin.name, plugin);
    }
  }
  return { plugins, unread: broken.filter(({ manifest }) => manifest === undefined) };
};

const listing = (): Listing => {
  let cached: Promise<Installed> | undefined;
  let coming: Promise<Installed> | undefined;
  let ended: Promise<unknown> = Promise.resolve();
  let stale = ended;
  const take = (): Promise<Installed> => {
    const taken = read();
    const expire = (): void => {
      if (cached === taken) {
        cached = undefined;
      }
    };
    [cached, coming] = [taken, undefined];
    ended = taken.catch(expire);
    stale = tx.sleep(FRESH).then(expire, expire);
    return taken;
  };
  const latest = (): Promise<Installed> => {
    if (cached !== undefined) {
      return cached;
    }
    coming ??= ended.then(take);
    return coming;
  };
  return { latest, next: () => stale.then(latest) };
};

const revision = ({ live, commit = "" }: InstalledMarketplace): string => {
  if (live) {
    return LIVE;
  }
  return commit;
};

const file = (marketplace: string, path: string, at: string): MarketplaceFile => {
  if (at === LIVE) {
    return { marketplace, path };
  }
  return { marketplace, path, commit: at };
};

const beside = ({ marketplace, entry }: Plugin, path: string): MarketplaceFile => {
  const directory = entry.split("/").slice(0, -1);
  return file(marketplace.name, [...directory, path].join("/"), revision(marketplace));
};

const chain = (
  plugins: ReadonlyMap<string, Plugin>,
  name: string,
  seen: Set<string>,
): readonly Plugin[] => {
  const plugin = plugins.get(name);
  if (plugin === undefined || seen.has(name)) {
    return [];
  }
  seen.add(name);
  return [...plugin.uses.flatMap((used) => chain(plugins, used, seen)), plugin];
};

const unknown = ({ unread }: Installed, name: string, has: string): readonly string[] => [
  `No plugin named ${name} ${has}.`,
  ...unread.map((broken) => `Marketplace ${broken.name} may offer it: ${broken.problem}`),
];

const named = (list: unknown, name: string): unknown =>
  listed(list).find((one) => member(one, "plugin") === name);

const stopped = (name: string, blocked: unknown, remedy: string): readonly string[] => {
  if (blocked === undefined) {
    return [`${name} is withheld. tx marketplace list says why and what to do.`];
  }
  const found = named(blocked, name);
  if (found === undefined) {
    return [`${name} is withheld. tx marketplace list says why.`, `To approve it, ${remedy}`];
  }
  return [`${name} cannot run: ${text(member(found, "problem"))}.`];
};

const withheld = ({ name, entry, marketplace }: Plugin): readonly string[] | undefined => {
  const remedy = `run tx marketplace approve ${marketplace.name}`;
  if (marketplace.withheld.includes(name)) {
    return stopped(name, member(marketplace, "blocked"), remedy);
  }
  const held = named(member(marketplace, "withheldWeb"), name);
  if (held === undefined) {
    return undefined;
  }
  const unaffected = [`This does not affect tx ${name}.`].filter(() => entry !== "");
  const problem = member(held, "problem");
  if (problem === undefined) {
    return [
      `The face of ${name} is withheld. tx marketplace list says why.`,
      ...unaffected,
      `To approve the face, ${remedy}`,
    ];
  }
  return [`The face of ${name} cannot be served: ${text(problem)}.`, ...unaffected];
};

const unsupported = (
  { name, marketplace }: Plugin,
  used: readonly Plugin[],
): string | undefined => {
  const apart = used.find(({ sandbox }) => sandbox);
  if (apart !== undefined) {
    return `${apart.name} asks to be kept apart from other plugins, which this server cannot do.`;
  }
  const declaring = used.find(({ webUses }) => webUses);
  if (declaring !== undefined && member(marketplace, "withheldWeb") === undefined) {
    return `The face of ${name} needs a tx later than ${tx.version}: ${declaring.name} declares webUses, which this one does not know.`;
  }
  return undefined;
};

const state = (installed: Installed, name: string): State => {
  const plugin = installed.plugins.get(name);
  if (plugin === undefined || plugin.module === "") {
    return { status: STATUS.missing, lines: unknown(installed, name, "has a face") };
  }
  const { marketplace } = plugin;
  if (marketplace.problem !== undefined) {
    const line = `Marketplace ${marketplace.name}, which offers ${name}, has a problem: ${marketplace.problem}`;
    return { status: STATUS.broken, lines: [line] };
  }
  const why = withheld(plugin);
  if (why !== undefined) {
    return { status: STATUS.withheld, lines: why };
  }
  const used = chain(installed.plugins, name, new Set());
  const lacking = unsupported(plugin, used);
  if (lacking !== undefined) {
    return { status: STATUS.unsupported, lines: [lacking] };
  }
  const images = used.flatMap((user) => user.images);
  if (allowing(images, UNHASHED).length > LONGEST) {
    const line = `${name} and the plugins it uses declare too many image origins for one page.`;
    return { status: STATUS.failed, lines: [line] };
  }
  return { status: STATUS.served, face: plugin, used };
};

const sound = (installed: Installed): readonly Plugin[] =>
  [...installed.plugins.values()].filter(({ marketplace }) => marketplace.problem === undefined);

const faces = (installed: Installed): readonly Plugin[] =>
  sound(installed).filter(({ module }) => module !== "");

const serves = (installed: Installed, marketplace: string, at: string): boolean =>
  faces(installed).some(
    (plugin) =>
      plugin.marketplace.name === marketplace &&
      plugin.marketplace.live === (at === LIVE) &&
      state(installed, plugin.name).status === STATUS.served,
  );

export type { Installed, Listing, Plugin };
export { beside, faces, file, LIVE, listing, member, revision, serves, sound, state, unknown };
