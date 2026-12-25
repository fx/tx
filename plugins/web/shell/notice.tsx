import type { ReactNode } from "react";

interface Said {
  readonly text: string;
  readonly detail?: string;
}

export const Notice = ({ text, detail = "" }: Said): ReactNode => (
  <div className="tx-notice" role="alert">
    <p>{text}</p>
    {detail !== "" && <pre className="tx-detail">{detail}</pre>}
  </div>
);
