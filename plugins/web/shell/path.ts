import { indexed } from "./indexed.ts";

const REMOVED = /^\.{1,2}$/u;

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

const part = (text: string): string => {
  if (REMOVED.test(text)) {
    throw new TypeError(`no address can carry ${text}, because browsers remove it`);
  }
  if (!text.isWellFormed()) {
    throw new TypeError("no address can carry half of a surrogate pair");
  }
  return encodeURIComponent(text);
};

const address = (args: readonly string[], plugin: string): string => {
  if (plugin === "") {
    throw new TypeError("an address needs the name of a plugin");
  }
  const parted = [part(plugin), ...indexed(args, args.length, (arg) => part(arg as string))];
  const path = `/${parted.join("/")}`;
  if (parted.at(-1) === "") {
    return `${path}/`;
  }
  return path;
};

export { address, addressed, parts };
