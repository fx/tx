import { sounds } from "./audio.ts";
import { fetching } from "./fetch.ts";
import { listening } from "./listen.ts";
import type { Makers } from "./maker.ts";
import { library } from "./marketplaces.ts";
import { programs } from "./programs.ts";
import { replying } from "./reply.ts";
import { sending } from "./sending.ts";
import { talking } from "./talk.ts";

export const makers: Makers = Object.freeze({
  sending,
  fetching,
  library,
  listening: listening(undefined, talking(undefined, replying())),
  programs,
  sounds,
});
