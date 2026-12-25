import type { Live, Watched } from "tx:web";
import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";

type State<T> = Pick<Live<T>, "value" | "error">;

interface Source<T> {
  readonly load: () => Promise<T>;
  readonly watch?: () => Promise<Watched>;
}

interface Turn<T> {
  readonly ask: () => void;
  readonly hold: () => () => void;
  readonly state: () => State<T>;
  readonly start: (changed: () => void) => () => void;
}

interface Attempt {
  watched?: Watched;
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
  let current: Attempt | undefined;
  const close = (): void => {
    const watched = current?.watched;
    current = undefined;
    retry.stopped();
    drop(watched);
  };
  const follow = async (own: Attempt): Promise<void> => {
    const watched = await watch();
    if (current !== own) {
      drop(watched);
      return;
    }
    own.watched = watched;
    retry.opened();
    const asked = (): boolean => {
      if (current === own) {
        ask();
      }
      return current === own;
    };
    if (asked()) {
      for await (const _ of watched.body) {
        if (!asked()) {
          return;
        }
      }
    }
  };
  const open = (): void => {
    if (current !== undefined) {
      return;
    }
    retry.stopped();
    const own: Attempt = {};
    current = own;
    const over = (): void => {
      if (current === own) {
        current = undefined;
        retry.failed();
        drop(own.watched);
      }
    };
    follow(own).then(over, over);
  };
  const retry = retrying(open);
  return { open, close };
};

export const living = <T>(source: Source<T>): Turn<T> => {
  const { watch } = source;
  let state: State<T> = { value: undefined, error: undefined };
  let tell = (): void => undefined;
  let [started, held, running, again] = [false, false, false, false];
  const show = (next: State<T>): void => {
    if (started && held) {
      state = next;
      tell();
    } else {
      again = started;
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
    proceed();
  };
  const proceed = (): void => {
    if (again && held && !running) {
      run();
    }
  };
  const ask = (): void => {
    again = started;
    proceed();
  };
  const hold = (): (() => void) => {
    held = true;
    proceed();
    return () => {
      held = false;
    };
  };
  const start = (changed: () => void): (() => void) => {
    [tell, started] = [changed, true];
    const follower = watch && following(() => watch.call(source), ask);
    const look = (): void => {
      if (shown()) {
        follower?.open();
        ask();
      } else {
        follower?.close();
      }
    };
    const unwatch = watching(look);
    if (shown()) {
      follower?.open();
    }
    ask();
    return () => {
      [started, again] = [false, false];
      unwatch();
      follower?.close();
    };
  };
  return { ask, hold, start, state: () => state };
};
