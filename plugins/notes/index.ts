const ADDRESS = "127.0.0.1:7359";
const LONGEST = 4096;
const MISUSED = 2;
const STATUS = {
  done: 200,
  malformed: 400,
  refused: 403,
  missing: 404,
  method: 405,
  large: 413,
  misdirected: 421,
} as const;

interface Note {
  readonly id: number;
  readonly text: string;
}

interface Route {
  readonly method: string;
  readonly answer: (request: Incoming) => Answer | Promise<Answer>;
}

const notes: Note[] = [];
const watchers = new Set<() => void>();

const said = (
  status: number,
  text: string,
  headers: Readonly<Record<string, string>> = {},
): Answer => ({
  status,
  headers: { "content-type": "text/plain; charset=utf-8", ...headers },
  body: text,
});

const list = (): Answer => ({
  headers: { "content-type": "application/json" },
  body: JSON.stringify(notes),
});

const add = async ({ body }: Incoming): Promise<Answer> => {
  let [text, size] = ["", 0];
  try {
    for await (const chunk of body) {
      size += chunk.bytes.length;
      if (size > LONGEST) {
        return said(STATUS.large, `A note is at most ${LONGEST} bytes long.`);
      }
      text += chunk.text;
    }
  } catch {
    return said(STATUS.malformed, "The note did not arrive whole.");
  }
  text = text.trim();
  if (text === "") {
    return said(STATUS.malformed, "A note needs some text.");
  }
  notes.push({ id: notes.length + 1, text });
  for (const tell of watchers) {
    tell();
  }
  return said(STATUS.done, "added");
};

const changes = (request: Incoming): Answer => {
  let change = Promise.withResolvers<void>();
  let left = false;
  const tell = (): void => change.resolve();
  watchers.add(tell);
  request.wait().then(() => {
    left = true;
    watchers.delete(tell);
    tell();
  });
  const next = async (): Promise<IteratorResult<string, undefined>> => {
    await change.promise;
    change = Promise.withResolvers();
    if (left) {
      return { done: true, value: undefined };
    }
    return { done: false, value: "changed\n" };
  };
  return {
    headers: { "content-type": "text/plain" },
    body: { [Symbol.asyncIterator]: () => ({ next }) },
  };
};

const ROUTES = new Map<string, Route>([
  ["/notes", { method: "GET", answer: list }],
  ["/add", { method: "POST", answer: add }],
  ["/changes", { method: "GET", answer: changes }],
]);

const answer = (request: Incoming): Answer | Promise<Answer> => {
  const { host, origin } = request.headers;
  if (host !== ADDRESS) {
    return said(STATUS.misdirected, `This server answers only to ${ADDRESS}.`);
  }
  if (origin !== undefined) {
    return said(STATUS.refused, "A web page may not ask this server.");
  }
  const route = ROUTES.get(request.url);
  if (route === undefined) {
    return said(STATUS.missing, "Nothing is at this address.");
  }
  if (request.method !== route.method) {
    return said(STATUS.method, `This address takes only ${route.method}.`, { allow: route.method });
  }
  return route.answer(request);
};

tx.command(async ({ args, out, err }) => {
  if (args.length !== 1 || args[0] !== "serve") {
    err("usage: tx notes serve\n");
    return MISUSED;
  }
  const listener = await tx.listen({ address: ADDRESS, answer });
  out(`keeping notes on ${listener.address}; run tx web and open /notes; stop with Ctrl-C\n`);
  await listener.wait();
  return 0;
});
