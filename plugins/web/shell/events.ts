import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";
import type { Entry } from "./wire.ts";

type Catalog = readonly Entry[];

const first = Promise.withResolvers<Catalog>();
let latest: Catalog | undefined;
let source: EventSource | undefined;

const known = async (): Promise<Catalog> => latest ?? (await first.promise);

const attend = (told: (catalog: Catalog) => void): void => {
  const close = (): void => {
    source?.close();
    retry.stopped();
  };
  const rest = (): void => {
    if (!shown() && latest !== undefined) {
      close();
    }
  };
  const open = (): void => {
    close();
    source = new EventSource("/-/events");
    source.addEventListener("open", retry.opened);
    source.addEventListener("message", ({ data }: MessageEvent<string>) => {
      latest = JSON.parse(data) as Catalog;
      first.resolve(latest);
      told(latest);
      rest();
    });
    source.addEventListener("error", () => {
      source?.close();
      retry.failed();
    });
  };
  const retry = retrying(open);
  watching(() => {
    if (shown()) {
      open();
    } else {
      rest();
    }
  });
  open();
};

export { attend, known };
