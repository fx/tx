import { type ReactNode, useEffect, useState } from "react";
import { page } from "./page.ts";

const UPDATED = "web was updated. Stop tx web and start it again.";

interface Problem {
  readonly problem: string;
  readonly marketplace?: string;
  readonly file?: string;
  readonly line?: number;
  readonly column?: number;
}

interface Checked {
  readonly problem?: Problem;
  readonly updated: boolean;
}

const checked = async (): Promise<Checked> => {
  try {
    const answer = await fetch(`/-/check/${page.plugin}`);
    return (await answer.json()) as Checked;
  } catch {
    return { updated: false };
  }
};

const described = ({ problem, marketplace, file, line, column }: Problem): string => {
  if (file === undefined) {
    return problem;
  }
  const place = [file, line, column].filter((part) => part !== undefined).join(":");
  return `${place} in ${marketplace}: ${problem}`;
};

export const Check = ({ modules = false }: { readonly modules?: boolean }): ReactNode => {
  const [{ problem, updated }, show] = useState<Checked>({ updated: false });
  useEffect(() => {
    checked().then(show);
  }, []);
  return (
    <>
      {modules && problem !== undefined && <pre className="tx-detail">{described(problem)}</pre>}
      {updated && <p>{UPDATED}</p>}
    </>
  );
};
