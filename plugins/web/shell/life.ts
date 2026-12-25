type Stop = () => void;

const stops = new Set<Stop>();
let failed = false;

const free = (stop: Stop): void => {
  stops.delete(stop);
};

const hold = (stop: Stop): void => {
  if (failed) {
    stop();
  } else {
    stops.add(stop);
  }
};

const end = (): void => {
  failed = true;
  for (const stop of stops) {
    stop();
  }
  stops.clear();
};

const renew = (): void => {
  failed = false;
};

export { end, free, hold, renew };
