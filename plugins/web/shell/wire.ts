interface Face {
  readonly module: string;
  readonly styles: readonly string[];
}

interface Entry extends PluginInfo {
  readonly home: boolean;
  readonly face?: Face;
}

const REQUEST = "tx-request";
const RESPONSE = "tx-response";
const LONGEST = 32_768;
const LARGEST = 8_388_608;
const BEYOND = /[\u007f-\u{10ffff}]/gu;
const HEX = 16;
const DIGITS = 4;

const escaped = (character: string): string =>
  character
    .split("")
    .map((unit) => `\\u${unit.charCodeAt(0).toString(HEX).padStart(DIGITS, "0")}`)
    .join("");

const written = (value: unknown): string => JSON.stringify(value).replace(BEYOND, escaped);

export type { Entry, Face };
export { escaped, LARGEST, LONGEST, REQUEST, RESPONSE, written };
