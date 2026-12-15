const count = (_call: Call, text: string): number =>
  text.split(" ").filter((word) => word.length > 0).length;

const greet = (call: Call): string =>
  `words answers ${call.caller.plugin} of marketplace ${call.caller.marketplace}`;

const forgotten = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

interface Memory {
  readonly kept: string;
  readonly stops: number;
}

const remembered = (kept: unknown, stops: unknown): Memory => {
  const memory = { kept: "", stops: 0 };
  if (typeof kept === "string") {
    memory.kept = kept;
  }
  if (typeof stops === "number") {
    memory.stops = stops;
  }
  return memory;
};

const memory: Promise<Memory | string> = Promise.all([
  tx.storage.read("kept"),
  tx.storage.read("stops"),
]).then(([kept, stops]) => remembered(kept, stops), forgotten);

const keep = async (_call: Call, text: string): Promise<void> => {
  await tx.storage.write("kept", text);
};

const recall = async (): Promise<string> => {
  const known = await memory;
  if (typeof known === "string") {
    return `words remembers nothing: ${known}`;
  }
  if (known.stops === 0) {
    return "words has not been stopped yet";
  }
  return `words was stopped ${known.stops} times and kept "${known.kept}"`;
};

tx.provide({ count, greet, keep, recall });

tx.stopping(async () => {
  const known = await memory;
  if (typeof known !== "string") {
    await tx.storage.write("stops", known.stops + 1);
  }
});
