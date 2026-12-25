import { href, navigate, type Plugin, usePlugins } from "tx:web";
import {
  type ChangeEvent,
  type KeyboardEvent,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { others } from "../list.ts";

const SPACE = /\p{White_Space}+/u;
const TITLE = "Plugins";
const LABEL = "Find a plugin";
const NONE = "no match";
const ALONE = "No other plugin with a face is installed.";
const ADD = "tx marketplace add <source>";
const ADDS = " adds plugins. This page then lists them.";
const STEPS = new Map([
  ["ArrowDown", 1],
  ["ArrowUp", -1],
]);

interface Active {
  readonly active: Plugin | undefined;
  readonly first: () => void;
  readonly move: (by: number) => void;
}

const narrowed = (plugins: readonly Plugin[], text: string): readonly Plugin[] => {
  const terms = text.toLowerCase().split(SPACE);
  return plugins.filter(({ name, description = "" }) => {
    const cells = [name.toLowerCase(), description.toLowerCase()];
    return terms.every((term) => cells.some((cell) => cell.includes(term)));
  });
};

const focused = (element: HTMLElement | null): void => element?.focus();

const useActive = (plugins: readonly Plugin[]): Active => {
  const [held, hold] = useState<string>();
  const at = Math.max(
    0,
    plugins.findIndex(({ name }) => name === held),
  );
  const active = plugins[at];
  if (active?.name !== held) {
    hold(active?.name);
  }
  return {
    active,
    first: () => hold(undefined),
    move: (by) => hold(plugins[at + by]?.name ?? held),
  };
};

const Link = ({
  plugin: { name, description },
  active,
}: {
  readonly plugin: Plugin;
  readonly active: boolean;
}): ReactNode => {
  const link = useRef<HTMLAnchorElement>(null);
  useLayoutEffect(() => {
    if (active) {
      link.current?.scrollIntoView({ block: "nearest" });
    }
  }, [active]);
  return (
    <li>
      <a className="launcher-link" href={href([], name)} aria-current={active} ref={link}>
        <span>{name}</span>
        <span className="launcher-description">{description}</span>
      </a>
    </li>
  );
};

const List = ({ plugins }: { readonly plugins: readonly Plugin[] }): ReactNode => {
  const [text, setText] = useState("");
  const shown = narrowed(plugins, text);
  const { active, first, move } = useActive(shown);
  const typed = ({ target }: ChangeEvent<HTMLInputElement>): void => {
    setText(target.value);
    first();
  };
  const pressed = (event: KeyboardEvent): void => {
    const step = STEPS.get(event.key);
    if (event.nativeEvent.isComposing) {
      return;
    }
    if (step !== undefined) {
      event.preventDefault();
      move(step);
    } else if (event.key === "Enter" && !event.repeat && active !== undefined) {
      navigate([], { plugin: active.name });
    }
  };
  return (
    <>
      <input
        className="launcher-filter"
        aria-label={LABEL}
        placeholder={LABEL}
        autoComplete="off"
        spellCheck={false}
        ref={focused}
        value={text}
        onChange={typed}
        onKeyDown={pressed}
      />
      <ul className="launcher-list">
        {shown.map((plugin) => (
          <Link key={plugin.name} plugin={plugin} active={plugin === active} />
        ))}
      </ul>
      {active === undefined && <p role="status">{NONE}</p>}
    </>
  );
};

const Launcher = (): ReactNode => {
  const plugins = others(usePlugins(), "face");
  return (
    <main className="launcher">
      <h1 className="launcher-title">{TITLE}</h1>
      {plugins.length > 0 && <List plugins={plugins} />}
      {plugins.length === 0 && (
        <>
          <p>{ALONE}</p>
          <p>
            <code>{ADD}</code>
            {ADDS}
          </p>
        </>
      )}
    </main>
  );
};

export default Launcher;
