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

export const compare = (catalog: readonly Entry[]): void => {
  const stale = page.shown.some(({ name, face }) => {
    const now = catalog.find((entry) => entry.name === name)?.face;
    return JSON.stringify(now) !== JSON.stringify(face);
  });
  if (!stale) {
    notice.remove();
  } else if (!notice.isConnected) {
    document.body.append(notice);
  }
};
