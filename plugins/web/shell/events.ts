import { page } from "./page.ts";
import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";
import type { Entry } from "./wire.ts";

type Catalog = readonly Entry[];

const subscribers = new Set<() => void>();
let latest: Catalog = page.catalog;
let source: EventSource | undefined;

const known = (): Catalog => latest;

const subscribe = (told: () => void): (() => void) => {
  subscribers.add(told);
  return () => {
    subscribers.delete(told);
  };
};

const attend = (): void => {
  const close = (): void => {
    source?.close();
    retry.stopped();
  };
  const open = (): void => {
    close();
    source = new EventSource("/-/events");
    source.addEventListener("open", retry.opened);
    source.addEventListener("message", ({ data }: MessageEvent<string>) => {
      latest = JSON.parse(data) as Catalog;
      for (const told of subscribers) {
        told();
      }
    });
    source.addEventListener("error", () => {
      source?.close();
      retry.failed();
    });
  };
  const retry = retrying(open);
  const look = (): void => {
    if (shown()) {
      open();
    } else {
      close();
    }
  };
  watching(look);
  look();
};

export { attend, known, subscribe };
