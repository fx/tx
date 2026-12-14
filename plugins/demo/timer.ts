const SECOND = 1000;
let seconds = 0;
let running = false;
let run = 0;

const current = (mine: number): boolean => running && mine === run;

const tick = (mine: number): Promise<void> =>
  tx.sleep(SECOND).then(() => {
    if (current(mine)) {
      seconds += 1;
      tick(mine);
    }
  });

const padded = (value: number): string => String(value).padStart(2, "0");

const shown = (): string => `${padded(Math.floor(seconds / 60))}:${padded(seconds % 60)}`;

const state = (): TextNode => {
  if (running) {
    return { type: "text", text: "running: tx.sleep wakes the plugin each second" };
  }
  return { type: "text", text: "stopped", variable: "muted" };
};

export const timerView = (): Node[] => [
  {
    type: "box",
    title: "timer",
    round: true,
    padX: 1,
    children: [{ type: "text", text: shown(), variable: "strong" }, state()],
  },
  { type: "text", text: "space start or stop   r reset   Tab storage", variable: "chrome" },
];

export const timerKey = (pressed: Key): void => {
  if (pressed.key === "space") {
    running = !running;
    run += 1;
    if (running) {
      tick(run);
    }
  }
  if (pressed.key === "r") {
    seconds = 0;
  }
};
