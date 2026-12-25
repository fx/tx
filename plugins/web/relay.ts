import { plain, reason, STATUS } from "./answers.ts";
import { type Credential, credential } from "./credentials.ts";
import { type Installed, member, state } from "./installed.ts";
import { canonical, declared, located } from "./origin.ts";
import { isOrigin } from "./shell/origin.ts";
import { LARGEST, LONGEST, REQUEST, RESPONSE, written } from "./shell/wire.ts";

const TOGETHER = 67_108_864;
const DROPPED = new Set(["authorization", "cookie", "proxy-authorization"]);
const UNDECLARED = "the plugin has not declared the fetch capability, or it was not approved";
const BEYOND_ONE = /[\u0080-\u{10ffff}]/gu;
const BEYOND_TWO = /[\u0800-\u{10ffff}]/gu;

type Reach = true | readonly string[];
type Headers = Readonly<Record<string, string>>;

interface Asked {
  readonly url: string;
  readonly method: string | undefined;
  readonly headers: Headers;
  readonly origins: readonly string[] | undefined;
}

interface Target {
  readonly url: string;
  readonly origin: string;
  readonly origins: readonly string[] | undefined;
}

class Refusal extends Error {
  readonly status: number;

  constructor(status: number, message: string, options?: ErrorOptions) {
    super(message, options);
    this.status = status;
  }
}

const refused = (why: string): Refusal =>
  new Refusal(STATUS.withheld, `tx.fetch is refused: ${why}`);

const known = <Item>(item: Item | undefined): item is Item => item !== undefined;

const isText = (value: unknown): value is string => typeof value === "string";

const isHeaders = (value: unknown): value is Headers =>
  typeof value === "object" &&
  value !== null &&
  !Array.isArray(value) &&
  Object.values(value).every(isText);

const encoded = (text: string): number =>
  text.length + (text.match(BEYOND_ONE)?.length ?? 0) + (text.match(BEYOND_TWO)?.length ?? 0);

const parsed = (text: string): unknown => {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
};

const narrowed = (origins: unknown): readonly string[] | undefined => {
  if (origins === undefined) {
    return undefined;
  }
  if (!Array.isArray(origins)) {
    throw new Refusal(
      STATUS.malformed,
      "tx.fetch expects request.origins to be an array of origins",
    );
  }
  return origins.flatMap((origin: unknown, index) => {
    if (!(isText(origin) && isOrigin(origin))) {
      throw new Refusal(
        STATUS.malformed,
        `tx.fetch expects request.origins[${index}] to be an http or https origin with nothing after the host and port`,
      );
    }
    return canonical(origin) ?? [];
  });
};

const asking = (text: string | undefined): Asked => {
  if (text === undefined) {
    throw new Refusal(STATUS.withheld, `a request without ${REQUEST} is not sent on`);
  }
  if (encoded(text) > LONGEST) {
    throw new Refusal(STATUS.lengthy, `${REQUEST} is over ${LONGEST} bytes`);
  }
  const value = parsed(text);
  const [url, method, headers = {}, origins] = ["url", "method", "headers", "origins"].map((name) =>
    member(value, name),
  );
  if (!(isText(url) && isHeaders(headers)) || (method !== undefined && !isText(method))) {
    throw new Refusal(STATUS.malformed, `${REQUEST} does not describe a request`);
  }
  return { url, method, headers, origins: narrowed(origins) };
};

const reachable = (installed: Installed, plugin: string): Reach => {
  const found = state(installed, plugin);
  if (found.status !== STATUS.served) {
    throw new Refusal(found.status, found.lines.join("\n"));
  }
  const listed: string[] = [];
  for (const { fetch } of found.used) {
    if (fetch === true) {
      return true;
    }
    listed.push(...fetch);
  }
  if (listed.length === 0) {
    throw refused(UNDECLARED);
  }
  return listed.map(declared).filter(known);
};

const targeted = ({ url: address, origins: own }: Asked, reach: Reach): Target => {
  const place = located(address);
  if (place === undefined) {
    throw new Refusal(
      STATUS.malformed,
      "tx.fetch expects request.url to be an absolute http or https URL without credentials, its host written as a browser writes it",
    );
  }
  const { origin, url } = place;
  if (reach !== true && !reach.includes(origin)) {
    throw refused(`${origin} is not an origin the plugin declared`);
  }
  if (own !== undefined && !own.includes(origin)) {
    throw refused(`${origin} is not one of the origins given for this request`);
  }
  if (reach === true) {
    return { url, origin, origins: own };
  }
  return { url, origin, origins: reach.filter((one) => own?.includes(one) ?? true) };
};

const joined = (chunks: readonly Uint8Array[], size: number): Uint8Array => {
  const whole = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    whole.set(chunk, at);
    at += chunk.length;
  }
  return whole;
};

let held = 0;

const holding = async <Result>(
  body: Incoming["body"],
  use: (bytes: Uint8Array) => Promise<Result>,
): Promise<Result> => {
  const chunks: Uint8Array[] = [];
  let [size, share, full] = [0, 0, false];
  const release = (): void => {
    chunks.length = 0;
    held -= share;
    share = 0;
  };
  const read = async (): Promise<void> => {
    for await (const { bytes } of body) {
      size += bytes.length;
      if (size > LARGEST) {
        return;
      }
      full ||= held + bytes.length > TOGETHER;
      if (full) {
        release();
      } else {
        held += bytes.length;
        share += bytes.length;
        chunks.push(bytes);
      }
    }
  };
  try {
    await read().catch(() => {
      throw new Refusal(STATUS.malformed, "the body of the request did not arrive whole");
    });
    if (size > LARGEST) {
      throw new Refusal(STATUS.large, `the body of a request is at most ${LARGEST} bytes`);
    }
    if (full) {
      throw new Refusal(
        STATUS.broken,
        `the bodies of the requests in progress are over ${TOGETHER} bytes together; try again`,
      );
    }
    return await use(joined(chunks.splice(0), size));
  } finally {
    release();
  }
};

const carried = (headers: Headers, given: Credential | undefined): Headers => {
  const kept = Object.entries(headers).filter(
    ([name]) => !["host", given?.header].includes(name.toLowerCase()),
  );
  if (given !== undefined) {
    kept.push([given.header, given.value]);
  }
  return Object.fromEntries(kept);
};

const sent = async (
  { method, headers }: Asked,
  { url, origin, origins }: Target,
  body: Uint8Array,
): Promise<FetchStream> => {
  const given = await credential(origin);
  const within = (given && !DROPPED.has(given.header) && [given.origin]) || origins;
  try {
    return await tx.fetch({
      url,
      headers: carried(headers, given),
      stream: true,
      ...(method !== undefined && { method }),
      ...(body.length > 0 && { body }),
      ...(within !== undefined && { origins: within }),
    });
  } catch (error) {
    if (error instanceof TypeError) {
      throw new Refusal(STATUS.malformed, error.message, { cause: error });
    }
    throw new Refusal(STATUS.unreached, reason(error), { cause: error });
  }
};

const passed = ({ status, headers, body, close }: FetchStream): Answer => {
  const kept = Object.entries(headers).filter(([name]) => name !== "set-cookie");
  const answer = written({ status, headers: Object.fromEntries(kept) });
  if (answer.length > LONGEST) {
    close();
    throw new Refusal(STATUS.unreached, `the headers of the response are over ${LONGEST} bytes`);
  }
  return {
    status: STATUS.served,
    headers: { "content-type": "application/octet-stream", [RESPONSE]: answer },
    body,
  };
};

export const relay = async (
  { headers, body }: Incoming,
  plugin: string,
  installed: Installed,
): Promise<Answer> => {
  try {
    const asked = asking(headers[REQUEST]);
    const target = targeted(asked, reachable(installed, plugin));
    return passed(await holding(body, (bytes) => sent(asked, target, bytes)));
  } catch (error) {
    if (error instanceof Refusal) {
      return plain(error.status, error.message);
    }
    throw error;
  }
};
