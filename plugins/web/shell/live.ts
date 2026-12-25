import type { Live, Watched } from "tx:web";
import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";

type State<T> = Pick<Live<T>, "value" | "error">;

interface Source<T> {
  readonly load: () => Promise<T>;
  readonly watch?: () => Promise<Watched>;
}

interface Turn<T> {
  readonly state: () => State<T>;
  readonly start: (changed: () => void) => () => void;
}

interface Following {
  readonly open: () => void;
  readonly close: () => void;
}

const drop = (watched: Watched | undefined): void => {
  try {
    watched?.close();
  } catch (error) {
    reportError(error);
  }
};

const following = (watch: () => Promise<Watched>, ask: () => void): Following => {
  let attempt = {};
  let current: Watched | undefined;
  const close = (): void => {
    attempt = {};
    retry.stopped();
    drop(current);
    current = undefined;
  };
  const follow = async (own: object): Promise<void> => {
    const watched = await watch();
    if (attempt !== own) {
      drop(watched);
      return;
    }
    current = watched;
    retry.opened();
    ask();
    for await (const _ of watched.body) {
      if (attempt !== own) {
        return;
      }
      ask();
    }
  };
  const open = (): void => {
    close();
    const own = attempt;
    const over = (): void => {
      if (attempt === own) {
        close();
        retry.failed();
      }
    };
    follow(own).then(over, over);
  };
  const retry = retrying(open);
  return { open, close };
};

export const living = <T>(source: Source<T>, latest: { current: () => void }): Turn<T> => {
  const { watch } = source;
  let state: State<T> = { value: undefined, error: undefined };
  const start = (changed: () => void): (() => void) => {
    let [wanted, running, again] = [true, false, false];
    const show = (next: State<T>): void => {
      if (wanted) {
        state = next;
        changed();
      }
    };
    const run = async (): Promise<void> => {
      [running, again] = [true, false];
      try {
        show({ value: await source.load(), error: undefined });
      } catch (error) {
        show({ value: state.value, error });
      }
      running = false;
      if (again) {
        run();
      }
    };
    const ask = (): void => {
      again = wanted;
      if (again && !running) {
        run();
      }
    };
    const follower = watch && following(() => watch.call(source), ask);
    const look = (): void => {
      if (shown()) {
        ask();
        follower?.open();
      } else {
        follower?.close();
      }
    };
    const unwatch = watching(look);
    latest.current = ask;
    ask();
    if (shown()) {
      follower?.open();
    }
    return () => {
      [wanted, again] = [false, false];
      unwatch();
      follower?.close();
    };
  };
  return { state: () => state, start };
};
