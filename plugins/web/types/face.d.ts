interface PluginInfo {
  readonly name: string;
  readonly marketplace: string;
  readonly description?: string;
  readonly entry: boolean;
}

interface Tx {
  readonly version: string;
  readonly clipboard: { readonly write: (text: string) => void };
  readonly browse: (url: string) => void;
  readonly storage: {
    readonly read: (key: string) => Promise<unknown>;
    readonly write: (key: string, value: unknown) => Promise<void>;
    readonly remove: (key: string) => Promise<void>;
    readonly list: (prefix?: string) => Promise<readonly string[]>;
  };
  readonly plugins: {
    readonly list: () => Promise<readonly PluginInfo[]>;
    readonly open: (name: string) => void;
  };
  readonly sleep: (ms: number) => Promise<void>;
}

declare const tx: Tx;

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
