const OWN = "launcher";

interface Named {
  readonly name: string;
}

export const others = <Part extends string, One extends Named & Readonly<Record<Part, boolean>>>(
  installed: readonly One[],
  part: Part,
): readonly One[] => installed.filter((plugin) => plugin.name !== OWN && plugin[part]);
