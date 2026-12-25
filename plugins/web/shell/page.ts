import type { Entry } from "./wire.ts";

interface Page {
  readonly marketplace: string;
  readonly plugin: string;
  readonly module: string;
  readonly version: string;
  readonly capabilities: readonly string[];
  readonly styles: readonly string[];
  readonly shown: readonly string[];
  readonly catalog: readonly Entry[];
}

const element = (selector: string): Element => {
  const found = document.querySelector(selector);
  if (found === null) {
    throw new Error(`the page has no ${selector}`);
  }
  return found;
};

const page = JSON.parse(element("#tx-page").textContent) as Page;

export { element, page };
