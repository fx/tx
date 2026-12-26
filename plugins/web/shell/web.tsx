import type * as Declared from "tx:web";
import {
  type ReactNode,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";
import { offer, type Slot } from "./commands.ts";
import { subscribe } from "./events.ts";
import { feeding } from "./feed.ts";
import { go, here, inside, Queried, update } from "./links.ts";
import { drop, living } from "./live.ts";
import { Notice } from "./notice.tsx";
import { page } from "./page.ts";
import { address } from "./path.ts";
import { plugins } from "./plugins.ts";
import { demand } from "./refusal.ts";
import { compiled, matched } from "./routes.ts";

const OK = 200;

const href: typeof Declared.href = (args, to = page.plugin) => {
  if (typeof to === "string") {
    return address(args, to);
  }
  const { plugin = page.plugin, query } = to;
  return address(args, plugin, query);
};

const navigate: typeof Declared.navigate = (
  args,
  { plugin = page.plugin, query, replace = false, keepScroll = false } = {},
) => {
  const to = new URL(address(args, plugin, query), location.href);
  if (keepScroll && plugin === page.plugin && here(to)) {
    update();
  } else if (inside(to)) {
    go(to, replace, keepScroll);
  } else if (replace) {
    location.replace(to);
  } else {
    location.assign(to);
  }
};

const useQuery: typeof Declared.useQuery = () => {
  const text = useContext(Queried);
  return useMemo(() => new URLSearchParams(text), [text]);
};

const pages: typeof Declared.pages = (patterns) => {
  const routes = compiled(patterns);
  return ({ args }): ReactNode => {
    const found = matched(routes, args);
    if (found === undefined) {
      return <Notice text="There is no such page." />;
    }
    const { shown: Shown, params } = found;
    return <Shown args={args} params={params} />;
  };
};

const useLive: typeof Declared.useLive = (source, deps) => {
  const turn = useMemo(() => living(source), [deps.length, ...deps]);
  const latest = useRef(turn);
  useLayoutEffect(() => {
    latest.current = turn;
    return turn.hold();
  }, [turn]);
  const { value, error, watchError } = useSyncExternalStore(turn.start, turn.state);
  const reload = useCallback(() => latest.current.ask(), []);
  return { value, error, watchError, reload };
};

const events: typeof Declared.events = (stream, wanted = () => true) => {
  if (stream.status !== OK) {
    drop(stream);
    throw new Error(`The stream was answered with status ${stream.status}.`);
  }
  return feeding(stream, wanted);
};

const usePlugins: typeof Declared.usePlugins = () => {
  demand("plugins");
  return useSyncExternalStore(subscribe, plugins);
};

const useCommands: typeof Declared.useCommands = (commands) => {
  const slot = useRef<Slot>(undefined);
  useLayoutEffect(() => {
    const own = offer();
    slot.current = own;
    return own.withdraw;
  }, []);
  useLayoutEffect(() => slot.current?.replace(commands), [commands]);
};

export { events, href, navigate, pages, useCommands, useLive, usePlugins, useQuery };
