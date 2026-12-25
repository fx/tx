import { read } from "./address.ts";
import { reason, STATUS } from "./answers.ts";
import { compiles, served } from "./files.ts";
import { file, type Installed, type Plugin, revision, serves, state } from "./installed.ts";
import { offers } from "./page.ts";

const MOST = 1000;
const OWN = "tx:";
const RELATIVE = /^(?:\/(?!\/)|\.{1,2}\/)/u;
const ENDING = /[?#]/u;
const DOT = /%2e/giu;
const DROPPED = /[\t\n\r]/gu;

interface Module {
  readonly plugin: Plugin;
  readonly marketplace: string;
  readonly at: string;
  readonly path: string;
}

interface Problem {
  readonly problem: string;
  readonly marketplace?: string;
  readonly file?: string;
  readonly line?: number | undefined;
  readonly column?: number | undefined;
}

type Found = Promise<Problem | undefined>;
type Tell = (problem: string) => Problem;

const resolved = (specifier: string, { marketplace, at, path }: Module): string | undefined => {
  if (!RELATIVE.test(specifier)) {
    return undefined;
  }
  const [asked = ""] = specifier.replace(DROPPED, "").split(ENDING, 1);
  const directory = path.split("/").slice(0, -1);
  const parts = ["", "-", "m", ...[marketplace, at, ...directory].map(encodeURIComponent)];
  if (asked.startsWith("/")) {
    parts.length = 0;
  }
  for (const part of asked.replaceAll("\\", "/").replace(DOT, ".").split("/")) {
    if (part === "..") {
      parts.splice(Math.max(parts.length - 1, 1));
    } else if (part !== ".") {
      parts.push(part);
    }
  }
  return parts.join("/");
};

const unoffered = (specifier: string, { name, uses }: Plugin): string => {
  const provider = specifier.slice(OWN.length);
  if (!specifier.startsWith(OWN)) {
    return `the page does not offer "${specifier}"`;
  }
  if (provider === name) {
    return `${name} has to import its own files by relative path, not as "${specifier}"`;
  }
  if (uses.includes(provider)) {
    return `the page does not offer "${specifier}", because ${provider} has no face`;
  }
  return `the page does not offer "${specifier}"; declare ${provider} in the uses of ${name}`;
};

const first = <Item>(items: readonly Item[], look: (item: Item) => Found): Found =>
  items.reduce<Found>(
    async (found, item) => (await found) ?? (await look(item)),
    Promise.resolve(undefined),
  );

const search = (
  installed: Installed,
  face: Plugin,
  used: readonly Plugin[],
  shell: string,
): Found => {
  const offered = offers(face, used, shell);
  const seen = new Set<string>();

  const visit = async (module: Module, tell: Tell): Found => {
    const { marketplace, at, path } = module;
    const key = [marketplace, at, path].join("/");
    if (seen.has(key) || seen.size === MOST) {
      return undefined;
    }
    seen.add(key);
    if (!serves(installed, marketplace, at)) {
      return tell(`no marketplace with a served face has ${path}`);
    }
    if (!compiles(path)) {
      const { status, body } = await served(marketplace, at, path);
      if (status === undefined) {
        return undefined;
      }
      return tell(String(body).trimEnd());
    }
    try {
      const found = await tx.marketplaces.module(file(marketplace, path, at));
      if ("problem" in found) {
        return { ...found, marketplace };
      }
      const imports = found.imports.filter(({ dynamic }) => !dynamic);
      return await first(imports, (one) => follow(module, one));
    } catch (error) {
      return tell(reason(error));
    }
  };

  const follow = async (from: Module, { specifier, line, column }: ModuleImport): Found => {
    const tell = (problem: string): Problem => ({
      problem,
      marketplace: from.marketplace,
      file: from.path,
      line,
      column,
    });
    const address = offered.get(specifier) ?? resolved(specifier, from);
    if (address === undefined) {
      return tell(unoffered(specifier, from.plugin));
    }
    const to = read(address);
    if (to.kind === "shell") {
      return undefined;
    }
    if (to.kind !== "file") {
      return tell(`no file is at "${specifier}"`);
    }
    const plugin = used.find(({ name }) => specifier === `${OWN}${name}`) ?? from.plugin;
    return await visit(
      { plugin, marketplace: to.marketplace, at: to.revision, path: to.path },
      tell,
    );
  };

  const { marketplace, module: path } = face;
  return visit(
    { plugin: face, marketplace: marketplace.name, at: revision(marketplace), path },
    (problem) => ({ problem, marketplace: marketplace.name, file: path }),
  );
};

const told = (status: number, problem: Problem | undefined, updated: boolean): Answer => ({
  status,
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ problem, updated }),
  gzip: true,
});

export const check = async (
  installed: Installed,
  name: string,
  shell: string,
  updated: boolean,
): Promise<Answer> => {
  const found = state(installed, name);
  if (found.status !== STATUS.served) {
    return told(found.status, { problem: found.lines.join(" ") }, updated);
  }
  return told(STATUS.served, await search(installed, found.face, found.used, shell), updated);
};
