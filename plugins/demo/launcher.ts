let installed: readonly PluginInfo[] = [];
let chosen = 0;
let notice = "listing the installed plugins";

const choice = (plugin: PluginInfo, index: number): RowNode => {
  const children: Node[] = [
    { type: "text", text: plugin.name },
    { type: "text", text: plugin.description ?? "", variable: "muted", grow: true },
    { type: "text", text: plugin.marketplace, variable: "muted" },
  ];
  if (index === chosen) {
    return {
      type: "row",
      gap: 1,
      variable: "cursor",
      children: [{ type: "text", text: ">" }, ...children],
    };
  }
  return { type: "row", gap: 1, children: [{ type: "text", text: " " }, ...children] };
};

const listing = (): Node[] => {
  if (installed.length === 0) {
    return [{ type: "text", text: notice, variable: "muted" }];
  }
  return installed.map(choice);
};

const launcher = (): Node => ({
  type: "col",
  gap: 1,
  children: [
    { type: "box", title: "plugins", children: listing() },
    { type: "text", text: "j/k move   enter open", variable: "chrome" },
  ],
});

const chose = (pressed: Key): void => {
  if (pressed.key === "j" || pressed.key === "down") {
    chosen = Math.min(chosen + 1, Math.max(installed.length - 1, 0));
  }
  if (pressed.key === "k" || pressed.key === "up") {
    chosen = Math.max(chosen - 1, 0);
  }
  const plugin = installed[chosen];
  if (pressed.key === "enter" && plugin !== undefined) {
    tx.plugins.open(plugin.name);
  }
};

tx.plugins.list().then(
  (plugins) => {
    installed = plugins;
    notice = "no plugin is installed";
  },
  (error: unknown) => {
    notice = String(error);
  },
);

tx.mount({ view: launcher, key: chose });
