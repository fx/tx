interface Turns {
  readonly first: number;
  readonly second: number;
  readonly third: number;
}

interface Hasher {
  readonly add: (bytes: Uint8Array) => void;
  readonly end: () => Uint8Array;
}

const WORD_BITS = 32;
const WORD = 4;
const BLOCK = 64;
const FIRST = 16;
const LENGTH = 8;
const DIGEST = 32;
const HEX = 16;
const END = 0x80;
const BYTE = 8;
const TRIPLE = 3;
const QUADRUPLE = 4;
const SEXTET = 6;
const LOW = 0x3f;
const INNER = 0x36;
const OUTER = 0x5c;

const LETTERS = 26;

const letters = (first: string): string =>
  String.fromCharCode(
    ...Array.from({ length: LETTERS }, (_, index) => first.charCodeAt(0) + index),
  );

const ALPHABET = `${letters("A")}${letters("a")}0123456789+/`;

const SMALL_ZERO: Turns = { first: 7, second: 18, third: 3 };
const SMALL_ONE: Turns = { first: 17, second: 19, third: 10 };
const BIG_ZERO: Turns = { first: 2, second: 13, third: 22 };
const BIG_ONE: Turns = { first: 6, second: 11, third: 25 };
const BACK = { zero: 15, middle: 7, one: 2 };

const words = (hex: string): readonly number[] =>
  hex.split(" ").map((word) => Number.parseInt(word, HEX));

const START = words("6a09e667 bb67ae85 3c6ef372 a54ff53a 510e527f 9b05688c 1f83d9ab 5be0cd19");

const ROUNDS = words(
  "428a2f98 71374491 b5c0fbcf e9b5dba5 3956c25b 59f111f1 923f82a4 ab1c5ed5 d807aa98 12835b01 243185be 550c7dc3 72be5d74 80deb1fe 9bdc06a7 c19bf174 e49b69c1 efbe4786 0fc19dc6 240ca1cc 2de92c6f 4a7484aa 5cb0a9dc 76f988da 983e5152 a831c66d b00327c8 bf597fc7 c6e00bf3 d5a79147 06ca6351 14292967 27b70a85 2e1b2138 4d2c6dfc 53380d13 650a7354 766a0abb 81c2c92e 92722c85 a2bfe8a1 a81a664b c24b8b70 c76c51a3 d192e819 d6990624 f40e3585 106aa070 19a4c116 1e376c08 2748774c 34b0bcb5 391c0cb3 4ed8aa4a 5b9cca4f 682e6ff3 748f82ee 78a5636f 84c87814 8cc70208 90befffa a4506ceb bef9a3f7 c67178f2",
);

const turned = (word: number, by: number): number => (word >>> by) | (word << (WORD_BITS - by));

const small = (word: number, { first, second, third }: Turns): number =>
  turned(word, first) ^ turned(word, second) ^ (word >>> third);

const big = (word: number, { first, second, third }: Turns): number =>
  turned(word, first) ^ turned(word, second) ^ turned(word, third);

const padding = (size: number): Uint8Array => {
  const zeros = BLOCK - ((size + LENGTH) % BLOCK);
  const bytes = new Uint8Array(zeros + LENGTH);
  bytes[0] = END;
  new DataView(bytes.buffer).setBigUint64(zeros, BigInt(size * BYTE));
  return bytes;
};

const scheduled = (block: DataView): Uint32Array => {
  const schedule = new Uint32Array(ROUNDS.length);
  const before = (index: number, back: number): number => schedule[index - back] ?? 0;
  for (const index of schedule.keys()) {
    if (index < FIRST) {
      schedule[index] = block.getUint32(index * WORD);
    } else {
      schedule[index] =
        before(index, FIRST) +
        small(before(index, BACK.zero), SMALL_ZERO) +
        before(index, BACK.middle) +
        small(before(index, BACK.one), SMALL_ONE);
    }
  }
  return schedule;
};

const compressed = (
  state: Uint32Array<ArrayBuffer>,
  schedule: Uint32Array,
): Uint32Array<ArrayBuffer> => {
  let [a = 0, b = 0, c = 0, d = 0, e = 0, f = 0, g = 0, h = 0] = state;
  for (const [index, word] of schedule.entries()) {
    const first = h + big(e, BIG_ONE) + ((e & f) ^ (~e & g)) + (ROUNDS[index] ?? 0) + word;
    const second = big(a, BIG_ZERO) + ((a & b) ^ (a & c) ^ (b & c));
    [a, b, c, d, e, f, g, h] = [(first + second) | 0, a, b, c, (d + first) | 0, e, f, g];
  }
  const added = [a, b, c, d, e, f, g, h];
  return state.map((word, index) => word + (added[index] ?? 0));
};

const hashing = (): Hasher => {
  const block = new Uint8Array(BLOCK);
  const view = new DataView(block.buffer);
  let state = Uint32Array.from(START);
  let size = 0;
  const add = (bytes: Uint8Array): void => {
    let at = 0;
    while (at < bytes.length) {
      const held = size % BLOCK;
      const piece = bytes.subarray(at, at + BLOCK - held);
      block.set(piece, held);
      at += piece.length;
      size += piece.length;
      if (size % BLOCK === 0) {
        state = compressed(state, scheduled(view));
      }
    }
  };
  const end = (): Uint8Array => {
    add(padding(size));
    const result = new DataView(new ArrayBuffer(DIGEST));
    for (const [index, word] of state.entries()) {
      result.setUint32(index * WORD, word);
    }
    return new Uint8Array(result.buffer);
  };
  return { add, end };
};

const digest = (bytes: Uint8Array): Uint8Array => {
  const hasher = hashing();
  hasher.add(bytes);
  return hasher.end();
};

const shortened = (key: Uint8Array): Uint8Array => {
  if (key.length > BLOCK) {
    return digest(key);
  }
  return key;
};

const hmac = (key: Uint8Array): Hasher => {
  const block = new Uint8Array(BLOCK);
  block.set(shortened(key));
  const inner = hashing();
  inner.add(block.map((byte) => byte ^ INNER));
  const end = (): Uint8Array => {
    const outer = hashing();
    outer.add(block.map((byte) => byte ^ OUTER));
    outer.add(inner.end());
    return outer.end();
  };
  return { add: inner.add, end };
};

const same = (expected: string, given: string): boolean => {
  let different = expected.length ^ given.length;
  for (let index = 0; index < expected.length; index += 1) {
    different |= expected.charCodeAt(index) ^ given.charCodeAt(index);
  }
  return different === 0;
};

const characters = (text: string): Uint8Array =>
  Uint8Array.from(text, (character) => character.charCodeAt(0));

const base64 = (bytes: Uint8Array): string => {
  const sextets = Array.from(
    { length: Math.ceil(bytes.length / TRIPLE) * QUADRUPLE },
    (_, index) => {
      const bit = index * SEXTET;
      const at = Math.floor(bit / BYTE);
      const pair = ((bytes[at] ?? 0) << BYTE) | (bytes[at + 1] ?? 0);
      return ALPHABET[(pair >>> (HEX - SEXTET - (bit % BYTE))) & LOW];
    },
  );
  const missing = (TRIPLE - (bytes.length % TRIPLE)) % TRIPLE;
  return sextets.join("").slice(0, sextets.length - missing) + "=".repeat(missing);
};

const hexadecimal = (bytes: Uint8Array): string =>
  Array.from(bytes, (byte) => byte.toString(HEX).padStart(2, "0")).join("");

export type { Hasher };
export { base64, characters, digest, hexadecimal, hmac, same };
