const sized = (title: string, image: ImageNode): Node => ({
  type: "box",
  title,
  children: [image],
});

export const imagesView = (): Node[] => [
  {
    type: "row",
    gap: 2,
    children: [
      sized("width 12", { type: "image", src: "assets/disc.png", width: 12 }),
      sized("height 3", { type: "image", src: "assets/disc.png", height: 3 }),
      sized("neither", { type: "image", src: "assets/disc.png" }),
      sized("missing", { type: "image", src: "assets/missing.png" }),
    ],
  },
  {
    type: "text",
    text: "An image given one axis takes the other from its picture; given neither, the picture's own size.",
    variable: "muted",
  },
  {
    type: "text",
    text: "A missing picture shows its placeholder over a square one row tall.",
    variable: "muted",
  },
  {
    type: "row",
    gap: 2,
    children: [
      sized("declared origin", {
        type: "image",
        src: "https://pictures.example.com/demo/disc.png",
        width: 12,
        height: 5,
      }),
      sized("undeclared origin", {
        type: "image",
        src: "https://example.org/demo/disc.png",
        width: 12,
        height: 5,
      }),
      sized("http address", {
        type: "image",
        src: "http://example.com/demo/disc.png",
        width: 12,
        height: 5,
      }),
    ],
  },
  {
    type: "text",
    text: "A picture from an https origin the plugin declares under images loads from the network; any other address shows the placeholder.",
    variable: "muted",
  },
];
