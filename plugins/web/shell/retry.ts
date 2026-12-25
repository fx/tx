const SHORTEST = 1000;
const LONGEST = 30_000;

interface Retry {
  readonly opened: () => void;
  readonly failed: () => void;
  readonly stopped: () => void;
}

export const retrying = (attempt: () => void): Retry => {
  let delay = SHORTEST;
  let since = Number.POSITIVE_INFINITY;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stopped = (): void => {
    clearTimeout(timer);
    if (performance.now() - since >= LONGEST) {
      delay = SHORTEST;
    }
    since = Number.POSITIVE_INFINITY;
  };
  return {
    opened: () => {
      since = performance.now();
    },
    failed: () => {
      stopped();
      timer = setTimeout(attempt, delay);
      delay = Math.min(delay * 2, LONGEST);
    },
    stopped,
  };
};
