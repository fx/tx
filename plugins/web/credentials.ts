import { member } from "./installed.ts";
import { canonical } from "./origin.ts";
import { digest, hexadecimal } from "./sha256.ts";

const PREFIX = "credential/";
const TOKEN = /^[\w!#$%&'*+.^`|~-]+$/u;
const VALUE = /^[ -~]+$/u;
const ENDING = /\r?\n$/u;
const REFUSED = new Set(["host", "content-length", "transfer-encoding"]);

interface Credential {
  readonly origin: string;
  readonly header: string;
  readonly value: string;
}

type Action = (invocation: Invocation) => Promise<number>;
type Planned = Action | { readonly problem: string };

const keyed = (origin: string): string =>
  `${PREFIX}${hexadecimal(digest(Uint8Array.from(origin, (letter) => letter.charCodeAt(0))))}`;

const stored = async (key: string): Promise<Credential | undefined> => {
  const unread = `the stored value ${key} is not a credential; set or remove it again`;
  const found = await tx.storage.read(key).catch(() => {
    throw new Error(unread);
  });
  if (found === undefined) {
    return undefined;
  }
  const [origin, header, value] = ["origin", "header", "value"].map((name) => member(found, name));
  if (
    typeof origin !== "string" ||
    typeof header !== "string" ||
    typeof value !== "string" ||
    keyed(origin) !== key
  ) {
    throw new Error(unread);
  }
  return { origin, header, value };
};

const credential = (origin: string): Promise<Credential | undefined> => stored(keyed(origin));

const received = async (invocation: Invocation, before = ""): Promise<string> => {
  const piece = await invocation.read();
  if (piece === undefined) {
    return before.replace(ENDING, "");
  }
  return received(invocation, before + piece);
};

const setting =
  (origin: string, header: string): Action =>
  async (invocation) => {
    const value = await received(invocation);
    if (!VALUE.test(value)) {
      invocation.err(
        "tx web: standard input has to hold the value of the header, one line of printable ASCII\n",
      );
      return 1;
    }
    await tx.storage.write(keyed(origin), { origin, header, value });
    return 0;
  };

const listing: Action = async ({ out }) => {
  const keys = await tx.storage.list(PREFIX);
  const found = await Promise.all(keys.map(stored));
  const lines = found.flatMap((one) => (one && [`${one.origin} ${one.header}\n`]) ?? []);
  out(lines.toSorted().join(""));
  return 0;
};

const removing =
  (origin: string): Action =>
  async ({ err }) => {
    const key = keyed(origin);
    if (!(await tx.storage.list(key)).includes(key)) {
      err(`tx web: no credential is set for ${origin}\n`);
      return 1;
    }
    await tx.storage.remove(key);
    return 0;
  };

const planned = ([action, given = "", ...rest]: readonly string[]): Planned => {
  if (action === "list" && given === "" && rest.length === 0) {
    return listing;
  }
  if (action !== "set" && action !== "remove") {
    return { problem: "credential takes set, list or remove" };
  }
  const origin = canonical(given);
  if (origin === undefined) {
    return {
      problem: `credential ${action} needs an http or https origin with nothing after the host and port`,
    };
  }
  if (action === "remove" && rest.length === 0) {
    return removing(origin);
  }
  const [option = "--header", name = "", ...more] = rest;
  if (action === "remove" || more.length > 0 || option !== "--header") {
    return { problem: `credential ${action} was given an argument it does not take` };
  }
  const header = (rest.length === 0 && "authorization") || name.toLowerCase();
  if (!TOKEN.test(header)) {
    return { problem: "--header needs the name of a header" };
  }
  if (REFUSED.has(header)) {
    return { problem: `--header cannot be ${header}` };
  }
  return setting(origin, header);
};

export type { Credential };
export { credential, planned };
