interface PluginInfo {
  readonly name: string;
  readonly marketplace: string;
  readonly description?: string;
  readonly entry: boolean;
}

interface FetchRequest {
  url: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string | Uint8Array;
  stream?: boolean;
  origins?: readonly string[];
}

interface FetchResponse {
  readonly status: number;
  readonly headers: Readonly<Record<string, string>>;
  readonly bytes: Uint8Array;
  readonly text: string;
}

interface FetchChunk {
  readonly bytes: Uint8Array;
  readonly text: string;
}

interface FetchStream {
  readonly status: number;
  readonly headers: Readonly<Record<string, string>>;
  readonly body: AsyncIterableIterator<FetchChunk>;
  readonly close: () => void;
}

interface Fetch {
  (request: FetchRequest & { stream: true }): Promise<FetchStream>;
  (request: FetchRequest & { stream?: false }): Promise<FetchResponse>;
  (request: FetchRequest): Promise<FetchResponse | FetchStream>;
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
  readonly fetch: Fetch;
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

  export type Query = Iterable<readonly [name: string, value: string]>;

  export function href(args: Args, to?: string | { plugin?: string; query?: Query }): string;

  export function navigate(
    args: Args,
    options?: { plugin?: string; query?: Query; replace?: boolean; keepScroll?: boolean },
  ): void;

  export function useQuery(): URLSearchParams;

  export function pages(
    routes: Readonly<Record<string, ComponentType<Routed>>>,
  ): ComponentType<{ readonly args: Args }>;

  export interface Watched {
    readonly body: AsyncIterable<unknown>;
    readonly close: () => void;
  }

  export interface Live<T> {
    readonly value: T | undefined;
    readonly error: unknown;
    readonly watchError: unknown;
    readonly reload: () => void;
  }

  export function useLive<T>(
    source: {
      readonly load: () => Promise<T>;
      readonly watch?: () => Promise<Watched>;
      readonly watchFirst?: boolean;
    },
    deps: readonly unknown[],
  ): Live<T>;

  export interface ServerEvent {
    readonly type: string;
    readonly data: string;
  }

  export interface Events extends Watched {
    readonly body: AsyncIterable<ServerEvent>;
  }

  export function events(stream: FetchStream, wanted?: (event: ServerEvent) => boolean): Events;

  export interface Plugin extends PluginInfo {
    readonly face: boolean;
  }

  export interface Command {
    readonly name: string;
    readonly run: () => void;
  }

  export function usePlugins(): readonly Plugin[];

  export function useCommands(commands: readonly Command[]): void;
}
