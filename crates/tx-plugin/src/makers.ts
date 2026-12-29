import { sounds } from "./audio.ts";
import { fetching } from "./fetch.ts";
import { listening } from "./listen.ts";
import type { Makers } from "./maker.ts";
import { library } from "./marketplaces.ts";
import { programs } from "./programs.ts";
import { replying } from "./reply.ts";
import { sending } from "./sending.ts";
import { talking } from "./talk.ts";

const Decoder = Reflect.get(globalThis, "TextDecoder") as new (
  encoding: string,
  options: Record<"fatal" | "ignoreBOM", boolean>,
) => { decode: (bytes: Uint8Array) => string };

const preserve = "ignoreBOM";
const decoder = new Decoder("utf-8", { fatal: true, [preserve]: true });

export const makers: Makers = Object.freeze({
  decode: decoder.decode.bind(decoder),
  sending,
  fetching,
  library,
  listening: listening(undefined, talking(undefined, replying())),
  programs,
  sounds,
});
