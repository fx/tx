import type * as Declared from "tx:web";
import {
  type ReactNode,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";
import { go, inside } from "./links.ts";
import { living } from "./live.ts";
import { Notice } from "./notice.tsx";
import { page } from "./page.ts";
import { address } from "./path.ts";
import { compiled, matched } from "./routes.ts";

const href: typeof Declared.href = (args, plugin = page.plugin) => address(args, plugin);

const navigate: typeof Declared.navigate = (args, { plugin, replace = false } = {}) => {
  const to = new URL(href(args, plugin), location.href);
  if (inside(to)) {
    go(to, replace);
  } else if (replace) {
    location.replace(to);
  } else {
    location.assign(to);
  }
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

const idle = (): void => undefined;

const useLive: typeof Declared.useLive = (source, deps) => {
  const turn = useMemo(() => living(source), deps);
  const latest = useRef(idle);
  useLayoutEffect(() => {
    latest.current = turn.ask;
    return () => {
      latest.current = idle;
    };
  }, [turn]);
  const { value, error } = useSyncExternalStore(turn.start, turn.state);
  const reload = useCallback(() => latest.current(), []);
  return { value, error, reload };
};

export { href, navigate, pages, useLive };
