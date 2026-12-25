type Address =
  | { readonly kind: "start" }
  | { readonly kind: "face"; readonly plugin: string }
  | {
      readonly kind: "file";
      readonly marketplace: string;
      readonly revision: string;
      readonly path: string;
    }
  | { readonly kind: "shell"; readonly revision: string; readonly path: string }
  | { readonly kind: "malformed" }
  | { readonly kind: "unknown" };

const HIDDEN = /^\.|^$|[/\\\0]/u;

const decoded = (parts: readonly string[]): readonly string[] | undefined => {
  try {
    return parts.map(decodeURIComponent);
  } catch {
    return undefined;
  }
};

const own = ([kind, ...parts]: readonly string[]): Address => {
  if (kind === "shell") {
    const [revision = "", ...path] = parts;
    return { kind, revision, path: path.join("/") };
  }
  const [marketplace = "", revision = "", ...path] = parts;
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
  const parts = decoded(path.split("/").slice(1));
  if (parts === undefined) {
    return { kind: "malformed" };
  }
  const [plugin = "", ...rest] = parts;
  if (plugin === "-") {
    return own(rest);
  }
  return { kind: "face", plugin };
};
