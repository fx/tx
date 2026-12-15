interface Words {
  readonly count: (text: string) => Promise<number>;
  readonly greet: () => Promise<string>;
  readonly keep: (text: string) => Promise<void>;
  readonly recall: () => Promise<string>;
}

const words = tx.use<Words>("words");
let text = "";
let counted = "type to count words";
let greeting = "asking words who is calling";
let recalled = "asking words what it kept";

const recount = (): void => {
  words.count(text).then(
    (total) => {
      counted = `${total} words`;
    },
    (error: unknown) => {
      counted = String(error);
    },
  );
};

const typed = (pressed: Key): void => {
  if (pressed.key === "backspace") {
    text = text.slice(0, -1);
  } else if (pressed.char !== undefined) {
    text = `${text}${pressed.char}`;
  }
  recount();
};

words.greet().then(
  (answer) => {
    greeting = answer;
  },
  (error: unknown) => {
    greeting = String(error);
  },
);

words.recall().then(
  (answer) => {
    recalled = answer;
  },
  (error: unknown) => {
    recalled = String(error);
  },
);

tx.stopping(async () => {
  await words.keep(text);
});

tx.mount({
  view: (): Node => ({
    type: "col",
    gap: 1,
    children: [
      { type: "box", title: "text", children: [{ type: "text", text }] },
      { type: "text", text: counted },
      { type: "text", text: greeting, variable: "muted" },
      { type: "text", text: recalled, variable: "muted" },
    ],
  }),
  key: typed,
});
