type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Genuine = (value: unknown) => value is Uint8Array;

interface Wire {
  readonly asking: Asking;
  readonly notify: (kind: string, json: string) => void;
  readonly genuine: Genuine;
}

interface Sounds {
  readonly play: (request: AudioRequest) => Promise<Playback>;
  readonly played: (playback: number) => Playback;
}

const intrinsic = Object.freeze({
  read: Reflect.get,
  keys: Reflect.ownKeys,
  includes: Array.prototype.includes,
  apply: Reflect.apply,
  settle: Promise.prototype.then,
  freeze: Object.freeze,
  stringify: JSON.stringify,
  orphan: Object.setPrototypeOf,
  string: String,
  integer: Number.isInteger,
  promise: Promise,
  error: Error,
  typeError: TypeError,
});

const RATES = Object.freeze({ least: 1000, most: 384_000 });
const CHANNELS = Object.freeze({ least: 1, most: 8 });
const WAV = Object.freeze(["format", "data"]);
const PCM = Object.freeze(["format", "encoding", "rate", "channels", "data"]);
const OVER = "tx.audio failed: the playback has ended";

const guarded = <T>(work: () => Promise<T>): Promise<T> => {
  try {
    return work();
  } catch (thrown) {
    return intrinsic.promise.reject(thrown);
  }
};

const invalid = (message: string): Promise<never> =>
  intrinsic.promise.reject(new intrinsic.typeError(message));

const within = (value: unknown, bounds: { least: number; most: number }): boolean =>
  intrinsic.integer(value) && (value as number) >= bounds.least && (value as number) <= bounds.most;

const extra = (request: object, members: readonly string[]): string | undefined => {
  for (const key of intrinsic.keys(request)) {
    if (typeof key !== "string" || !intrinsic.apply(intrinsic.includes, members, [key])) {
      return intrinsic.string(key);
    }
  }
  return undefined;
};

const playing = (wire: Wire, request: unknown): Promise<unknown> => {
  if (typeof request !== "object" || request === null) {
    return invalid("tx.audio.play expects a request object");
  }
  const format: unknown = intrinsic.read(request, "format");
  if (format !== "wav" && format !== "pcm") {
    return invalid('tx.audio.play expects request.format to be "wav" or "pcm"');
  }
  let members: readonly string[] = PCM;
  if (format === "wav") {
    members = WAV;
  }
  const unknown = extra(request, members);
  if (unknown !== undefined) {
    return invalid(`tx.audio.play takes no request.${unknown} for the ${format} format`);
  }
  const data: unknown = intrinsic.read(request, "data");
  if (data !== undefined && !wire.genuine(data)) {
    return invalid("tx.audio.play expects request.data to be a Uint8Array");
  }
  const whole = data !== undefined;
  if (format === "wav") {
    return wire.asking(
      "play",
      intrinsic.stringify(intrinsic.orphan({ format, whole }, null)),
      data,
    );
  }
  const encoding: unknown = intrinsic.read(request, "encoding");
  const rate: unknown = intrinsic.read(request, "rate");
  const channels: unknown = intrinsic.read(request, "channels");
  if (encoding !== "s16le" && encoding !== "f32le") {
    return invalid('tx.audio.play expects request.encoding to be "s16le" or "f32le"');
  }
  if (!within(rate, RATES)) {
    return invalid(
      `tx.audio.play expects request.rate to be a whole number of samples a second from ${RATES.least} to ${RATES.most}`,
    );
  }
  if (!within(channels, CHANNELS)) {
    return invalid(
      `tx.audio.play expects request.channels to be a whole number from ${CHANNELS.least} to ${CHANNELS.most}`,
    );
  }
  const json = intrinsic.stringify(
    intrinsic.orphan({ format, encoding, rate, channels, whole }, null),
  );
  return wire.asking("play", json, data);
};

const writing = (
  wire: Wire,
  playback: number,
  released: boolean,
  data: unknown,
): Promise<unknown> => {
  if (!wire.genuine(data)) {
    return invalid("tx.audio expects write to be given a Uint8Array");
  }
  if (released) {
    return intrinsic.promise.reject(new intrinsic.error(OVER));
  }
  return wire.asking(
    "audio.write",
    intrinsic.stringify(intrinsic.orphan({ playback }, null)),
    data,
  );
};

const played = (wire: Wire, playback: number): Playback => {
  const id = intrinsic.stringify(playback);
  let waited: Promise<"ended" | "stopped"> | undefined;
  let released = false;
  const ended = (result: unknown): unknown => {
    released = true;
    wire.notify("audio.release", id);
    return result;
  };
  const awaited = (): Promise<"ended" | "stopped"> => {
    const asked = guarded(() => wire.asking("audio.wait", id));
    return intrinsic.apply(intrinsic.settle, asked, [ended]) as Promise<"ended" | "stopped">;
  };
  return intrinsic.freeze({
    write: (bytes: Uint8Array): Promise<void> =>
      guarded(() => writing(wire, playback, released, bytes)) as Promise<void>,
    close: (): void => {
      wire.notify("audio.close", id);
    },
    stop: (): void => {
      wire.notify("audio.stop", id);
    },
    wait: (): Promise<"ended" | "stopped"> => {
      waited ??= awaited();
      return waited;
    },
  });
};

const sounds = (
  asking: Asking,
  notify: (kind: string, json: string) => void,
  genuine: Genuine,
): Sounds => {
  const wire: Wire = { asking, notify, genuine };
  return intrinsic.freeze({
    play: (request: AudioRequest): Promise<Playback> =>
      guarded(() => playing(wire, request)) as Promise<Playback>,
    played: (playback: number): Playback => played(wire, playback),
  });
};

export type { Sounds };
export { sounds };
