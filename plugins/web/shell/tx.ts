import { located } from "./address.ts";
import { known } from "./events.ts";
import { fetching } from "./fetch.ts";
import { page } from "./page.ts";
import { demand, refused } from "./refusal.ts";
import { storage } from "./storage.ts";
import { navigate } from "./web.tsx";

const SCHEMES = ["http:", "https:", "mailto:"];
const LONGEST_ADDRESS = 2048;
const SHORTEST_SLEEP = 16;
const LONGEST_TIMER = 2_147_483_647;

const unopenable = (address: URL | undefined): string | undefined => {
  if (address === undefined) {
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
  const address = located(url);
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
  const catalog = await known();
  return Object.freeze(
    catalog.map(({ name, marketplace, description, entry }) =>
      Object.freeze({
        name,
        marketplace,
        ...(description !== undefined && { description }),
        entry,
      }),
    ),
  );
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
  storage,
  fetch: fetching,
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
