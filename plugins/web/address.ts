import { parts } from "./shell/path.ts";

type Address =
  | { readonly kind: "start" }
  | { readonly kind: "face"; readonly plugin: string }
  | {
      readonly kind: "file";
      readonly marketplace: string;
      readonly revision: string;
      readonly path: string;
    }
  | { readonly kind: "check" | "fetch"; readonly plugin: string }
  | { readonly kind: "hook"; readonly marketplace: string }
  | { readonly kind: "events" }
  | { readonly kind: "shell"; readonly revision: string; readonly path: string }
  | { readonly kind: "malformed" }
  | { readonly kind: "unknown" };

const HIDDEN = /^\.|^$|[/\\\0]/u;

const decoded = (path: string): readonly string[] | undefined => {
  try {
    return parts(path);
  } catch {
    return undefined;
  }
};

const own = ([kind, ...rest]: readonly string[]): Address => {
  if (kind === "shell") {
    const [revision = "", ...path] = rest;
    return { kind, revision, path: path.join("/") };
  }
  if ((kind === "check" || kind === "fetch") && rest.length === 1) {
    const [plugin = ""] = rest;
    return { kind, plugin };
  }
  if (kind === "hook" && rest.length === 1) {
    const [marketplace = ""] = rest;
    return { kind, marketplace };
  }
  if (kind === "events" && rest.length === 0) {
    return { kind };
  }
  const [marketplace = "", revision = "", ...path] = rest;
  if (kind !== "m" || path.length === 0 || path.some((part) => HIDDEN.test(part))) {
    return { kind: "unknown" };
  }
  return { kind: "file", marketplace, revision, path: path.join("/") };
};

export const read = (url: string): Address => {
  const [path = ""] = url.split("?", 1);
  if (path === "" || path === "/") {
    return { kind: "start" };
  }
  const found = decoded(path);
  if (found === undefined) {
    return { kind: "malformed" };
  }
  const [plugin = "", ...rest] = found;
  if (plugin === "-") {
    return own(rest);
  }
  return { kind: "face", plugin };
};
