interface Size {
  readonly columns: number;
  readonly rows: number;
}

type Color = string;

type ThemeVariable =
  | "chrome"
  | "content"
  | "cursor"
  | "marker"
  | "muted"
  | "strong"
  | "positive"
  | "caution"
  | "danger";

interface Style {
  variable?: ThemeVariable;
  fg?: Color;
  bg?: Color;
  bold?: boolean;
}

interface Sizing {
  grow?: boolean;
  width?: number;
  height?: number;
}

interface TextNode extends Style, Sizing {
  type: "text";
  text: string;
}

interface RowNode extends Style, Sizing {
  type: "row";
  gap?: number;
  children: Node[];
}

interface ColNode extends Style, Sizing {
  type: "col";
  gap?: number;
  children: Node[];
}

interface BoxNode extends Style, Sizing {
  type: "box";
  title?: string;
  children: Node[];
}

type ImageNode = Sizing & { type: "image"; width: number; height: number } & (
    | { svg: string }
    | { src: string }
  );

type Node = TextNode | RowNode | ColNode | BoxNode | ImageNode;

interface Key {
  key: string;
  char?: string;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
}

type NodeEvent =
  | { readonly id: string; readonly type: "submit"; readonly result: unknown }
  | { readonly id: string; readonly type: "cancel" };

interface Screen {
  view: (size: Size) => Node;
  key?: (key: Key) => void;
  event?: (event: NodeEvent) => void;
  open?: (args: readonly string[]) => void;
}

interface Terminal {
  readonly stdin: boolean;
  readonly stdout: boolean;
  readonly stderr: boolean;
  readonly columns?: number;
}

interface Invocation {
  readonly args: readonly string[];
  readonly cwd: string;
  readonly terminal: Terminal;
  read: () => Promise<string | undefined>;
  out: (text: string) => void;
  err: (text: string) => void;
  open: (args?: readonly string[]) => void;
}

type Command = (invocation: Invocation) => number | void | Promise<number | void>;

interface Storage {
  readonly read: (key: string) => Promise<unknown>;
  readonly write: (key: string, value: unknown) => Promise<void>;
  readonly remove: (key: string) => Promise<void>;
}

interface FetchRequest {
  url: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string | Uint8Array;
}

interface FetchResponse {
  readonly status: number;
  readonly headers: Readonly<Record<string, string>>;
  readonly bytes: Uint8Array;
  readonly text: string;
}

interface ExecRequest {
  program: string;
  args?: readonly string[];
  cwd?: string;
  stdin?: string;
  attach?: boolean;
}

interface ExecResult {
  readonly status: number | null;
  readonly stdout: string;
  readonly stderr: string;
}

interface PluginInfo {
  readonly name: string;
  readonly marketplace: string;
  readonly description?: string;
}

interface Plugins {
  readonly list: () => Promise<readonly PluginInfo[]>;
  readonly open: (name: string) => void;
}

interface Clipboard {
  readonly write: (text: string) => void;
}

interface Tx {
  readonly version: string;
  readonly mount: (screen: Screen) => void;
  readonly command: (run: Command) => void;
  readonly clipboard: Clipboard;
  readonly storage: Storage;
  readonly fetch: (request: FetchRequest) => Promise<FetchResponse>;
  readonly exec: (request: ExecRequest) => Promise<ExecResult>;
  readonly plugins: Plugins;
}

declare const tx: Tx;
