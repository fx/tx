const panels = (): Node => ({
  type: "row",
  gap: 1,
  children: [
    {
      type: "box",
      title: "round",
      round: true,
      pad: 1,
      bg: "#1f2937",
      children: [{ type: "text", text: "pad 1" }],
    },
    { type: "rule", vertical: true },
    {
      type: "box",
      title: "outline",
      padX: 2,
      outline: true,
      children: [{ type: "text", text: "padX 2" }],
    },
    { type: "rule", vertical: true },
    {
      type: "col",
      padY: 1,
      outline: "#7dd3fc",
      children: [{ type: "text", text: "padY 1, outlined in a colour" }],
    },
  ],
});

const badges = (): Node => ({
  type: "row",
  gap: 2,
  children: [
    { type: "text", text: " ready ", bg: "#166534", round: true },
    { type: "text", text: " 3 new ", variable: "cursor", round: true },
  ],
});

const working = (): Node => ({
  type: "row",
  gap: 1,
  children: [
    { type: "text", text: "fetching" },
    { type: "spinner", variable: "marker" },
    { type: "text", text: "turned by the host, not the plugin" },
  ],
});

const layered = (): Node => ({
  type: "layer",
  height: 3,
  children: [
    { type: "box", title: "under", children: [] },
    {
      type: "row",
      padX: 10,
      children: [{ type: "text", text: " over the frame ", variable: "strong" }],
    },
  ],
});

export const drawingView = (): Node[] => [
  {
    type: "box",
    title: "drawing",
    round: true,
    padX: 1,
    children: [
      panels(),
      { type: "rule" },
      badges(),
      { type: "spinner" },
      working(),
      { type: "text", text: "a─b │ c: text keeps its own lines when copied" },
      layered(),
    ],
  },
  { type: "text", text: "drag to select, release to copy   Tab pointer", variable: "chrome" },
];
