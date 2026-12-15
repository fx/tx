const order = ["site", "guide", "picture", "mail"] as const;

type Focusable = (typeof order)[number];

const full = "https://example.org/demo/disc.png";

let focused = 0;
let counted = 0;
let rows = 0;
let heard = "-";

const focus = (name: Focusable): boolean => order[focused] === name;

export const linksView = (): Node[] => [
  {
    type: "box",
    title: "links",
    round: true,
    padX: 1,
    children: [
      {
        type: "text",
        text: "example.com",
        variable: "strong",
        href: "https://example.com/",
        focus: focus("site"),
      },
      {
        type: "text",
        text: "the links guide on example.org",
        variable: "strong",
        href: "https://example.org/guide/links",
        focus: focus("guide"),
      },
      {
        type: "text",
        text: "write to links@example.com",
        variable: "strong",
        href: "mailto:links@example.com?subject=tx",
        focus: focus("mail"),
      },
      { type: "rule" },
      {
        type: "text",
        text: `a counted link, clicked ${counted} times`,
        href: "https://example.com/counted",
        click: "counted",
      },
      {
        type: "row",
        gap: 1,
        click: "row",
        children: [
          { type: "text", text: `a row clicked ${rows} times, holding`, grow: true },
          {
            type: "text",
            text: " a link ",
            bg: "#374151",
            round: true,
            href: "https://example.org/guide/nesting",
          },
        ],
      },
      {
        type: "row",
        gap: 2,
        children: [
          {
            type: "image",
            src: "assets/disc.png",
            width: 10,
            height: 5,
            href: full,
            focus: focus("picture"),
          },
          {
            type: "col",
            children: [
              { type: "text", text: "click the disc, or focus it" },
              { type: "text", text: "and press enter, to open its" },
              { type: "text", text: "full-size version" },
            ],
          },
        ],
      },
      { type: "text", text: `heard ${heard}`, variable: "muted" },
    ],
  },
  { type: "text", text: "j/k focus  enter open  Tab paste", variable: "chrome" },
];

export const linksKey = (pressed: Key): void => {
  if (pressed.key === "j" || pressed.key === "down") {
    focused = (focused + 1) % order.length;
  }
  if (pressed.key === "k" || pressed.key === "up") {
    focused = (focused + order.length - 1) % order.length;
  }
};

export const linksEvent = (happened: NodeEvent): void => {
  if (happened.type !== "click") {
    return;
  }
  heard = `click ${happened.id} x${happened.count}`;
  if (happened.id === "counted") {
    counted += 1;
  }
  if (happened.id === "row") {
    rows += 1;
  }
};
