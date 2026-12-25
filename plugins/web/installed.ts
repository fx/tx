import { STATUS } from "./answers.ts";
import { allowing } from "./policy.ts";

const FRESH = 2000;
const LONGEST = 16_384;
const LIVE = "live";
const NAME = /^[a-z\d][\w.-]*$/iu;

interface Plugin {
  readonly name: string;
  readonly marketplace: InstalledMarketplace;
  readonly description: string;
  readonly entry: string;
  readonly face: boolean;
  readonly sandbox: boolean;
  readonly home: boolean;
  readonly uses: readonly string[];
  readonly images: readonly string[];
}

interface Installed {
  readonly plugins: ReadonlyMap<string, Plugin>;
  readonly unread: readonly InstalledMarketplace[];
}

type State =
  | { readonly status: 200; readonly policy: string }
  | { readonly status: 403 | 404 | 500 | 501 | 503; readonly lines: readonly string[] };

const member = (value: unknown, name: string): unknown => {
  if (typeof value === "object" && value !== null && Object.hasOwn(value, name)) {
    return Reflect.get(value, name);
  }
  return undefined;
};

const text = (value: unknown): string => {
  if (typeof value === "string") {
    return value;
  }
  return "";
};

const listed = (value: unknown): readonly unknown[] => {
  if (Array.isArray(value)) {
    return value;
  }
  return [];
};

const origins = (images: unknown): readonly string[] => {
  if (images === true) {
    return ["https:"];
  }
  return listed(images).map(text);
};

const declared = (marketplace: InstalledMarketplace): readonly Plugin[] =>
  listed(member(marketplace.manifest, "plugins"))
    .map((plugin): Plugin => {
      const web = member(plugin, "web");
      return {
        name: text(member(plugin, "name")),
        marketplace,
        description: text(member(plugin, "description")),
        entry: text(member(plugin, "entry")),
        face: text(member(web, "module") ?? web) !== "",
        sandbox: member(web, "sandbox") === true,
        home: member(plugin, "home") === true,
        uses: Object.keys(member(plugin, "uses") ?? {}),
        images: origins(member(member(plugin, "capabilities"), "images")),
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

const listing = (): (() => Promise<Installed>) => {
  let latest: Promise<Installed> | undefined;
  return () => {
    if (latest !== undefined) {
      return latest;
    }
    const asked = read();
    const expire = (): void => {
      if (latest === asked) {
        latest = undefined;
      }
    };
    latest = asked;
    asked.catch(expire);
    tx.sleep(FRESH).then(expire, expire);
    return asked;
  };
};

const revision = ({ live, commit }: InstalledMarketplace): string | undefined => {
  if (live) {
    return LIVE;
  }
  return commit;
};

const file = (marketplace: string, path: string, at: string | undefined): MarketplaceFile => {
  if (at === undefined || at === LIVE) {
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
  if (plugin?.face !== true) {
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
  const policy = allowing(used.flatMap(({ images }) => images));
  if (policy.length > LONGEST) {
    const line = `${name} and the plugins it uses declare too many image origins for one page.`;
    return { status: STATUS.failed, lines: [line] };
  }
  return { status: STATUS.served, policy };
};

const faces = ({ plugins }: Installed): readonly Plugin[] =>
  [...plugins.values()].filter(
    ({ face, marketplace }) => face && marketplace.problem === undefined,
  );

const serves = (installed: Installed, marketplace: string, at: string): boolean =>
  faces(installed).some(
    (plugin) =>
      plugin.marketplace.name === marketplace &&
      plugin.marketplace.live === (at === LIVE) &&
      state(installed, plugin.name).status === STATUS.served,
  );

export type { Installed, Plugin };
export { faces, file, LIVE, listing, revision, serves, state };
