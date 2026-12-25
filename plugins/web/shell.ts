import { plain, STATUS, TEXT } from "./answers.ts";
import { kept, SCRIPT } from "./files.ts";
import { file, type Installed, revision } from "./installed.ts";

interface Vendored {
  readonly modules: readonly { readonly file: string }[];
  readonly licence: { readonly file: string };
}

type Shell = (at: string, path: string) => Answer;

const beside = (entry: string): readonly string[] => {
  const parts: string[] = [];
  for (const part of entry.split("/")) {
    if (part === "..") {
      parts.pop();
    } else if (part !== "" && part !== ".") {
      parts.push(part);
    }
  }
  return parts.slice(0, -1);
};

export const shell = async ({ plugins }: Installed): Promise<Shell> => {
  const web = plugins.get("web");
  if (web === undefined) {
    throw new Error("no installed marketplace declares web");
  }
  const running = revision(web.marketplace);
  const directory = beside(web.entry);
  const read = (path: string): Promise<Uint8Array> =>
    tx.marketplaces.read(
      file(web.marketplace.name, [...directory, ...path.split("/")].join("/"), running),
    );
  const record = String.fromCharCode(...(await read("react/vendor.json")));
  const { modules, licence } = JSON.parse(record) as Vendored;
  const names = [...modules.map((module) => module.file), licence.file];
  const files = new Map(
    await Promise.all(names.map(async (name) => [name, await read(name)] as const)),
  );
  return (at, path) => {
    const body = files.get(path);
    if (body === undefined || at !== running) {
      return plain(STATUS.missing, "tx web has no such file; load the page again");
    }
    if (path === licence.file) {
      return kept(at, TEXT, body, true);
    }
    return kept(at, SCRIPT, body, true);
  };
};
