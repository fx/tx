import { page } from "./page.ts";
import { navigate } from "./web.tsx";

const SCHEMES = ["http:", "https:", "mailto:"];
const FORBIDDEN_HOST = /[%<>^|]/u;
const LONGEST_ADDRESS = 2048;
const SHORTEST_SLEEP = 16;
const LONGEST_TIMER = 2_147_483_647;

const refused = (member: string, reason: string): Error =>
  new Error(`tx.${member} is refused: ${reason}`);

const demand = (capability: string): void => {
  if (!page.capabilities.includes(capability)) {
    throw refused(
      capability,
      `the plugin has not declared the ${capability} capability, or it was not approved`,
    );
  }
};

const unopenable = (address: URL | null): string | undefined => {
  if (address === null || FORBIDDEN_HOST.test(address.hostname)) {
    return "it is not an address";
  }
  if (!SCHEMES.includes(address.protocol)) {
    return `its scheme ${address.protocol.slice(0, -1)} is not http, https or mailto`;
  }
  if (address.username !== "" || address.password !== "") {
    return "it carries a username or a password";
  }
  if (address.href.length > LONGEST_ADDRESS) {
    return `it is ${address.href.length} characters long, more than the ${LONGEST_ADDRESS} an address may have`;
  }
  return undefined;
};

const browse = (url: string): void => {
  if (typeof url !== "string") {
    throw new TypeError("tx.browse expects a string");
  }
  demand("browse");
  const address = URL.parse(url);
  const reason = unopenable(address);
  if (reason !== undefined) {
    throw refused("browse", `the address cannot be opened because ${reason}`);
  }
  open(address?.href, "_blank", "noopener,noreferrer");
};

const copy = (text: string): void => {
  const given = (event: ClipboardEvent): void => {
    event.clipboardData?.setData("text/plain", text);
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  addEventListener("copy", given, { capture: true });
  document.execCommand("copy");
  removeEventListener("copy", given, { capture: true });
};

const write = (text: string): void => {
  if (typeof text !== "string") {
    throw new TypeError("tx.clipboard.write expects a string");
  }
  demand("clipboard");
  if ("clipboard" in navigator) {
    navigator.clipboard.writeText(text).catch(() => undefined);
  } else {
    copy(text);
  }
};

const list = async (): Promise<readonly PluginInfo[]> => {
  demand("plugins");
  const answer = await fetch("/-/plugins");
  if (!answer.ok) {
    throw new Error(`tx.plugins.list failed: tx web answered with status ${answer.status}`);
  }
  const plugins = (await answer.json()) as readonly PluginInfo[];
  return Object.freeze(plugins.map((plugin) => Object.freeze(plugin)));
};

const show = (name: string): void => {
  if (typeof name !== "string") {
    throw new TypeError("tx.plugins.open expects a plugin name");
  }
  demand("plugins");
  navigate([], { plugin: name });
};

const wait = (until: number, done: () => void): void => {
  const left = until - performance.now();
  if (left > 0) {
    setTimeout(wait, Math.min(left, LONGEST_TIMER), until, done);
  } else {
    done();
  }
};

const sleep = (ms: number): Promise<void> => {
  if (!Number.isFinite(ms)) {
    return Promise.reject(new TypeError("tx.sleep expects a finite number of milliseconds"));
  }
  return new Promise((resolve) => {
    wait(performance.now() + Math.max(ms, SHORTEST_SLEEP), resolve);
  });
};

const unprovided = (member: string): Error =>
  refused(member, "a browser does not provide it to a face");

const throws = (member: string) => (): never => {
  throw unprovided(member);
};

const rejects = (member: string) => (): Promise<never> => Promise.reject(unprovided(member));

const later = (member: string, capability: string) => (): Promise<never> =>
  new Promise((_, reject) => {
    demand(capability);
    reject(refused(member, "tx web does not provide it yet"));
  });

const use = (provider: string): never => {
  throw refused("use", `a face imports tx:${provider} instead`);
};

const api: Tx & Readonly<Record<string, unknown>> = {
  version: page.version,
  mount: throws("mount"),
  command: throws("command"),
  provide: throws("provide"),
  stopping: throws("stopping"),
  use,
  select: rejects("select"),
  input: rejects("input"),
  grid: Object.freeze({ print: throws("grid.print"), select: rejects("grid.select") }),
  clipboard: Object.freeze({ write }),
  browse,
  storage: Object.freeze({
    read: later("storage.read", "storage"),
    write: later("storage.write", "storage"),
    remove: later("storage.remove", "storage"),
    list: later("storage.list", "storage"),
  }),
  fetch: later("fetch", "fetch"),
  listen: rejects("listen"),
  exec: rejects("exec"),
  spawn: rejects("spawn"),
  audio: Object.freeze({ play: rejects("audio.play") }),
  plugins: Object.freeze({ list, open: show }),
  marketplaces: Object.freeze({
    list: rejects("marketplaces.list"),
    read: rejects("marketplaces.read"),
    module: rejects("marketplaces.module"),
    update: rejects("marketplaces.update"),
  }),
  sleep,
};

export const provide = (): void => {
  Object.defineProperty(globalThis, "tx", { value: Object.freeze(api) });
};
