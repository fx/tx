const LARGEST = 65_536;
const LONGEST_REST = 3;
const MARK = 0xc0;
const CONTINUES = 0x80;

const BEFORE = Uint8Array.of(0);

const decoder = (options?: TextDecoderOptions): TextDecoder => {
  const started = new TextDecoder("utf-8", options);
  started.decode(BEFORE, { stream: true });
  return started;
};

const unfinished = (bytes: Uint8Array): boolean => {
  try {
    return decoder({ fatal: true }).decode(bytes, { stream: true }) === "";
  } catch {
    return false;
  }
};

const complete = (bytes: Uint8Array): number => {
  for (let rest = Math.min(LONGEST_REST, bytes.length); rest > 0; rest -= 1) {
    if (unfinished(bytes.subarray(-rest))) {
      return bytes.length - rest;
    }
  }
  return bytes.length;
};

const continuing = (byte = 0): boolean => byte >= CONTINUES && byte < MARK;

const cut = (bytes: Uint8Array, from: number, end: number): number => {
  let at = from + LARGEST;
  if (at >= end) {
    return end;
  }
  const least = at - LONGEST_REST;
  while (at > least && continuing(bytes[at])) {
    at -= 1;
  }
  return at;
};

const piece = (bytes: Uint8Array): FetchChunk =>
  Object.freeze({ bytes, text: decoder().decode(bytes) });

export const splitter = (): ((read: Uint8Array | undefined) => readonly FetchChunk[]) => {
  let rest = new Uint8Array(0);
  return (read) => {
    let bytes = rest;
    let end = rest.length;
    if (read !== undefined) {
      bytes = new Uint8Array(rest.length + read.length);
      bytes.set(rest);
      bytes.set(read, rest.length);
      end = complete(bytes);
    }
    rest = bytes.slice(end);
    const pieces: FetchChunk[] = [];
    let from = 0;
    while (from < end) {
      const to = cut(bytes, from, end);
      pieces.push(piece(bytes.slice(from, to)));
      from = to;
    }
    return pieces;
  };
};
