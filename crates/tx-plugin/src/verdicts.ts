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

export interface Verdicts {
  readonly clipboard: string | null;
  readonly open: string | null;
  readonly names: readonly string[];
  readonly uses: readonly string[];
  readonly bound: number;
  readonly oversized: string;
}

export const judged = (verdicts: Verdicts, kind: string, json: string): string | undefined => {
  const value = intrinsic.parse(json) as string;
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
