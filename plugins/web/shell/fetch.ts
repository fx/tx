import { located } from "./address.ts";
import { isOrigin } from "./origin.ts";
import { page } from "./page.ts";
import { demand, refused } from "./refusal.ts";
import { flowing } from "./stream.ts";
import { LARGEST, LONGEST, REQUEST, RESPONSE, written } from "./wire.ts";

type Texts = Readonly<Record<string, string>>;
type Body = Uint8Array<ArrayBuffer>;

interface Asked {
  readonly url: string;
  readonly method: string | undefined;
  readonly headers: Texts;
  readonly body: string | Uint8Array | undefined;
  readonly stream: boolean | undefined;
  readonly origins: readonly string[] | undefined;
}

interface Told {
  readonly status: number;
  readonly headers: Texts;
}

const expected = (what: string): TypeError => new TypeError(`tx.fetch expects ${what}`);

const texts = (value: unknown): Texts | undefined => {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return undefined;
  }
  const fields = Object.entries(value);
  if (fields.every((field): field is [string, string] => typeof field[1] === "string")) {
    return Object.fromEntries(fields);
  }
  return undefined;
};

const narrowed = (given: unknown): readonly string[] | undefined => {
  if (given === undefined) {
    return undefined;
  }
  if (!Array.isArray(given)) {
    throw expected("request.origins to be an array of origins");
  }
  return Array.from(given, (origin: unknown, index) => {
    if (!(typeof origin === "string" && isOrigin(origin))) {
      throw expected(
        `request.origins[${index}] to be an http or https origin with nothing after the host and port`,
      );
    }
    return origin;
  });
};

const checked = (request: unknown): Asked => {
  if (typeof request !== "object" || request === null) {
    throw expected("a request object");
  }
  const {
    url,
    method,
    headers: given = {},
    body,
    stream,
    origins,
  } = request as Readonly<Record<string, unknown>>;
  const headers = texts(given);
  if (typeof url !== "string") {
    throw expected("request.url to be a string");
  }
  if (method !== undefined && typeof method !== "string") {
    throw expected("request.method to be a string");
  }
  if (headers === undefined) {
    throw expected("request.headers to be an object of strings");
  }
  if (stream !== undefined && typeof stream !== "boolean") {
    throw expected("request.stream to be a boolean");
  }
  const within = narrowed(origins);
  if (body !== undefined && typeof body !== "string" && !(body instanceof Uint8Array)) {
    throw expected("request.body to be a string or a Uint8Array");
  }
  return { url, method, headers, body, stream, origins: within };
};

const addressed = (text: string): string => {
  const address = located(text);
  if (
    address === undefined ||
    !["http:", "https:"].includes(address.protocol) ||
    `${address.username}${address.password}` !== ""
  ) {
    throw refused(
      "fetch",
      `${JSON.stringify(text)} is not an absolute http or https URL without credentials`,
    );
  }
  return address.href;
};

const described = ({ url, method, headers, origins }: Asked): string => {
  const text = written({ url: addressed(url), method, headers, origins });
  if (text.length > LONGEST) {
    throw refused("fetch", `the address and headers of a request are at most ${LONGEST} bytes`);
  }
  return text;
};

const carried = (body: Asked["body"] = ""): Body => {
  let bytes = body;
  if (typeof bytes === "string") {
    bytes = new TextEncoder().encode(bytes);
  }
  if (bytes.length > LARGEST) {
    throw refused("fetch", `the body of a request is at most ${LARGEST} bytes`);
  }
  return new Uint8Array(bytes);
};

const failed = (what: string, cause: unknown): Error =>
  new Error(`tx.fetch failed: ${what}: ${cause}`, { cause });

const posted = async (asked: string, body: Body, signal: AbortSignal): Promise<Response> => {
  try {
    return await fetch(`/-/fetch/${page.plugin}`, {
      method: "POST",
      headers: { [REQUEST]: asked },
      body,
      signal,
    });
  } catch (error) {
    throw failed("tx web did not answer", error);
  }
};

const unsent = async (answer: Response): Promise<Error> => {
  const text = await answer.text().catch(() => "");
  const reason = text.trim() || `tx web answered with status ${answer.status}`;
  if (reason.startsWith("tx.fetch ")) {
    return new Error(reason);
  }
  return new Error(`tx.fetch failed: ${reason}`);
};

const whole = async (answer: Response, unread: (cause: unknown) => Error): Promise<Uint8Array> => {
  try {
    return new Uint8Array(await answer.arrayBuffer());
  } catch (error) {
    throw unread(error);
  }
};

const sent = async (request: unknown): Promise<FetchResponse | FetchStream> => {
  const asked = checked(request);
  demand("fetch");
  const [description, body, connection] = [
    described(asked),
    carried(asked.body),
    new AbortController(),
  ];
  const answer = await posted(description, body, connection.signal);
  const told = answer.headers.get(RESPONSE);
  if (told === null) {
    throw await unsent(answer);
  }
  const { status, headers } = JSON.parse(told) as Told;
  Object.freeze(headers);
  const unread = (cause: unknown): Error =>
    failed(`the response to ${asked.url} could not be read`, cause);
  if (asked.stream === true) {
    const bytes = answer.body ?? new Blob().stream();
    const flow = flowing({ bytes, drop: () => connection.abort(), unread });
    return Object.freeze({ status, headers, ...flow });
  }
  const bytes = await whole(answer, unread);
  return Object.freeze({ status, headers, bytes, text: new TextDecoder().decode(bytes) });
};

export const fetching = sent as Fetch;
