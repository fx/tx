import { json, plain, reason, STATUS } from "./answers.ts";
import { type Action, type Planned, received } from "./credentials.ts";
import { characters, type Hasher, hexadecimal, hmac, same } from "./sha256.ts";

const KEY = "hook/secret";
const SECRET = /^[!-~]{16,256}$/u;
const SIGNATURE = "x-hub-signature-256";
const SIGNED = /^sha256=[\da-f]{64}$/u;
const LARGEST = 1_048_576;
const TOGETHER = 16_777_216;
const OVERHEAD = 1024;
const PIECE = 4096;

const setting: Action = async (invocation) => {
  const secret = await received(invocation);
  if (!SECRET.test(secret)) {
    invocation.err(
      "tx web: standard input has to hold the secret, 16 to 256 characters of printable ASCII without a space\n",
    );
    return 1;
  }
  await tx.storage.write(KEY, secret);
  return 0;
};

const removing: Action = async ({ err }) => {
  if (!(await tx.storage.list(KEY)).includes(KEY)) {
    err("tx web: no secret is set\n");
    return 1;
  }
  await tx.storage.remove(KEY);
  return 0;
};

const planned = ([action, ...rest]: readonly string[]): Planned => {
  if (action !== "set" && action !== "remove") {
    return { problem: "hook takes set or remove" };
  }
  if (rest.length > 0) {
    return { problem: `hook ${action} takes no argument` };
  }
  if (action === "set") {
    return setting;
  }
  return removing;
};

const stored = async (err: Invocation["err"]): Promise<string | undefined> => {
  const secret = await tx.storage.read(KEY).catch(() => null);
  if (typeof secret === "string" && SECRET.test(secret)) {
    return secret;
  }
  if (secret !== undefined) {
    err(`tx web: the stored value ${KEY} is not a secret; set or remove it again\n`);
  }
  return undefined;
};

const hashed = async (mac: Hasher, bytes: Uint8Array, before: number): Promise<void> => {
  const held = before % PIECE;
  const piece = bytes.subarray(0, PIECE - held);
  mac.add(piece);
  if (held + piece.length === PIECE) {
    await tx.sleep(0);
  }
  if (piece.length < bytes.length) {
    await hashed(mac, bytes.subarray(piece.length), before + piece.length);
  }
};

const signing = async (
  secret: Promise<string | undefined>,
  signature: string,
): Promise<Hasher | undefined> => {
  const known = await secret;
  if (known === undefined || !SIGNED.test(signature)) {
    return undefined;
  }
  return hmac(characters(known));
};

const lengthy = (): Answer =>
  plain(STATUS.large, `the body of a request is at most ${LARGEST} bytes`);

let waiting = 0;

const refusal = async (
  body: Incoming["body"],
  signed: Promise<Hasher | undefined>,
): Promise<Answer | undefined> => {
  let [size, over] = [0, false];
  let hashing = Promise.resolve();
  const hash = async (bytes: Uint8Array, before: number): Promise<void> => {
    const mac = await signed;
    if (mac !== undefined && !over) {
      await hashed(mac, bytes, before);
    }
    waiting -= bytes.length + OVERHEAD;
  };
  try {
    for await (const { bytes } of body) {
      const before = size;
      size += bytes.length;
      if (size > LARGEST) {
        return lengthy();
      }
      if (waiting + bytes.length + OVERHEAD > TOGETHER) {
        return plain(STATUS.broken, "too many pushes are being checked at once; send it again");
      }
      waiting += bytes.length + OVERHEAD;
      hashing = hashing.then(() => hash(bytes, before));
    }
    await hashing;
    return undefined;
  } catch {
    return plain(STATUS.malformed, "the body of the request did not arrive whole");
  } finally {
    over = true;
    await hashing;
  }
};

const updated = async (marketplace: string): Promise<Answer> => {
  try {
    return json(STATUS.served, await tx.marketplaces.update(marketplace));
  } catch (error) {
    const found = (await tx.marketplaces.list()).find(({ name }) => name === marketplace);
    if (found === undefined) {
      return plain(STATUS.missing, "no marketplace of this name is installed");
    }
    if (found.live) {
      return plain(STATUS.live, "the marketplace is a live one, which has nothing to update");
    }
    return plain(STATUS.unreached, reason(error));
  }
};

const hook = async (
  { headers, body }: Incoming,
  marketplace: string,
  err: Invocation["err"],
): Promise<Answer> => {
  const { authorization = "", [SIGNATURE]: signature = "" } = headers;
  if (Number(headers["content-length"]) > LARGEST) {
    return lengthy();
  }
  const kept = stored(err);
  const signed = signing(kept, signature);
  const refused = await refusal(body, signed);
  if (refused !== undefined) {
    return refused;
  }
  const [secret, mac] = await Promise.all([kept, signed]);
  const proven =
    secret !== undefined &&
    (same(`Bearer ${secret}`, authorization) ||
      (mac !== undefined && same(`sha256=${hexadecimal(mac.end())}`, signature)));
  if (!proven) {
    return plain(STATUS.withheld, "the request does not prove that it knows the secret");
  }
  return updated(marketplace);
};

export { hook, planned };
