import { flushSync } from "react-dom";
import { page } from "./page.ts";
import { addressed } from "./path.ts";

type Place = Pick<Location, "origin" | "pathname" | "search" | "hash">;
type Show = (args: readonly string[]) => void;

const place: { shown: string; show: Show } = { shown: "", show: () => undefined };

const located = ({ pathname, search }: Place): string => `${pathname}${search}`;

const inside = (to: Place): boolean => {
  if (to.origin !== location.origin || located(to) === located(location)) {
    return false;
  }
  try {
    return addressed(to.pathname).plugin === page.plugin;
  } catch {
    return false;
  }
};

const update = (): void => {
  if (located(location) !== place.shown) {
    place.shown = located(location);
    flushSync(() => place.show(addressed(location.pathname).args));
  }
};

const go = (to: Place, replace: boolean): void => {
  const address = `${located(to)}${to.hash}`;
  if (replace) {
    history.replaceState(null, "", address);
  } else {
    history.pushState(null, "", address);
  }
  update();
  scrollTo({ top: 0, left: 0, behavior: "instant" });
};

const plain = (event: MouseEvent): boolean =>
  !(
    event.defaultPrevented ||
    event.button !== 0 ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey
  );

const clicked = (event: MouseEvent): void => {
  const link = event.composedPath().find((target) => target instanceof HTMLAnchorElement);
  if (
    link !== undefined &&
    plain(event) &&
    !link.hasAttribute("target") &&
    !link.hasAttribute("download") &&
    inside(link)
  ) {
    event.preventDefault();
    go(link, false);
  }
};

const follow = (show: Show): void => {
  place.shown = "";
  place.show = show;
  update();
  document.addEventListener("click", clicked);
  addEventListener("popstate", update);
};

export { follow, go, inside };
