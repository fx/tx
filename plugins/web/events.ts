import { reason } from "./answers.ts";
import { catalog } from "./catalog.ts";
import type { Installed } from "./installed.ts";

const TURN = 2000;
const TURNS = 10;
const FINISHED = { done: true, value: undefined } as const;

const event = (installed: Installed): string => `data: ${JSON.stringify(catalog(installed))}\n\n`;

export const events = async (
  { wait }: Incoming,
  installed: () => Promise<Installed>,
  err: Invocation["err"],
): Promise<Answer> => {
  let sent = event(await installed());
  const due = [sent];
  let [turn, left, failing] = [0, false, false];
  wait().then(() => {
    left = true;
  });
  const look = async (): Promise<void> => {
    try {
      const now = event(await installed());
      failing = false;
      if (now !== sent) {
        sent = now;
        due.push(now);
      }
    } catch (error) {
      if (!failing) {
        failing = true;
        err(`tx web: ${reason(error)}\n`);
      }
    }
  };
  const next = async (): Promise<IteratorResult<string, undefined>> => {
    const value = due.shift();
    if (value !== undefined) {
      return { done: false, value };
    }
    await tx.sleep(TURN);
    if (left) {
      return FINISHED;
    }
    await look();
    turn += 1;
    if (turn % TURNS === 0) {
      due.push(": open\n\n");
    }
    return next();
  };
  return {
    headers: { "content-type": "text/event-stream" },
    body: { [Symbol.asyncIterator]: () => ({ next }) },
  };
};
