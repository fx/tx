import { type ReactNode, useEffect, useState } from "react";
import { page } from "./page.ts";

const NEEDED =
  "If this import is from tx:web or React, the web that is running does not offer that name. A newer web may: run tx update, then stop tx web and start it again. If that does not help, the name may be misspelled.";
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

interface Failure {
  readonly modules?: boolean;
  readonly needed: boolean;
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

export const Check = ({ modules = false, needed }: Failure): ReactNode => {
  const [answer, show] = useState<Checked>();
  useEffect(() => {
    checked().then(show);
  }, []);
  if (answer === undefined) {
    return null;
  }
  const { problem, updated } = answer;
  return (
    <>
      {modules && problem !== undefined && <pre className="tx-detail">{described(problem)}</pre>}
      {updated && <p>{UPDATED}</p>}
      {needed && !updated && <p>{NEEDED}</p>}
    </>
  );
};
