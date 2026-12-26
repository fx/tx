import { Component, type ErrorInfo, type ReactNode } from "react";
import { Check } from "./check.tsx";
import { said } from "./failure.ts";
import { end } from "./life.ts";
import { missing } from "./missing.ts";
import { Notice } from "./notice.tsx";

interface Given {
  readonly args: readonly string[];
  readonly children: ReactNode;
}

interface Failed {
  readonly at?: readonly string[];
  readonly detail: string;
  readonly needed: boolean;
}

export class Boundary extends Component<Given, Failed> {
  override state: Failed = { detail: "", needed: false };

  override componentDidCatch(error: unknown, { componentStack }: ErrorInfo): void {
    end();
    const text = said(error);
    this.setState({
      at: this.props.args,
      detail: `${text}\n${componentStack ?? ""}`,
      needed: missing(text),
    });
  }

  override render(): ReactNode {
    const { at, detail, needed } = this.state;
    const { args, children } = this.props;
    if (at === args) {
      return (
        <Notice text="This page failed while it was drawn." detail={detail}>
          <Check needed={needed} />
        </Notice>
      );
    }
    return children;
  }
}
