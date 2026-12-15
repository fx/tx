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
];
