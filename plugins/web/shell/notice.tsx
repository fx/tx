import type { ReactNode } from "react";

interface Said {
  readonly text: string;
  readonly detail?: string;
  readonly children?: ReactNode;
}

export const Notice = ({ text, detail = "", children }: Said): ReactNode => (
  <div className="tx-notice" role="alert">
    <p>{text}</p>
    {detail !== "" && <pre className="tx-detail">{detail}</pre>}
    {children}
  </div>
);
