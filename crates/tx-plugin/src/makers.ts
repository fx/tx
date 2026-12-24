import { sounds } from "./audio.ts";
import type { Makers } from "./capabilities.ts";
import { fetching } from "./fetch.ts";
import { library } from "./marketplaces.ts";
import { programs } from "./programs.ts";

export const makers: Makers = Object.freeze({ fetching, library, programs, sounds });
