import { reason } from "./answers.ts";
import type { Action, Planned } from "./credentials.ts";
import { beside, file, type Installed, listing, revision, trouble, unknown } from "./installed.ts";

const OWN = ["types/face.d.ts", "types/react.d.ts"];
const PIECE = 65_536;
const CHUNK = 8192;
const LONGEST = 4;
const CONTINUED = 0x80;
const LEADING = 0xc0;
const HEX = 16;
const ENCODED = /[%\u0080-\u00ff]/gu;

const continues = (byte = 0): boolean => byte >= CONTINUED && byte < LEADING;

const boundary = (bytes: Uint8Array): number => {
  let end = PIECE;
  while (end > PIECE - LONGEST && continues(bytes[end])) {
    end -= 1;
  }
  return end;
};

const percent = (character: string): string => `%${character.charCodeAt(0).toString(HEX)}`;

const piece = (bytes: Uint8Array): string => {
  const chunks: string[] = [];
  for (let at = 0; at < bytes.length; at += CHUNK) {
    chunks.push(String.fromCharCode(...bytes.subarray(at, at + CHUNK)));
  }
  return decodeURIComponent(chunks.join("").replace(ENCODED, percent));
};

const decoded = async (bytes: Uint8Array, before = ""): Promise<string> => {
  const end = boundary(bytes);
  const text = before + piece(bytes.subarray(0, end));
  if (end >= bytes.length) {
    return text;
  }
  await tx.sleep(0);
  return decoded(bytes.subarray(end), text);
};

const read = async (asked: MarketplaceFile): Promise<string> => {
  const bytes = await tx.marketplaces.read(asked).catch((error: unknown) => {
    throw new Error(`${asked.path} cannot be read: ${reason(error)}`, { cause: error });
  });
  return await decoded(bytes).catch((error: unknown) => {
    throw new Error(`${asked.path} is not UTF-8`, { cause: error });
  });
};

const declarations = (
  installed: Installed,
  name: string | undefined,
): readonly MarketplaceFile[] => {
  const plugin = installed.plugins.get(name ?? "web");
  if (plugin === undefined || (name !== undefined && plugin.types === "")) {
    throw new Error(
      unknown(installed, name ?? "web", "declares types for its browser module").join("\n"),
    );
  }
  const problem = trouble(plugin);
  if (problem !== undefined) {
    throw new Error(problem);
  }
  if (name === undefined) {
    return OWN.map((path) => beside(plugin, path));
  }
  const { marketplace, types } = plugin;
  return [file(marketplace.name, types, revision(marketplace))];
};

const printing =
  (name: string | undefined): Action =>
  async ({ out }) => {
    const files = declarations(await listing().latest(), name);
    const texts = await Promise.all(files.map(read));
    out(texts.join(""));
    return 0;
  };

export const planned = ([name, ...rest]: readonly string[]): Planned => {
  if (rest.length > 0) {
    return { problem: "types takes the name of one plugin" };
  }
  if (name?.startsWith("-")) {
    return { problem: `types takes no option, so not ${name}` };
  }
  return printing(name);
};
