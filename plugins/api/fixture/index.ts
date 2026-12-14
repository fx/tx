import { greeting, view } from "./view.ts";

let pressed = 0;

tx.mount({
  view: (size: Size): Node => view(size, pressed),
  key: (key: Key): void => {
    if (key.key === "enter") {
      pressed += 1;
    }
  },
});

tx.command(async (invocation: Invocation): Promise<number> => {
  const stored = await tx.storage.read("greeting").catch((): undefined => undefined);
  const keys: readonly string[] = await tx.storage.list("greet").catch((): string[] => []);
  if (stored === undefined || keys.length === 0) {
    return greeting(invocation.args).length;
  }
  return 0;
});
