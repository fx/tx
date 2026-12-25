import { plain, reason, STATUS } from "./answers.ts";
import { file, LIVE } from "./installed.ts";

const EXTENSION = /\.[^./]+$/u;
const MODULES = new Set(["ts", "mts", "tsx", "js", "mjs"]);
const ATTRIBUTED = new Set(["css", "json"]);
const CSS = "text/css; charset=utf-8";
const SCRIPT = "text/javascript; charset=utf-8";

const TEXTS = new Map([
  ["css", CSS],
  ["json", "application/json"],
  ["svg", "image/svg+xml"],
]);

const BINARIES = new Map([
  ["png", "image/png"],
  ["jpg", "image/jpeg"],
  ["jpeg", "image/jpeg"],
  ["gif", "image/gif"],
  ["webp", "image/webp"],
  ["avif", "image/avif"],
  ["ico", "image/x-icon"],
  ["woff", "font/woff"],
  ["woff2", "font/woff2"],
]);

const caching = (at: string): string => {
  if (at === LIVE) {
    return "no-store";
  }
  return "private, max-age=31536000, immutable";
};

const extended = (path: string): string => EXTENSION.exec(path)?.[0].slice(1) ?? "";

const compiles = (path: string): boolean => MODULES.has(extended(path));

const attributed = (path: string): boolean => ATTRIBUTED.has(extended(path));

const kept = (at: string, type: string, body: string | Uint8Array, gzip: boolean): Answer => ({
  headers: { "content-type": type, "cache-control": caching(at) },
  body,
  gzip,
});

const place = ({ file: name, line, column }: ModuleProblem): string =>
  [name, line, column].filter((part) => part !== undefined).join(":");

const compiled = async (asked: MarketplaceFile, at: string): Promise<Answer> => {
  const found = await tx.marketplaces.module(asked);
  if ("problem" in found) {
    return plain(STATUS.unparsable, `${place(found)}: ${found.problem}`);
  }
  return kept(at, SCRIPT, found.code, true);
};

const served = async (marketplace: string, at: string, path: string): Promise<Answer> => {
  const extension = extended(path);
  const words = TEXTS.get(extension);
  const type = words ?? BINARIES.get(extension);
  const asked = file(marketplace, path, at);
  try {
    if (compiles(path)) {
      return await compiled(asked, at);
    }
    if (type !== undefined) {
      return kept(at, type, await tx.marketplaces.read(asked), words !== undefined);
    }
  } catch (error) {
    return plain(STATUS.missing, reason(error));
  }
  return plain(STATUS.missing, "files of this kind are not served");
};

export { attributed, CSS, compiles, kept, place, SCRIPT, served };
