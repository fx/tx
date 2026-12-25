import { Component, type ErrorInfo, type ReactNode } from "react";
import { Check } from "./check.tsx";
import { said } from "./failure.ts";
import { end } from "./life.ts";
import { Notice } from "./notice.tsx";

interface Given {
  readonly args: readonly string[];
  readonly children: ReactNode;
}

interface Failed {
  readonly at?: readonly string[];
  readonly detail: string;
}

export class Boundary extends Component<Given, Failed> {
  override state: Failed = { detail: "" };

  override componentDidCatch(error: unknown, { componentStack }: ErrorInfo): void {
    end();
    this.setState({ at: this.props.args, detail: `${said(error)}\n${componentStack ?? ""}` });
  }

  override render(): ReactNode {
    const { at, detail } = this.state;
    const { args, children } = this.props;
    if (at === args) {
      return (
        <Notice text="This page failed while it was drawn." detail={detail}>
          <Check />
        </Notice>
      );
    }
    return children;
  }
}
