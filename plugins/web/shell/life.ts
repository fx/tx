type Stop = () => void;

interface Left {
  readonly ref: WeakRef<Stop>;
  readonly drop: Stop;
}

const held = new Set<Stop>();
const kept = new Map<WeakRef<Stop>, Stop>();
let failed = false;

const forgotten = new FinalizationRegistry<Left>(({ ref, drop }) => {
  kept.delete(ref);
  drop();
});

const free = (stop: Stop): void => {
  held.delete(stop);
};

const hold = (stop: Stop): void => {
  if (failed) {
    stop();
  } else {
    held.add(stop);
  }
};

const keep = (stop: Stop, drop: Stop): Stop => {
  const ref = new WeakRef(stop);
  kept.set(ref, drop);
  forgotten.register(stop, { ref, drop }, ref);
  return () => {
    kept.delete(ref);
    forgotten.unregister(ref);
  };
};

const end = (): void => {
  failed = true;
  for (const stop of held) {
    stop();
  }
  for (const [ref, drop] of kept) {
    const stop = ref.deref() ?? drop;
    stop();
  }
};

const renew = (): void => {
  failed = false;
};

export { end, free, hold, keep, renew };
