const intrinsic = Object.freeze({
  create: Object.create,
  freeze: Object.freeze,
  remove: Reflect.deleteProperty,
});

interface Queue<T> {
  readonly add: (value: T) => void;
  readonly take: () => T | undefined;
  readonly clear: () => void;
}

const queue = <T>(held: Record<number, T> = intrinsic.create(null)): Queue<T> => {
  let first = 0;
  let next = 0;
  return intrinsic.freeze({
    add: (value: T): void => {
      held[next] = value;
      next += 1;
    },
    take: (): T | undefined => {
      if (first === next) {
        return undefined;
      }
      const value = held[first];
      intrinsic.remove(held, first);
      first += 1;
      return value;
    },
    clear: (): void => {
      while (first < next) {
        intrinsic.remove(held, first);
        first += 1;
      }
    },
  });
};

export type { Queue };
export { queue };
