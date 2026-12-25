import { plain, STATUS, TEXT } from "./answers.ts";
import { CSS, kept, place, SCRIPT } from "./files.ts";
import { file, type Installed, revision } from "./installed.ts";

const MODULES = [
  "address.ts",
  "boundary.tsx",
  "check.tsx",
  "chunks.ts",
  "commands.ts",
  "events.ts",
  "failure.ts",
  "fetch.ts",
  "indexed.ts",
  "life.ts",
  "links.ts",
  "live.ts",
  "main.tsx",
  "notice.tsx",
  "origin.ts",
  "page.ts",
  "palette.tsx",
  "path.ts",
  "plain.ts",
  "plugins.ts",
  "refusal.ts",
  "retry.ts",
  "routes.ts",
  "selection.ts",
  "shown.ts",
  "storage.ts",
  "stream.ts",
  "tx.ts",
  "update.ts",
  "web.tsx",
  "wire.ts",
];

interface Vendored {
  readonly modules: readonly { readonly file: string }[];
  readonly licence: { readonly file: string };
}

interface Shell {
  readonly at: string;
  readonly updated: (installed: Installed) => boolean;
  readonly answer: (at: string, path: string) => Answer;
}

export const shell = async ({ plugins }: Installed): Promise<Shell> => {
  const web = plugins.get("web");
  if (web === undefined) {
    throw new Error("no installed marketplace declares web");
  }
  const running = revision(web.marketplace);
  const directory = web.entry.split("/").slice(0, -1);
  const own = (path: string): MarketplaceFile =>
    file(web.marketplace.name, [...directory, path].join("/"), running);
  const read = (path: string): Promise<Uint8Array> => tx.marketplaces.read(own(path));
  const compiled = async (path: string): Promise<string> => {
    const found = await tx.marketplaces.module(own(path));
    if ("problem" in found) {
      throw new Error(`${place(found)}: ${found.problem}`);
    }
    return found.code;
  };
  const record = String.fromCharCode(...(await read("react/vendor.json")));
  const { modules, licence } = JSON.parse(record) as Vendored;
  const files = new Map(
    await Promise.all([
      ...modules.map(async ({ file: name }) => [name, SCRIPT, await read(name)] as const),
      ...MODULES.map((name) => `shell/${name}`).map(
        async (name) => [name, SCRIPT, await compiled(name)] as const,
      ),
      ...[
        [licence.file, TEXT],
        ["shell/shell.css", CSS],
      ].map(async ([name = "", type = ""]) => [name, type, await read(name)] as const),
    ]).then((found) => found.map(([name, type, body]) => [name, { type, body }] as const)),
  );
  return {
    at: running,
    updated: (now) => {
      const next = now.plugins.get("web")?.marketplace;
      return (
        next !== undefined && !(next.name === web.marketplace.name && revision(next) === running)
      );
    },
    answer: (at, path) => {
      const found = files.get(path);
      if (found === undefined || at !== running) {
        return plain(STATUS.missing, "tx web has no such file; load the page again");
      }
      return kept(at, found.type, found.body, true);
    },
  };
};
