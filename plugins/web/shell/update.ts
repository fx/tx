import { known } from "./events.ts";
import { page } from "./page.ts";
import type { Entry } from "./wire.ts";

const notice = document.createElement("div");
const button = document.createElement("button");

notice.className = "tx-update";
notice.role = "status";
button.type = "button";
button.textContent = "Load again";
button.addEventListener("click", () => location.reload());
notice.append("This page was updated. ", button);

const served = (name: string, catalog: readonly Entry[]): string =>
  JSON.stringify(catalog.find((entry) => entry.name === name)?.face ?? null);

export const compare = (): void => {
  const stale = page.shown.some((name) => served(name, known()) !== served(name, page.catalog));
  if (!stale) {
    notice.remove();
  } else if (!notice.isConnected) {
    document.body.append(notice);
  }
};
