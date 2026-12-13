export const greeting = (args: readonly string[]): string => ["hello", ...args].join(" ");

export const view = (size: Size, pressed: number): Node => ({
  type: "col",
  gap: 1,
  children: [
    { type: "text", text: `tx ${tx.version}`, bold: true },
    {
      type: "box",
      title: "size",
      variable: "muted",
      children: [{ type: "text", text: `${size.columns}x${size.rows}`, variable: "strong" }],
    },
    {
      type: "row",
      children: [{ type: "text", text: `pressed ${pressed}`, grow: true, fg: "green" }],
    },
  ],
});
