import type { ComponentType } from "react";
import { createRoot } from "react-dom/client";
import { Boundary } from "./boundary.tsx";
import { Check } from "./check.tsx";
import { attend, subscribe } from "./events.ts";
import { said } from "./failure.ts";
import { end, renew } from "./life.ts";
import { follow, Queried } from "./links.ts";
import { missing } from "./missing.ts";
import { Notice } from "./notice.tsx";
import { element, page } from "./page.ts";
import { listen } from "./palette.tsx";
import { provide } from "./tx.ts";
import { compare } from "./update.ts";

interface Module {
  readonly default?: ComponentType<{ readonly args: readonly string[] }>;
}

const sheet = (address: string): Promise<void> =>
  new Promise((resolve, reject) => {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = address;
    link.addEventListener("load", () => resolve());
    link.addEventListener("error", () => {
      reject(new Error(`The style sheet ${link.href} cannot be loaded.`));
    });
    document.head.append(link);
  });

const root = createRoot(element("#tx-root"));

const mount = (module: Module): void => {
  if (!("default" in module)) {
    root.render(<Notice text={`${page.plugin} offers modules only, so it has no page to show.`} />);
    return;
  }
  const Face = module.default as Required<Module>["default"];
  follow((args, query) => {
    renew();
    root.render(
      <Boundary args={args}>
        <Queried value={query}>
          <Face args={args} />
        </Queried>
      </Boundary>,
    );
  });
};

provide();
subscribe(compare);
attend();
listen();

try {
  const sheets = page.styles.map(sheet);
  const [module]: [Module, ...unknown[]] = await Promise.all([import(page.module), ...sheets]);
  mount(module);
} catch (error) {
  end();
  const text = said(error);
  root.render(
    <Notice text="This page cannot be loaded." detail={text}>
      <Check modules={true} needed={missing(text)} />
    </Notice>,
  );
}
