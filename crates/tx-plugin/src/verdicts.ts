import { intrinsic } from "./intrinsic.ts";

const SURROGATE_LOW = 0xdc_00;
const SURROGATE_HIGH = 0xd8_00;
const SURROGATE_END = 0xe0_00;
const ONE_BYTE = 0x80;
const TWO_BYTES = 0x8_00;
const PAIR_LENGTH = 4;
const WIDE_LENGTH = 3;

const utf8 = (text: string): number => {
  let bytes = 0;
  for (let index = 0; index < text.length; index += 1) {
    const unit = text.charCodeAt(index);
    const next = text.charCodeAt(index + 1);
    if (unit < ONE_BYTE) {
      bytes += 1;
    } else if (unit < TWO_BYTES) {
      bytes += 2;
    } else if (
      unit >= SURROGATE_HIGH &&
      unit < SURROGATE_LOW &&
      next >= SURROGATE_LOW &&
      next < SURROGATE_END
    ) {
      bytes += PAIR_LENGTH;
      index += 1;
    } else {
      bytes += WIDE_LENGTH;
    }
  }
  return bytes;
};

const listed = (names: readonly string[], value: string): boolean => {
  let found = false;
  let index = 0;
  while (index < names.length) {
    found ||= names[index] === value;
    index += 1;
  }
  return found;
};

interface Parsed {
  readonly href: string;
  readonly protocol: string;
  readonly hostname: string;
  readonly username: string;
  readonly password: string;
}

type Parser = new (text: string, base?: string) => Parsed;

const parser = intrinsic.read(globalThis, "URL") as Parser | undefined;

const BASE = "http://tx.invalid/";
const SCHEMES: readonly string[] = ["http:", "https:", "mailto:"];
const FORBIDDEN_HOST = /[%<>^|]/u;

const parsed = (text: string, base?: string): Parsed | undefined => {
  let address: Parsed | undefined;
  if (parser !== undefined) {
    try {
      address = new parser(text, base);
    } catch {
      address = undefined;
    }
  }
  return address;
};

const addressed = (text: string, bound: number): string | undefined => {
  const address = parsed(text);
  if (address !== undefined && FORBIDDEN_HOST.test(address.hostname)) {
    return "it is not an address";
  }
  if (address === undefined) {
    if (parsed(text, BASE) === undefined) {
      return "it is not an address";
    }
    return "it is not an absolute address";
  }
  if (!listed(SCHEMES, address.protocol)) {
    const scheme = address.protocol.slice(0, -1);
    return `its scheme ${scheme} is not http, https or mailto`;
  }
  if (address.username !== "" || address.password !== "") {
    return "it carries a username or a password";
  }
  if (address.href.length > bound) {
    return `it is ${address.href.length} characters long, more than the ${bound} an address may have`;
  }
  return undefined;
};

const browsing = (verdicts: Verdicts, value: string, browsed: boolean): string | undefined => {
  if (verdicts.browse !== null) {
    return verdicts.browse;
  }
  const reason = addressed(value, verdicts.addressBound);
  if (reason !== undefined) {
    return `${verdicts.unopenable}${reason}`;
  }
  if (browsed) {
    return verdicts.again;
  }
  return undefined;
};

export interface Verdicts {
  readonly clipboard: string | null;
  readonly open: string | null;
  readonly browse: string | null;
  readonly browsed: boolean;
  readonly unopenable: string;
  readonly again: string;
  readonly addressBound: number;
  readonly names: readonly string[];
  readonly uses: readonly string[];
  readonly bound: number;
  readonly oversized: string;
}

export const judged = (
  verdicts: Verdicts,
  kind: string,
  json: string,
  browsed: boolean,
): string | undefined => {
  const value = intrinsic.parse(json) as string;
  if (kind === "browse") {
    return browsing(verdicts, value, browsed);
  }
  if (kind === "use") {
    if (listed(verdicts.uses, value)) {
      return;
    }
    return `tx.use is refused: the plugin's manifest does not declare that it uses ${intrinsic.stringify(value)}`;
  }
  if (kind === "clipboard") {
    if (verdicts.clipboard !== null) {
      return verdicts.clipboard;
    }
    if (utf8(value) > verdicts.bound) {
      return verdicts.oversized;
    }
    return;
  }
  if (verdicts.open !== null) {
    return verdicts.open;
  }
  if (!listed(verdicts.names, value)) {
    return `tx.plugins.open is refused: no plugin is named ${intrinsic.stringify(value)}`;
  }
  return undefined;
};
