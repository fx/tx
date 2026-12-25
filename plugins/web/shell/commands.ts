import type { Command } from "tx:web";

interface Offered extends Command {
  readonly key: string;
}

interface Slot {
  readonly replace: (commands: readonly Command[]) => void;
  readonly withdraw: () => void;
}

const slots = new Map<number, readonly Command[]>();
const subscribers = new Set<() => void>();
let made = 0;
let offered: readonly Offered[] = [];

const keyed = ([slot, commands]: readonly [number, readonly Command[]]): readonly Offered[] => {
  const seen = new Map<string, number>();
  return commands.map((command) => {
    const { name } = command;
    const nth = seen.get(name) ?? 0;
    seen.set(name, nth + 1);
    return { key: `command ${slot} ${nth} ${name}`, name, run: () => command.run() };
  });
};

const changed = (): void => {
  offered = [...slots].flatMap(keyed);
  for (const told of subscribers) {
    told();
  }
};

const offer = (): Slot => {
  made += 1;
  const slot = made;
  slots.set(slot, []);
  return {
    replace: (commands) => {
      slots.set(slot, commands);
      changed();
    },
    withdraw: () => {
      slots.delete(slot);
      changed();
    },
  };
};

const latest = (): readonly Offered[] => offered;

const attending = (told: () => void): (() => void) => {
  subscribers.add(told);
  return () => {
    subscribers.delete(told);
  };
};

export type { Slot };
export { attending, latest, offer };
