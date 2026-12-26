import type { Live, Watched } from "tx:web";
import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";

type State<T> = Omit<Live<T>, "reload">;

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

interface Follower {
  readonly ask: () => void;
  readonly note: (reason: unknown) => void;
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

const following = (watch: () => Promise<Watched>, { ask, note }: Follower): Following => {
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
    note(undefined);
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
    const over = (reason: unknown = new Error("The watch ended.")): void => {
      if (current === own) {
        current = undefined;
        retry.failed();
        note(reason);
        drop(own.watched);
      }
    };
    follow(own).then(() => over(), over);
  };
  const retry = retrying(open);
  return { open, close };
};

const living = <T>(source: Source<T>): Turn<T> => {
  const { watch } = source;
  let state: State<T> = { value: undefined, error: undefined, watchError: undefined };
  let tell = (): void => undefined;
  let [started, held, running, again] = [false, false, false, false];
  const show = (next: Partial<State<T>>): void => {
    if (started && held) {
      state = { ...state, ...next };
      tell();
    } else {
      again = started;
    }
  };
  const note = (watchError: unknown): void => {
    if (!Object.is(state.watchError, watchError)) {
      state = { ...state, watchError };
      if (held) {
        tell();
      }
    }
  };
  const run = async (): Promise<void> => {
    [running, again] = [true, false];
    try {
      show({ value: await source.load(), error: undefined });
    } catch (error) {
      show({ error });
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
    tell();
    proceed();
    return () => {
      held = false;
    };
  };
  const start = (changed: () => void): (() => void) => {
    [tell, started] = [changed, true];
    const follower = watch && following(() => watch.call(source), { ask, note });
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

export { drop, living };
