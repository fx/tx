import { createContext } from "react";
import { flushSync } from "react-dom";
import { page } from "./page.ts";
import { addressed } from "./path.ts";

const FRAGMENT = /#.*$/su;

type Place = Pick<Location, "origin" | "pathname" | "href">;
type Show = (args: readonly string[], query: string) => void;

interface Current {
  shown: string;
  show: Show;
  click?: MouseEvent | undefined;
  link?: HTMLAnchorElement | undefined;
}

const place: Current = { shown: "", show: () => undefined };

const Queried = createContext("");

const located = ({ href }: Place): string => href.replace(FRAGMENT, "");

const here = (to: Place): boolean => located(to) === located(location);

const inside = (to: Place): boolean => {
  if (to.origin !== location.origin || here(to)) {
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
    flushSync(() => place.show(addressed(location.pathname).args, location.search));
  }
};

const arrive = (): void => {
  update();
  scrollTo({ top: 0, left: 0, behavior: "instant" });
};

const go = (to: Place, replace: boolean, keepScroll: boolean): void => {
  if (replace) {
    history.replaceState(null, "", to.href);
  } else {
    history.pushState(null, "", to.href);
  }
  if (keepScroll) {
    update();
  } else {
    arrive();
  }
};

const remember = (event: MouseEvent): void => {
  place.click = event;
  place.link = event.composedPath().find((target) => target instanceof HTMLAnchorElement);
};

const plain = (event: MouseEvent): boolean =>
  event.eventPhase === Event.NONE &&
  !(
    event.defaultPrevented ||
    event.button !== 0 ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey
  );

const own = (link: HTMLAnchorElement): boolean =>
  !(link.hasAttribute("target") || link.hasAttribute("download")) && inside(link);

const navigated = (event: NavigateEvent): void => {
  const { click, link } = place;
  place.click = undefined;
  if (
    click !== undefined &&
    link !== undefined &&
    event.canIntercept &&
    !event.defaultPrevented &&
    !event.destination.sameDocument &&
    event.destination.url === link.href &&
    plain(click) &&
    own(link)
  ) {
    event.intercept({
      focusReset: "manual",
      scroll: "manual",
      handler: () => Promise.resolve(arrive()),
    });
  }
};

const follow = (show: Show): void => {
  place.shown = "";
  place.show = show;
  update();
  addEventListener("popstate", update);
  if ("navigation" in globalThis) {
    addEventListener("click", remember, { capture: true });
    navigation.addEventListener("navigate", navigated);
  }
};

export { follow, go, here, inside, Queried, update };
