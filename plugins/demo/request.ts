let requested = "";
let sent = 0;
let answer = "type or paste an address and press Enter to request it";

const reason = (error: unknown): string => {
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
};

const request = (url: string): void => {
  requested = url;
  sent += 1;
  answer = `requesting ${url}`;
  tx.fetch({ url }).then(
    (response) => {
      if (requested === url) {
        answer = `HTTP ${response.status} from ${url}`;
      }
    },
    (error: unknown) => {
      if (requested === url) {
        answer = reason(error);
      }
    },
  );
};

const wrapped = (text: string, width: number): Node => {
  const characters = [...text];
  const rows = Math.max(1, Math.ceil(characters.length / width));
  return {
    type: "col",
    children: Array.from(
      { length: rows },
      (_, row): TextNode => ({
        type: "text",
        text: characters.slice(row * width, (row + 1) * width).join(""),
      }),
    ),
  };
};

tx.mount({
  view: (size: Size): Node => ({
    type: "col",
    gap: 1,
    children: [
      { type: "input", id: `address-${sent}`, request: { message: "Address" }, focus: true },
      wrapped(answer, Math.max(1, size.columns)),
      {
        type: "text",
        text: "fetch is declared as true: any http or https address",
        variable: "muted",
      },
    ],
  }),
  event: (event: NodeEvent): void => {
    if (event.type === "submit" && typeof event.result === "string") {
      request(event.result);
    }
  },
});
