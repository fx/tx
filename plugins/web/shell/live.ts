import type { Live, Watched } from "tx:web";
import { retrying } from "./retry.ts";
import { shown, watching } from "./shown.ts";

const PATIENCE = 2000;

type State<T> = Omit<Live<T>, "reload">;

interface Source<T> {
  readonly load: () => Promise<T>;
  readonly watch?: () => Promise<Watched>;
  readonly watchFirst?: boolean;
}

interface Watch {
  readonly call: (() => Promise<Watched>) | undefined;
  readonly first: boolean;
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

interface Asker {
  readonly ask: () => void;
  readonly note: (reason: unknown) => void;
}

interface Follower extends Asker {
  readonly failed: () => void;
}

interface Following {
  readonly open: () => void;
  readonly close: () => void;
}

interface Patience {
  readonly begin: () => void;
  readonly end: () => boolean;
}

const drop = (watched: Watched | undefined): void => {
  try {
    watched?.close();
  } catch (error) {
    reportError(error);
  }
};

const following = (watch: () => Promise<Watched>, { ask, note, failed }: Follower): Following => {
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
        failed();
        drop(own.watched);
      }
    };
    follow(own).then(() => over(), over);
  };
  const retry = retrying(open);
  return { open, close };
};

const waiting = (over: () => void): Patience => {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const end = (): boolean => {
    const waited = timer !== undefined;
    clearTimeout(timer);
    timer = undefined;
    return waited;
  };
  const begin = (): void => {
    end();
    timer = setTimeout(over, PATIENCE);
  };
  return { begin, end };
};

const attending = (
  { call, first }: Watch,
  { ask, note }: Asker,
  patience: Patience,
): (() => void) => {
  const patient = call !== undefined && first;
  const failed = (): void => {
    if (patience.end()) {
      ask();
    }
  };
  const follower = call && following(call, { ask, note, failed });
  const begin = (): void => {
    if (shown()) {
      if (patient) {
        patience.begin();
      }
      follower?.open();
    }
    if (!patient) {
      ask();
    }
  };
  const look = (): void => {
    if (shown()) {
      begin();
    } else {
      patience.end();
      follower?.close();
    }
  };
  const unwatch = watching(look);
  begin();
  return () => {
    unwatch();
    patience.end();
    follower?.close();
  };
};

const living = <T>(source: Source<T>): Turn<T> => {
  const { watch, watchFirst } = source;
  const own: Watch = { call: watch && (() => watch.call(source)), first: watchFirst === true };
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
  const patience = waiting(() => ask());
  const ask = (): void => {
    patience.end();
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
    const leave = attending(own, { ask, note }, patience);
    return () => {
      [started, again] = [false, false];
      leave();
    };
  };
  return { ask, hold, start, state: () => state };
};

export { drop, living };
