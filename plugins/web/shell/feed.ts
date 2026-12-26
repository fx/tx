import type { ServerEvent } from "tx:web";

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

export async function* parsed(
  chunks: FetchStream["body"],
  wanted: (event: ServerEvent) => boolean,
): AsyncGenerator<ServerEvent, void, undefined> {
  const parse = parser();
  for await (const { text } of chunks) {
    for (const event of parse(text)) {
      if (wanted(event)) {
        yield event;
      }
    }
  }
}
