import type { Sounds } from "./audio.ts";
import type { Fetching } from "./fetch.ts";
import type { Listening } from "./listen.ts";
import type { Library } from "./marketplaces.ts";
import type { Programs } from "./programs.ts";

type Asking = (kind: string, json: string, bytes?: Uint8Array) => Promise<unknown>;

type Telling = (kind: string, json: string, bytes?: Uint8Array) => void;

type Genuine = (value: unknown) => value is Uint8Array;

type Receiver = (
  asking: Asking,
  notify: Telling,
  genuine: Genuine,
  accepted: Fetching["accepted"],
) => Listening;

interface Makers {
  readonly decode?: (bytes: Uint8Array) => string;
  readonly sending: (asking: Asking, genuine: Genuine) => Fetch;
  readonly fetching: (notify: Telling) => Fetching;
  readonly listening: Receiver;
  readonly programs: (asking: Asking, notify: Telling, genuine: Genuine) => Programs;
  readonly library: (asking: Asking) => Library;
  readonly sounds: (asking: Asking, notify: Telling, genuine: Genuine) => Sounds;
}

export type { Asking, Genuine, Makers, Telling };
