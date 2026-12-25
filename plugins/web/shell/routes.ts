interface Route<Shown> {
  readonly pattern: string;
  readonly parts: readonly string[];
  readonly shape: string;
  readonly shown: Shown;
}

interface Matched<Shown> {
  readonly shown: Shown;
  readonly params: Readonly<Record<string, string>>;
}

const named = (part: string): boolean => part.length > 1 && part.startsWith(":");

const split = (pattern: string): readonly string[] => {
  if (pattern === "") {
    return [];
  }
  return pattern.split("/");
};

const shaped = (part: string): string => {
  if (named(part)) {
    return "1";
  }
  return `0${part}`;
};

const route = <Shown>([pattern, shown]: readonly [string, Shown]): Route<Shown> => {
  const parts = split(pattern);
  const names = parts.filter(named);
  if (new Set(names).size < names.length) {
    throw new TypeError(`pages: the pattern "${pattern}" uses a name twice`);
  }
  return { pattern, parts, shape: parts.map(shaped).join("/"), shown };
};

const fixedFirst = (one: Route<unknown>, other: Route<unknown>): number =>
  Number(one.shape > other.shape) - Number(one.shape < other.shape);

const compiled = <Shown>(patterns: Readonly<Record<string, Shown>>): readonly Route<Shown>[] => {
  const routes = Object.entries(patterns).map(route);
  const shapes = new Map<string, string>();
  for (const { pattern, shape } of routes) {
    const other = shapes.get(shape);
    if (other !== undefined) {
      throw new TypeError(`pages: "${other}" and "${pattern}" match the same arguments`);
    }
    shapes.set(shape, pattern);
  }
  return routes.sort(fixedFirst);
};

const matches = (parts: readonly string[], args: readonly string[]): boolean =>
  parts.length === args.length && parts.every((part, index) => named(part) || part === args[index]);

const matched = <Shown>(
  routes: readonly Route<Shown>[],
  args: readonly string[],
): Matched<Shown> | undefined => {
  const found = routes.find((candidate) => matches(candidate.parts, args));
  if (found === undefined) {
    return undefined;
  }
  const { parts, shown } = found;
  const params = parts.flatMap((part, index) => {
    if (named(part)) {
      return [[part.slice(1), args[index] ?? ""] as const];
    }
    return [];
  });
  return { shown, params: Object.fromEntries(params) };
};

export { compiled, matched };
