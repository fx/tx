const source = "http://127.0.0.1:7357/";
const aroundRows = 6;

let received = "";
let state = "press s to stream from the demonstration source";
let current: FetchStream | undefined;
let run = 0;

const failed = (error: unknown): string => {
  if (error instanceof Error) {
    return `failed: ${error.message}`;
  }
  return "failed";
};

const follow = async (mine: number): Promise<void> => {
  const response = await tx.fetch({ url: source, stream: true });
  if (mine !== run) {
    response.close();
    return;
  }
  current = response;
  state = `streaming: HTTP ${response.status}, c closes it even while it waits`;
  for await (const chunk of response.body) {
    received += chunk.text;
  }
  if (mine === run && current === response) {
    state = "finished: the server ended the body";
  }
};

const start = (): void => {
  current?.close();
  current = undefined;
  received = "";
  run += 1;
  const mine = run;
  state = "waiting for the headers";
  follow(mine).catch((error: unknown): void => {
    if (mine === run) {
      state = failed(error);
    }
  });
};

const close = (): void => {
  if (current === undefined) {
    return;
  }
  current.close();
  current = undefined;
  run += 1;
  state = "closed: close() dropped the connection";
};

const tail = (size: Size): TextNode[] => {
  const height = Math.max(1, size.rows - aroundRows);
  const lines = received.split("\n").slice(-height);
  return lines.map((text): TextNode => ({ type: "text", text }));
};

export const streamView = (size: Size): Node[] => [
  {
    type: "box",
    title: `stream from ${source}`,
    grow: true,
    children: tail(size),
  },
  { type: "text", text: state, variable: "muted" },
  { type: "text", text: "s start   c close   Tab tasks", variable: "chrome" },
];

export const streamKey = (pressed: Key): void => {
  if (pressed.key === "s") {
    start();
  }
  if (pressed.key === "c") {
    close();
  }
};
