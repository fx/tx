declare module "tx:web" {
  import type { ComponentType } from "react";

  export type Args = readonly string[];

  export interface Routed {
    readonly args: Args;
    readonly params: Readonly<Record<string, string>>;
  }

  export function href(args: Args, plugin?: string): string;

  export function navigate(args: Args, options?: { plugin?: string; replace?: boolean }): void;

  export function pages(
    routes: Readonly<Record<string, ComponentType<Routed>>>,
  ): ComponentType<{ readonly args: Args }>;
}
