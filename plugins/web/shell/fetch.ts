import { located } from "./address.ts";
import { indexed } from "./indexed.ts";
import { free, hold } from "./life.ts";
import { isOrigin } from "./origin.ts";
import { page } from "./page.ts";
import { demand, refused } from "./refusal.ts";
import { flowing } from "./stream.ts";
import { LARGEST, LONGEST, REQUEST, RESPONSE, written } from "./wire.ts";

const TYPED = Reflect.getPrototypeOf(Uint8Array.prototype) as object;
const FAILED = "the face failed";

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
  const fields: [string, string][] = [];
  for (const name of Object.keys(value)) {
    const field: unknown = Reflect.get(value, name);
    if (typeof field !== "string") {
      return undefined;
    }
    fields.push([name, field]);
  }
  return Object.fromEntries(fields);
};

const narrowed = (given: unknown): readonly string[] | undefined => {
  if (given === undefined) {
    return undefined;
  }
  const unlisted = expected("request.origins to be an array of origins");
  if (!Array.isArray(given)) {
    throw unlisted;
  }
  const { length } = given;
  if (!Number.isInteger(length) || length < 0) {
    throw unlisted;
  }
  return indexed<unknown, string>(given, length, (origin, index) => {
    if (typeof origin === "string" && isOrigin(origin)) {
      return origin;
    }
    throw expected(
      `request.origins[${index}] to be an http or https origin with nothing after the host and port`,
    );
  });
};

const own = (value: unknown, name: PropertyKey): unknown =>
  Reflect.getOwnPropertyDescriptor(TYPED, name)?.get?.call(value);

const isBytes = (value: unknown): value is Uint8Array =>
  own(value, Symbol.toStringTag) === "Uint8Array";

const checked = (request: unknown): Asked => {
  if (typeof request !== "object" || request === null) {
    throw expected("a request object");
  }
  const read = (name: string): unknown => Reflect.get(request, name);
  const [url, method, given = {}] = [read("url"), read("method"), read("headers")];
  const headers = texts(given);
  const [body, stream, origins] = [read("body"), read("stream"), read("origins")];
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
  if (body !== undefined && typeof body !== "string" && !isBytes(body)) {
    throw expected("request.body to be a string or a Uint8Array");
  }
  return { url, method, headers, body, stream, origins: within };
};

const formed = ({ url, method = "", headers, body }: Asked): void => {
  const sent = [url, method, body, ...Object.entries(headers).flat()];
  if (!sent.every((text) => typeof text !== "string" || text.isWellFormed())) {
    throw new Error("the plugin's request is malformed");
  }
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

const encoded = (body: Asked["body"] = ""): Body => {
  if (typeof body === "string") {
    return new TextEncoder().encode(body);
  }
  if (own(body, "length") === 0) {
    return new Uint8Array(0);
  }
  return new Uint8Array(body);
};

const carried = (body: Asked["body"]): Body => {
  const bytes = encoded(body);
  if (bytes.length > LARGEST) {
    throw refused("fetch", `the body of a request is at most ${LARGEST} bytes`);
  }
  return bytes;
};

const failed = (what: string, cause: unknown): Error =>
  new Error(`tx.fetch failed: ${what}: ${cause}`, { cause });

const lost = (signal: AbortSignal, what: string, cause: unknown): Error => {
  if (signal.aborted) {
    return failed("the request was closed", signal.reason);
  }
  return failed(what, cause);
};

const posted = async (asked: string, body: Body, signal: AbortSignal): Promise<Response> => {
  try {
    return await fetch(`/-/fetch/${page.plugin}`, {
      method: "POST",
      headers: { [REQUEST]: asked },
      body,
      signal,
    });
  } catch (error) {
    throw lost(signal, "tx web did not answer", error);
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

const unreadable =
  (signal: AbortSignal, url: string) =>
  (cause: unknown): Error =>
    lost(signal, `the response to ${url} could not be read`, cause);

const closing = (connection: AbortController, reason?: string) => (): void =>
  connection.abort(reason);

const answered = async (
  asked: Asked,
  description: string,
  body: Body,
  connection: AbortController,
): Promise<FetchResponse | FetchStream> => {
  const { signal } = connection;
  const answer = await posted(description, body, signal);
  const told = answer.headers.get(RESPONSE);
  if (told === null) {
    throw await unsent(answer);
  }
  const { status, headers } = JSON.parse(told) as Told;
  Object.freeze(headers);
  const unread = unreadable(signal, asked.url);
  if (asked.stream === true) {
    const bytes = answer.body ?? new Blob().stream();
    const flow = flowing({ bytes, drop: closing(connection), unread });
    return Object.freeze({ status, headers, ...flow });
  }
  const bytes = await whole(answer, unread);
  return Object.freeze({ status, headers, bytes, text: new TextDecoder().decode(bytes) });
};

const sent = async (request: unknown): Promise<FetchResponse | FetchStream> => {
  const asked = checked(request);
  formed(asked);
  demand("fetch");
  const connection = new AbortController();
  const stop = closing(connection, FAILED);
  const description = described(asked);
  const body = carried(asked.body);
  hold(stop);
  try {
    return await answered(asked, description, body, connection);
  } finally {
    free(stop);
  }
};

export const fetching = sent as Fetch;
