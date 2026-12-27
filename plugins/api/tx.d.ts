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
  round?: boolean;
  outline?: boolean | Color;
  click?: string;
  highlight?: boolean;
  hover?: string;
  wheel?: string;
  href?: string;
  focus?: boolean;
}

interface Sizing {
  grow?: boolean;
  width?: number;
  height?: number;
}

interface Padding {
  pad?: number;
  padX?: number;
  padY?: number;
}

type TextNode = Style & Sizing & { type: "text"; text: string };
type RowNode = Style & Sizing & Padding & { type: "row"; gap?: number; children: Node[] };
type ColNode = Style & Sizing & Padding & { type: "col"; gap?: number; children: Node[] };
type BoxNode = Style & Sizing & Padding & { type: "box"; title?: string; children: Node[] };
type LayerNode = Style & Sizing & Padding & { type: "layer"; children: Node[] };
type RuleNode = Style & Sizing & { type: "rule"; vertical?: boolean };
type SpinnerNode = Style & Sizing & { type: "spinner" };

type AssetPath = string;
type ApprovedImageAddress = `https://${string}`;

type ImageNode = Sizing &
  Pick<Style, "highlight" | "href" | "focus"> & { type: "image" } & (
    | { svg: string }
    | { src: AssetPath | ApprovedImageAddress }
  );

interface TextField {
  readonly type: "text";
  readonly name: string;
  readonly message: string;
  readonly initialValue?: string;
}

type SelectOption<T> = {
  readonly value: T;
  readonly fields?: readonly TextField[];
  readonly dialog?: SelectRequest<T> | TextField;
  readonly selected?: boolean;
} & (
  | { readonly label: string; readonly cells?: never }
  | { readonly cells: readonly string[]; readonly label?: never }
);

interface SelectRequest<T> {
  readonly message: string;
  readonly options: readonly SelectOption<T>[];
  readonly headers?: readonly string[];
  readonly filter?: "typed" | "always";
  readonly expand?: "enter" | "tab";
  readonly multiple?: boolean;
}

interface SelectResult<T> {
  readonly value: T;
  readonly values: Readonly<Record<string, string>>;
  readonly selected: readonly T[];
}

interface InputRequest {
  readonly message: string;
  readonly initialValue?: string;
}

type SelectNode<T = unknown> = Sizing & {
  readonly type: "select";
  readonly id: string;
  readonly request: SelectRequest<T>;
  readonly focus?: boolean;
  readonly keyHints?: boolean;
};

type InputNode = Sizing & {
  readonly type: "input";
  readonly id: string;
  readonly request: InputRequest;
  readonly focus?: boolean;
  readonly keyHints?: boolean;
};

interface GridCell {
  readonly text: string;
  readonly variable?: ThemeVariable;
  readonly align?: "start" | "end";
}

type GridRow = readonly (GridCell | string)[];

interface GridContent {
  readonly layout?: "table" | "flow";
  readonly headers?: readonly string[];
  readonly rows: readonly GridRow[];
  readonly empty?: string;
  readonly summary?: string;
}

type GridNode = Sizing & GridContent & { readonly type: "grid" };

type GridRequest = GridContent & { readonly colour?: boolean };

interface GridAction<A> {
  readonly label: string;
  readonly value: A;
}

interface GridSelectRow<T, A> {
  readonly cells: GridRow;
  readonly value: T;
  readonly actions?: readonly GridAction<A>[];
}

interface GridSelectRequest<T, A> {
  readonly message: string;
  readonly headers?: readonly string[];
  readonly rows: readonly GridSelectRow<T, A>[];
}

interface GridSelection<T, A> {
  readonly value: T;
  readonly action?: A;
}

type GridSelectNode<T = unknown, A = unknown> = Sizing & {
  readonly type: "grid-select";
  readonly id: string;
  readonly request: GridSelectRequest<T, A>;
  readonly focus?: boolean;
  readonly keyHints?: boolean;
};

interface GridApi {
  readonly print: (request: GridRequest) => void;
  readonly select: <T, A = never>(
    request: GridSelectRequest<T, A>,
  ) => Promise<GridSelection<T, A> | undefined>;
}

type Node =
  | TextNode
  | RowNode
  | ColNode
  | BoxNode
  | LayerNode
  | RuleNode
  | SpinnerNode
  | ImageNode
  | SelectNode
  | InputNode
  | GridNode
  | GridSelectNode;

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
  | { readonly id: string; readonly type: "cancel" }
  | { readonly id: string; readonly type: "click"; readonly count: number }
  | { readonly id: string; readonly type: "enter" }
  | { readonly id: string; readonly type: "leave" }
  | { readonly id: string; readonly type: "wheel"; readonly rows: number };

interface Screen {
  view: (size: Size) => Node;
  key?: (key: Key) => void;
  event?: (event: NodeEvent) => void;
  open?: (args: readonly string[]) => void;
  paste?: (text: string) => void;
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
  readonly list: (prefix?: string) => Promise<readonly string[]>;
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

interface ListenRequest {
  address: string;
  answer: (request: Incoming) => Answer | Promise<Answer>;
}

interface Incoming {
  readonly method: string;
  readonly url: string;
  readonly headers: Readonly<Record<string, string>>;
  readonly body: AsyncIterableIterator<FetchChunk>;
  readonly wait: () => Promise<"sent" | "left">;
}

interface Answer {
  status?: number;
  headers?: Readonly<Record<string, string | readonly string[]>>;
  body?: string | Uint8Array | AsyncIterable<string | Uint8Array | FetchChunk>;
  gzip?: boolean;
}

interface Listener {
  readonly address: string;
  readonly close: () => void;
  readonly wait: () => Promise<void>;
}

interface ExecRequest {
  program: string;
  args?: readonly string[];
  cwd?: string;
  stdin?: string | Uint8Array;
  attach?: boolean;
}

interface ExecResult {
  readonly status: number | null;
  readonly stdout: string;
  readonly stderr: string;
}

interface SpawnRequest {
  program: string;
  args?: readonly string[];
  cwd?: string;
}

interface Spawned {
  readonly write: (data: string | Uint8Array) => Promise<void>;
  readonly close: () => void;
  readonly kill: () => void;
  readonly wait: () => Promise<ExecResult>;
}

interface WavRequest {
  format: "wav";
  data?: Uint8Array;
}

interface PcmRequest {
  format: "pcm";
  encoding: "s16le" | "f32le";
  rate: number;
  channels: number;
  data?: Uint8Array;
}

type AudioRequest = WavRequest | PcmRequest;

interface Playback {
  readonly write: (bytes: Uint8Array) => Promise<void>;
  readonly close: () => void;
  readonly stop: () => void;
  readonly wait: () => Promise<"ended" | "stopped">;
}

interface Audio {
  readonly play: (request: AudioRequest) => Promise<Playback>;
}

interface PluginInfo {
  readonly name: string;
  readonly marketplace: string;
  readonly description?: string;
  readonly entry: boolean;
}

interface Plugins {
  readonly list: () => Promise<readonly PluginInfo[]>;
  readonly open: (name: string) => void;
}

interface BlockedPlugin {
  readonly plugin: string;
  readonly problem: string;
}

interface WithheldWeb {
  readonly plugin: string;
  readonly problem?: string;
}

interface InstalledMarketplace {
  readonly name: string;
  readonly live: boolean;
  readonly commit?: string;
  readonly manifest?: unknown;
  readonly withheld: readonly string[];
  readonly blocked: readonly BlockedPlugin[];
  readonly withheldWeb: readonly WithheldWeb[];
  readonly problem?: string;
}

interface MarketplaceFile {
  marketplace: string;
  path: string;
  commit?: string;
}

type Position = Readonly<Partial<Record<"line" | "column", number>>>;
type ModuleImport = Position & { readonly specifier: string; readonly dynamic: boolean };
type BrowserModule = Readonly<{ code: string; imports: readonly ModuleImport[] }>;
type ModuleProblem = Position & { readonly problem: string; readonly file: string };
type MarketplaceUpdate = Readonly<{ commit: string; moved: boolean; detail?: string }>;

interface Marketplaces {
  readonly list: () => Promise<readonly InstalledMarketplace[]>;
  readonly read: (file: MarketplaceFile) => Promise<Uint8Array>;
  readonly module: (file: MarketplaceFile) => Promise<BrowserModule | ModuleProblem>;
  readonly update: (marketplace: string) => Promise<MarketplaceUpdate>;
}

interface Clipboard {
  readonly write: (text: string) => void;
}

interface Caller {
  readonly marketplace: string;
  readonly plugin: string;
}

interface Call {
  readonly caller: Caller;
}

type Provided = Readonly<Record<string, (call: Call, ...args: never[]) => unknown>>;

interface Tx {
  readonly version: string;
  readonly mount: (screen: Screen) => void;
  readonly command: (run: Command) => void;
  readonly provide: (functions: Provided) => void;
  readonly stopping: (handler: () => void | Promise<void>) => void;
  readonly use: <T>(provider: string) => T;
  readonly select: <T>(request: SelectRequest<T>) => Promise<SelectResult<T> | undefined>;
  readonly input: (request: InputRequest) => Promise<string | undefined>;
  readonly grid: GridApi;
  readonly clipboard: Clipboard;
  readonly browse: (url: string) => void;
  readonly storage: Storage;
  readonly fetch: Fetch;
  readonly listen: (request: ListenRequest) => Promise<Listener>;
  readonly exec: (request: ExecRequest) => Promise<ExecResult>;
  readonly spawn: (request: SpawnRequest) => Promise<Spawned>;
  readonly audio: Audio;
  readonly plugins: Plugins;
  readonly marketplaces: Marketplaces;
  readonly sleep: (ms: number) => Promise<void>;
}

declare const tx: Tx;
