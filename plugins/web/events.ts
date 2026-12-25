import { reason } from "./answers.ts";
import { catalog } from "./catalog.ts";
import type { Installed, Listing } from "./installed.ts";

const QUIET = 20_000;
const COMMENT = ": open\n\n";
const FINISHED = { done: true, value: undefined } as const;

const written = new WeakMap<Installed, string>();

const event = (installed: Installed): string => {
  const text = written.get(installed) ?? `data: ${JSON.stringify(catalog(installed))}\n\n`;
  written.set(installed, text);
  return text;
};

export const events = async (
  { wait }: Incoming,
  installed: Listing,
  err: Invocation["err"],
): Promise<Answer> => {
  let sent = event(await installed.latest());
  const due = new Set([sent]);
  let [left, failing] = [false, false];
  let waiting = Promise.withResolvers<void>();
  const give = (text: string): void => {
    due.add(text);
    waiting.resolve();
  };
  const look = async (): Promise<void> => {
    const [now] = await Promise.allSettled([installed.next().then(event)]);
    if (left) {
      return;
    }
    if (now.status === "rejected") {
      if (!failing) {
        err(`tx web: ${reason(now.reason)}\n`);
      }
    } else if (now.value !== sent) {
      due.delete(sent);
      sent = now.value;
      give(sent);
    }
    failing = now.status === "rejected";
    look();
  };
  const quiet = async (): Promise<void> => {
    await tx.sleep(QUIET);
    if (!left) {
      give(COMMENT);
      quiet();
    }
  };
  const next = async (): Promise<IteratorResult<string, undefined>> => {
    if (left) {
      return FINISHED;
    }
    const [value] = due;
    if (value !== undefined) {
      due.delete(value);
      return { done: false, value };
    }
    waiting = Promise.withResolvers();
    await waiting.promise;
    return next();
  };
  wait().then(() => {
    left = true;
    waiting.resolve();
  });
  look();
  quiet();
  return {
    headers: { "content-type": "text/event-stream" },
    body: { [Symbol.asyncIterator]: () => ({ next }) },
  };
};
