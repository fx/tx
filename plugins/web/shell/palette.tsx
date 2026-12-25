import type { Plugin } from "tx:web";
import {
  type ChangeEvent,
  type KeyboardEvent as Pressed,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { attending, latest } from "./commands.ts";
import { subscribe } from "./events.ts";
import { plugins } from "./plugins.ts";
import { remembered } from "./selection.ts";
import { navigate } from "./web.tsx";

const KEY = /^k$/iu;
const SPACE = /\p{White_Space}+/u;
const KINDS = ["keydown", "keypress", "keyup"] as const;
const LABEL = "Find a command or a plugin";
const NONE = "no match";
const STEPS = new Map([
  ["ArrowDown", 1],
  ["ArrowUp", -1],
]);

interface Row {
  readonly key: string;
  readonly name: string;
  readonly description?: string;
  readonly run: () => void;
}

interface Active {
  readonly active: Row | undefined;
  readonly first: () => void;
  readonly move: (by: number) => void;
}

interface Shown {
  readonly row: Row;
  readonly active: boolean;
  readonly choose: (row: Row) => void;
}

const narrowed = (rows: readonly Row[], text: string): readonly Row[] => {
  const terms = text.toLowerCase().split(SPACE);
  return rows.filter(({ name, description = "" }) => {
    const cells = [name.toLowerCase(), description.toLowerCase()];
    return terms.every((term) => cells.some((cell) => cell.includes(term)));
  });
};

const useActive = (rows: readonly Row[]): Active => {
  const [held, hold] = useState<string>();
  const at = Math.max(
    0,
    rows.findIndex(({ key }) => key === held),
  );
  const active = rows[at];
  if (active?.key !== held) {
    hold(active?.key);
  }
  return {
    active,
    first: () => hold(undefined),
    move: (by) => hold(rows[at + by]?.key ?? held),
  };
};

const Choice = ({ row, active, choose }: Shown): ReactNode => {
  const button = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (active) {
      button.current?.scrollIntoView({ block: "nearest" });
    }
  }, [active]);
  return (
    <li className="tx-row">
      <button
        type="button"
        tabIndex={-1}
        className="tx-choice"
        aria-current={active}
        ref={button}
        onClick={() => choose(row)}
      >
        <span className="tx-name">{row.name}</span>
        <span className="tx-description">{row.description}</span>
      </button>
    </li>
  );
};

const faces = (installed: readonly Plugin[]): readonly Row[] =>
  installed
    .filter(({ face }) => face)
    .map((plugin) => ({
      ...plugin,
      key: `plugin ${plugin.name}`,
      run: () => navigate([], { plugin: plugin.name }),
    }));

const listed = (): readonly Row[] => [...latest(), ...faces(plugins())];

const Palette = ({ close }: { readonly close: () => void }): ReactNode => {
  useSyncExternalStore(attending, latest);
  useSyncExternalStore(subscribe, plugins);
  const [text, setText] = useState("");
  const rows = narrowed(listed(), text);
  const { active, first, move } = useActive(rows);
  const choose = (row: Row | undefined): void => {
    if (row !== undefined) {
      close();
      listed()
        .find(({ key }) => key === row.key)
        ?.run();
    }
  };
  const typed = ({ target }: ChangeEvent<HTMLInputElement>): void => {
    setText(target.value);
    first();
  };
  const pressed = (event: Pressed): void => {
    const step = STEPS.get(event.key);
    if (event.nativeEvent.isComposing) {
      return;
    }
    if (step !== undefined) {
      event.preventDefault();
      move(step);
    } else if (event.key === "Enter") {
      event.preventDefault();
      choose(active);
    }
  };
  return (
    <>
      <input
        className="tx-filter"
        aria-label={LABEL}
        placeholder={LABEL}
        autoComplete="off"
        spellCheck={false}
        value={text}
        onChange={typed}
        onKeyDown={pressed}
      />
      <ul className="tx-choices">
        {rows.map((row) => (
          <Choice key={row.key} row={row} active={row === active} choose={choose} />
        ))}
      </ul>
      {active === undefined && (
        <p className="tx-unmatched" role="status">
          {NONE}
        </p>
      )}
    </>
  );
};

let current: HTMLDialogElement | undefined;
const held = new Set<string>();

const modal = (): boolean => current?.matches(":modal") === true;

const asks = ({ key, altKey, ctrlKey, metaKey, shiftKey }: KeyboardEvent): boolean =>
  KEY.test(key) && ctrlKey !== metaKey && !altKey && !shiftKey;

const kept = (event: KeyboardEvent): void => {
  event.stopPropagation();
  if (asks(event)) {
    event.preventDefault();
  }
};

const withheld = (event: KeyboardEvent): void => {
  const { type, code, repeat } = event;
  const open = modal();
  const down = type === "keydown";
  if (open && down) {
    held.add(code);
  } else if (held.has(code)) {
    if (!open && (repeat || !down)) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
    if (!repeat) {
      held.delete(code);
    }
  }
};

const focused = (event: MouseEvent): void => {
  if (!(event.target instanceof HTMLInputElement)) {
    event.preventDefault();
  }
};

const show = (): void => {
  const dialog = document.createElement("dialog");
  const root = createRoot(dialog);
  const restore = remembered();
  const close = (): void => {
    dialog.close();
    restore();
  };
  dialog.className = "tx-palette";
  dialog.ariaLabel = "Palette";
  dialog.addEventListener("mousedown", focused);
  for (const kind of KINDS) {
    dialog.addEventListener(kind, kept);
  }
  dialog.addEventListener("close", () => {
    restore();
    root.unmount();
    dialog.remove();
  });
  flushSync(() => root.render(<Palette close={close} />));
  document.body.append(dialog);
  dialog.showModal();
  current = dialog;
};

const look = (event: KeyboardEvent): void => {
  if (!event.defaultPrevented && asks(event)) {
    event.preventDefault();
    if (!modal()) {
      show();
    }
  }
};

export const listen = (): void => {
  addEventListener(
    "keydown",
    () => {
      removeEventListener("keydown", look);
      addEventListener("keydown", look);
    },
    { capture: true },
  );
  addEventListener("keydown", withheld, { capture: true });
  addEventListener("keyup", withheld, { capture: true });
};
