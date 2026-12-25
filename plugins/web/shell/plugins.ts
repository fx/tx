import type { Plugin } from "tx:web";
import { known } from "./events.ts";

const listed = (): readonly Plugin[] =>
  Object.freeze(
    known().map(({ name, marketplace, description, entry, face }) =>
      Object.freeze({
        name,
        marketplace,
        ...(description !== undefined && { description }),
        entry,
        face: face !== undefined,
      }),
    ),
  );

let from = known();
let list = listed();

export const plugins = (): readonly Plugin[] => {
  if (from !== known()) {
    from = known();
    const next = listed();
    if (JSON.stringify(next) !== JSON.stringify(list)) {
      list = next;
    }
  }
  return list;
};
