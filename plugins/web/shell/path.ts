import { indexed } from "./indexed.ts";

const REMOVED = /^\.{1,2}$/u;
const READABLE = /%(?:24|2C|2F|3A|3B|3F|40)/gu;
const SPACE = /%20/gu;
const QUOTE = /'/gu;
const EQUALS = /%3D/gu;

type Pairs = Iterable<readonly [name: string, value: string]>;

interface Addressed {
  readonly plugin: string;
  readonly args: readonly string[];
}

const parts = (path: string): readonly string[] => path.split("/").slice(1).map(decodeURIComponent);

const addressed = (path: string): Addressed => {
  const [plugin = "", ...args] = parts(path);
  if (args.at(-1) === "") {
    args.pop();
  }
  return { plugin, args };
};

const encoded = (text: string): string => {
  if (!text.isWellFormed()) {
    throw new TypeError("no address can carry half of a surrogate pair");
  }
  return encodeURIComponent(text);
};

const part = (text: string): string => {
  if (REMOVED.test(text)) {
    throw new TypeError(`no address can carry ${text}, because browsers remove it`);
  }
  return encoded(text);
};

const readable = (text: string): string =>
  encoded(text).replace(READABLE, decodeURIComponent).replace(SPACE, "+").replace(QUOTE, "%27");

const queried = (query: Pairs): string => {
  const pairs = [...query].map(
    ([name, value]) => `${readable(name)}=${readable(value).replace(EQUALS, "=")}`,
  );
  if (pairs.length === 0) {
    return "";
  }
  return `?${pairs.join("&")}`;
};

const address = (args: readonly string[], plugin: string, query: Pairs = []): string => {
  if (plugin === "") {
    throw new TypeError("an address needs the name of a plugin");
  }
  const parted = [part(plugin), ...indexed(args, args.length, (arg) => part(arg as string))];
  if (parted.at(-1) === "") {
    parted.push("");
  }
  return `/${parted.join("/")}${queried(query)}`;
};

export { address, addressed, parts };
