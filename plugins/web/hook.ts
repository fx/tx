import { json, plain, reason, STATUS } from "./answers.ts";
import { type Action, type Planned, received } from "./credentials.ts";
import { characters, type Hasher, hexadecimal, hmac, same } from "./sha256.ts";

const KEY = "hook/secret";
const SECRET = /^[!-~]{16,256}$/u;
const SIGNATURE = "x-hub-signature-256";
const SIGNED = /^sha256=[\da-f]{64}$/u;
const LARGEST = 1_048_576;
const TOGETHER = 16_777_216;
const PIECE = 512;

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
  const pieces: Uint8Array[] = [];
  let piece = new Uint8Array(PIECE);
  let mac: Hasher | undefined;
  let [size, known, over, ended] = [0, false, false, false];
  let finish = (): void => undefined;
  const finished = new Promise<void>((resolve) => {
    finish = resolve;
  });
  signed.then((hasher) => {
    mac = hasher;
    known = true;
  });
  const turn = async (): Promise<void> => {
    await tx.sleep(0);
    if (!known) {
      return turn();
    }
    const bytes = pieces.shift() ?? new Uint8Array();
    if (!over) {
      mac?.add(bytes);
    }
    waiting -= bytes.length;
    if (ended && pieces.length === 0) {
      finish();
    }
  };
  const queue = (bytes: Uint8Array): void => {
    pieces.push(bytes);
    turn();
  };
  const take = (bytes: Uint8Array): void => {
    waiting += bytes.length;
    let at = 0;
    while (at < bytes.length) {
      const held = size % PIECE;
      const part = bytes.subarray(at, at + PIECE - held);
      piece.set(part, held);
      at += part.length;
      size += part.length;
      if (size % PIECE === 0) {
        queue(piece);
        piece = new Uint8Array(PIECE);
      }
    }
  };
  const read = async (): Promise<Answer | undefined> => {
    for await (const { bytes } of body) {
      if (size + bytes.length > LARGEST) {
        return lengthy();
      }
      if (waiting + bytes.length > TOGETHER) {
        return plain(STATUS.broken, "too many pushes are being checked at once; send it again");
      }
      take(bytes);
    }
    return undefined;
  };
  const refused = await read().catch(() =>
    plain(STATUS.malformed, "the body of the request did not arrive whole"),
  );
  [over, ended] = [refused !== undefined, true];
  queue(piece.subarray(0, size % PIECE));
  await finished;
  return refused;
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
