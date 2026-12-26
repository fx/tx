import type { Events, ServerEvent } from "tx:web";

type Wanted = (event: ServerEvent) => boolean;
type Step = IteratorResult<ServerEvent, undefined>;

const FINISHED: Step = Object.freeze({ done: true, value: undefined });
const MARK = "\uFEFF";
const LINE_END = /\r\n|\r|\n/u;
const FIELD = /^(?<name>[^:]*)(?:: ?)?(?<value>.*)$/su;

const liner = (): ((text: string) => readonly string[]) => {
  let [started, returned] = [false, false];
  let rest: string[] = [];
  return (text) => {
    if (text === "") {
      return [];
    }
    const skipped = (!started && text.startsWith(MARK)) || (returned && text.startsWith("\n"));
    [started, returned] = [true, text.endsWith("\r")];
    const [first = "", ...others] = text.slice(Number(skipped)).split(LINE_END);
    rest.push(first);
    const last = others.pop();
    if (last === undefined) {
      return [];
    }
    const finished = rest.join("");
    rest = [last];
    return [finished, ...others];
  };
};

const parser = (): ((text: string) => readonly ServerEvent[]) => {
  const lines = liner();
  let type = "";
  let data: string[] = [];
  const finish = (found: ServerEvent[]): void => {
    if (data.length > 0) {
      found.push(Object.freeze({ type: type || "message", data: data.join("\n") }));
    }
    [type, data] = ["", []];
  };
  return (text) => {
    const found: ServerEvent[] = [];
    for (const line of lines(text)) {
      const { name, value = "" } = FIELD.exec(line)?.groups ?? {};
      if (line === "") {
        finish(found);
      } else if (name === "event") {
        type = value;
      } else if (name === "data") {
        data.push(value);
      }
    }
    return found;
  };
};

async function* parsed(
  chunks: FetchStream["body"],
  closed: () => boolean,
  wanted: Wanted,
): AsyncGenerator<ServerEvent, undefined, undefined> {
  const parse = parser();
  for await (const { text } of chunks) {
    for (const event of parse(text)) {
      if (!closed() && wanted(event)) {
        yield event;
      }
    }
    if (closed()) {
      return;
    }
  }
}

export const feeding = (stream: FetchStream, wanted: Wanted): Events => {
  let closed = false;
  const waiting = new Set<() => void>();
  const found = parsed(stream.body, () => closed, wanted);
  const close = (): void => {
    if (closed) {
      return;
    }
    closed = true;
    for (const leave of waiting) {
      leave();
    }
    try {
      stream.close();
    } finally {
      found.return(undefined).catch(reportError);
    }
  };
  const body: AsyncIterableIterator<ServerEvent, undefined> = Object.freeze({
    next: () => {
      if (closed) {
        return Promise.resolve(FINISHED);
      }
      const { promise, resolve, reject } = Promise.withResolvers<Step>();
      const leave = (): void => resolve(FINISHED);
      waiting.add(leave);
      found
        .next()
        .then(resolve, reject)
        .finally(() => waiting.delete(leave));
      return promise;
    },
    return: () => {
      close();
      return Promise.resolve(FINISHED);
    },
    [Symbol.asyncIterator]: () => body,
  });
  return Object.freeze({ body, close });
};
