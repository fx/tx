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
  readonly sandbox: boolean;
  readonly home: boolean;
  readonly uses: readonly string[];
  readonly images: readonly string[];
  readonly capabilities: readonly string[];
  readonly fetch: true | readonly string[];
}

interface Installed {
  readonly plugins: ReadonlyMap<string, Plugin>;
  readonly unread: readonly InstalledMarketplace[];
}

interface Taken {
  readonly asked: Promise<Installed>;
  readonly stale: Promise<void>;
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
      const capabilities = member(plugin, "capabilities") ?? {};
      return {
        name: text(member(plugin, "name")),
        marketplace,
        description: given(member(plugin, "description")),
        entry: normalised(text(member(plugin, "entry"))),
        module: normalised(text(member(web, "module") ?? web)),
        styles: listed(member(web, "styles")).map(text).map(normalised),
        sandbox: member(web, "sandbox") === true,
        home: member(plugin, "home") === true,
        uses: Object.keys(member(plugin, "uses") ?? {}),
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
  let last: Taken | undefined;
  let cached: Taken | undefined;
  let coming: Promise<Installed> | undefined;
  const take = (): Taken => {
    const taken = { asked: read(), stale: tx.sleep(FRESH) };
    const expire = (): void => {
      if (cached === taken) {
        cached = undefined;
      }
    };
    [last, cached] = [taken, taken];
    taken.asked.catch(expire);
    taken.stale.then(expire, expire);
    return taken;
  };
  const turn = async (): Promise<Installed> => {
    const before = last;
    await Promise.allSettled([before?.asked, before?.stale]);
    if (last === undefined || last === before) {
      return take().asked;
    }
    return last.asked;
  };
  return {
    latest: () => (cached ?? take()).asked,
    next: () => {
      coming ??= turn().finally(() => {
        coming = undefined;
      });
      return coming;
    },
  };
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

const unknown = ({ unread }: Installed, name: string): State => ({
  status: STATUS.missing,
  lines: [
    `No plugin named ${name} has a face.`,
    ...unread.map((broken) => `Marketplace ${broken.name} may offer it: ${broken.problem}`),
  ],
});

const state = (installed: Installed, name: string): State => {
  const plugin = installed.plugins.get(name);
  if (plugin === undefined || plugin.module === "") {
    return unknown(installed, name);
  }
  const { marketplace } = plugin;
  if (marketplace.problem !== undefined) {
    const line = `Marketplace ${marketplace.name}, which offers ${name}, has a problem: ${marketplace.problem}`;
    return { status: STATUS.broken, lines: [line] };
  }
  if (marketplace.withheld.includes(name)) {
    return {
      status: STATUS.withheld,
      lines: [
        `${name} is withheld. tx marketplace list says why.`,
        `To approve it, run tx marketplace approve ${marketplace.name}`,
      ],
    };
  }
  const used = chain(installed.plugins, name, new Set());
  const apart = used.find(({ sandbox }) => sandbox);
  if (apart !== undefined) {
    const line = `${apart.name} asks to be kept apart from other plugins, which this server cannot do.`;
    return { status: STATUS.apart, lines: [line] };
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
export { faces, file, LIVE, listing, member, revision, serves, sound, state };
