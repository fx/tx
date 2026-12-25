const ORIGIN =
  /^https?:\/\/(?<host>[A-Za-z\d](?:[A-Za-z\d.-]*[A-Za-z\d])?|\[[\dA-Fa-f:.]+\])(?::(?<port>\d{1,5}))?$/u;
const ADDRESS =
  /^(?<scheme>[Hh][Tt][Tt][Pp][Ss]?):\/\/(?<host>[!"$&-.\d;=A-Z_`a-z{}~]+|\[[\dA-Fa-f:.]+\])(?::(?<port>\d*))?(?<rest>(?:[/?#\\].*)?)$/su;
const MAPPED = /^\[::ffff:[\da-f]+:[\da-f]+\]$/u;
const NUMERIC = /(?:^|\.)(?:\d+|0x[\da-f]*)\.?$/u;
const DOT = /\.$/u;
const HEXADECIMAL = /^0x[\da-f]*$/u;
const OCTAL = /^0[0-7]+$/u;
const DECIMAL = /^(?:0|[1-9]\d*)$/u;
const GROUP = /^[\da-f]{1,4}$/u;
const QUAD = /(?<=:)(?:(?:0|[1-9]\d{0,2})\.){3}(?:0|[1-9]\d{0,2})$/u;
const ZEROS = /(?<=:)(?:0:){2,}/gu;
const HTTP = 80;
const HTTPS = 443;
const PORTS = new Map([
  ["http", HTTP],
  ["https", HTTPS],
]);
const HIGHEST_PORT = 65_535;
const HEX = 16;
const OCTAL_BASE = 8;
const GROUPS = 8;
const BYTES = 4;
const BYTE = 256;
const PAIR = 65_536;

interface Address {
  readonly origin: string;
  readonly url: string;
  readonly rest: string;
}

const number = (part: string): number => {
  if (HEXADECIMAL.test(part)) {
    return Number.parseInt(`0${part.slice(2)}`, HEX);
  }
  if (OCTAL.test(part)) {
    return Number.parseInt(part, OCTAL_BASE);
  }
  if (DECIMAL.test(part)) {
    return Number(part);
  }
  return Number.NaN;
};

const whole = (host: string): number | undefined => {
  const numbers = host.replace(DOT, "").split(".").map(number);
  const last = numbers.pop() ?? Number.NaN;
  if (
    numbers.length < BYTES &&
    last < BYTE ** (BYTES - numbers.length) &&
    numbers.every((byte) => byte < BYTE)
  ) {
    return numbers.reduce((sum, byte, at) => sum + byte * BYTE ** (BYTES - 1 - at), last);
  }
  return undefined;
};

const fourth = (host: string): string | undefined => {
  const found = whole(host);
  if (found === undefined) {
    return undefined;
  }
  return Array.from(
    { length: BYTES },
    (_, at) => Math.floor(found / BYTE ** (BYTES - 1 - at)) % BYTE,
  ).join(".");
};

const paired = (quad: string): string => {
  const found = whole(quad);
  if (found === undefined) {
    return quad;
  }
  return `${Math.floor(found / PAIR).toString(HEX)}:${(found % PAIR).toString(HEX)}`;
};

const listed = (text: string): readonly string[] => {
  if (text === "") {
    return [];
  }
  return text.split(":");
};

const filled = (text: string): readonly string[] => {
  const [start = "", end, ...more] = text.split("::");
  if (end === undefined) {
    return listed(start);
  }
  const [before, after] = [listed(start), listed(end)];
  const missing = GROUPS - before.length - after.length;
  if (missing < 1 || more.length > 0) {
    return [];
  }
  return [...before, ...Array.from({ length: missing }, () => "0"), ...after];
};

const sixth = (text: string): string | undefined => {
  const groups = filled(text.replace(QUAD, paired));
  if (groups.length !== GROUPS || !groups.every((group) => GROUP.test(group))) {
    return undefined;
  }
  const written = groups.map((group) => Number.parseInt(group, HEX).toString(HEX)).join(":");
  const [longest] = [...`:${written}:`.matchAll(ZEROS)].toSorted(
    ([one], [other]) => other.length - one.length,
  );
  if (longest === undefined) {
    return written;
  }
  const { 0: zeros, index } = longest;
  const before = written.slice(0, Math.max(index - 2, 0));
  return `${before}::${written.slice(index + zeros.length - 1)}`;
};

const named = (host: string): string | undefined => {
  if (host.startsWith("[")) {
    const address = sixth(host.slice(1, -1));
    return address && `[${address}]`;
  }
  if (NUMERIC.test(host)) {
    return fourth(host);
  }
  return host;
};

const located = (address: string): Address | undefined => {
  const { scheme = "", host = "", port = "", rest = "" } = ADDRESS.exec(address)?.groups ?? {};
  const [protocol, name] = [scheme.toLowerCase(), named(host.toLowerCase())];
  const usual = PORTS.get(protocol);
  const chosen = Number(port || usual);
  if (!(name && chosen <= HIGHEST_PORT)) {
    return undefined;
  }
  let origin = `${protocol}://${name}`;
  if (chosen !== usual) {
    origin += `:${chosen}`;
  }
  return { origin, url: `${origin}${rest}`, rest };
};

const isOrigin = (text: string): boolean => {
  const { port = "1" } = ORIGIN.exec(text)?.groups ?? { port: "0" };
  return Number(port) > 0 && Number(port) <= HIGHEST_PORT;
};

const canonical = (text: string): string | undefined => {
  const { origin = "", rest } = located(text) ?? {};
  if (rest === "" && isOrigin(origin)) {
    return origin;
  }
  return undefined;
};

const declared = (text: string): string | undefined => {
  const { host: written = "" } = ORIGIN.exec(text)?.groups ?? {};
  const host = written.toLowerCase();
  const name = named(host);
  if (name !== undefined && !MAPPED.test(name) && (host === name || host.startsWith("["))) {
    return canonical(text);
  }
  return undefined;
};

export { canonical, declared, isOrigin, located };
