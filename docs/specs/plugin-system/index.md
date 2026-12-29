# Plugin System

## Overview

A plugin is TypeScript source that the host loads, strips of its types, and runs in isolation. A plugin offers a screen, a headless command, a capability for other plugins to use, or any combination, through one global API. It may also name a module for web pages, which the host never runs and which can do whatever its page allows. The code the host runs starts with no access to anything outside itself and gains access only through what its marketplace manifest declares and the user approves: capabilities the host provides, and capabilities other plugins provide.

Plugins are distributed in marketplaces: Git repositories, or local directories, carrying a `.tx/config.json` manifest. The host owns installing, validating, listing, pinning and removing marketplaces, and decides from manifests alone which plugin a name refers to and which plugins depend on which.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. Changes [0048](../../changes/0048-run-plugins-in-an-isolate.md), [0051](../../changes/0051-add-marketplaces.md), [0052](../../changes/0052-add-the-launch-surface.md), [0053](../../changes/0053-grant-declared-capabilities.md) and [0060](../../changes/0060-let-plugins-provide-capabilities.md) plan the work; [0065](../../changes/0065-stream-fetch-responses.md) plans streamed responses, [0066](../../changes/0066-let-plugins-sleep.md) `tx.sleep`, [0068](../../changes/0068-paste-into-screens.md) the size of a paste into a screen, [0069](../../changes/0069-open-links-on-nodes.md) the length of a link's address, [0070](../../changes/0070-let-plugins-open-addresses.md) `tx.browse`, [0071](../../changes/0071-size-images-by-their-proportions.md) the proportions remembered for images, [0072](../../changes/0072-show-remote-images.md) the `images` capability, [0073](../../changes/0073-let-a-plugin-allow-any-origin.md) declaring any origin, [0074](../../changes/0074-give-plugins-a-stop-notice.md) the stop notice, [0078](../../changes/0078-play-audio.md) the `audio` capability, [0079](../../changes/0079-share-the-desktop-audio-output.md) the output device every plugin shares on the desktop, [0080](../../changes/0080-pass-bytes-to-the-host-as-bytes.md) how bytes reach the host, [0081](../../changes/0081-pass-bytes-to-the-page-as-bytes.md) how they reach the page on the web, [0084](../../changes/0084-slow-a-stream-to-its-reader.md) slowing a stream to its reader, [0085](../../changes/0085-let-plugins-accept-http-requests.md) the `listen` capability, [0086](../../changes/0086-let-a-plugin-declare-a-browser-module.md) browser modules, [0087](../../changes/0087-read-installed-marketplaces.md) the `marketplaces` capability, [0089](../../changes/0089-update-a-marketplace-from-a-plugin.md) its `update`, [0090](../../changes/0090-compress-answers.md) compressed answers, [0093](../../changes/0093-bound-the-chunks-a-stream-holds.md) the chunks held for a stream, [0094](../../changes/0094-narrow-a-request-to-given-origins.md) narrowing a request to given origins, [0102](../../changes/0102-bound-a-run-by-what-it-computes.md) what the bound on one run counts, and [0110](../../changes/0110-say-why-a-face-is-held-back.md) the `blocked` plugins of a marketplace.

## Background

A plugin is code from a repository the user chose to install, and it may have been written, or rewritten a moment ago, by a program — most often the user's own. The user is responsible for that choice and for whether the plugin is trustworthy, under [Architecture: Trust Posture](../architecture/index.md#trust-posture); what the host owes them is to make what a plugin can reach visible, and to enforce it. The code the host runs for a plugin can compute and describe a screen, and nothing else, until the user has seen and approved what more it asks for. A module for web pages is outside that promise, as [Browser Modules](#browser-modules) states. Reaching the clipboard, persisted storage, the network, pictures on the network, requests from other programs, a local program, the user's browser or mail client, the sound output, the installed marketplaces, or another plugin is declared in the manifest, shown to the user, and refused unless approved. Within what the user approved, the host does not second-guess the plugin.

The same rule is what lets a plugin run unchanged in a desktop window, in a headless command, and in a browser: that code never touches a platform facility directly, so there is nothing platform-specific for it to depend on.

Plugins build on each other. A plugin that knows how to talk to a service, hold a session, or read a data source provides that as a capability, and other plugins declare that they use it. In the host they share no code and no state; it carries calls between them.

Related specs: [Architecture](../architecture/) owns the command line, the application shell and platforms. [UI](../ui/) owns screens. [Config](../config/) owns the storage capability and the persisted document. [Updates](../updates/) owns marketplace updates, version labels and pins.

## Requirements

### Plugin Model

- A plugin MUST be identified by the `name` its marketplace manifest gives it. That name is what the user types after `tx`, what `tx.plugins` reports and opens, and what another plugin names to use it.
- A plugin's code, wherever this document says the host loads or runs it, MUST be the file its manifest `entry` names, together with any modules that file imports by relative path. A relative import MUST resolve to a file inside the plugin's own marketplace after symbolic links are resolved; anything else — a bare module name, an absolute path, a URL, or a path that leaves the marketplace — MUST be refused with a diagnostic naming the specifier. When the specifier is a bare name in the `@fx/tx` scope, which earlier major versions used for their plugin contracts, the diagnostic MUST also state that the plugin targets an earlier major version of `tx`.
- Plugin source MUST be accepted as TypeScript or JavaScript modules. The host MUST remove type syntax before running it and MUST NOT require a build step, a compiler, or a package manager on the user's machine.
- The host MUST NOT type-check a plugin when loading it. A type error does not prevent a plugin from running; a syntax error does, and MUST be reported with the file and position.
- TypeScript constructs that have runtime meaning, such as enums, MUST behave as the TypeScript compiler would make them behave.
- By the time its entry module has finished evaluating, a plugin MUST have offered at least one of a screen, a command, and a provided capability. Offering none, or offering any of them twice, MUST be reported as a plugin failure.
- Loading a plugin MUST NOT write anything into its marketplace.
- A plugin whose manifest declares no `entry` has no code the host can load. [Browser Modules](#browser-modules) states what it is and what asking for it does.
- A plugin MUST NOT be loaded until it is asked for: named on the command line, opened in the application, named by a web address, or called by a plugin that uses it.

#### Scenario: TypeScript runs without a build

- **GIVEN** a marketplace whose plugin entry is a TypeScript file using interfaces, type annotations and an enum, importing a second file beside it
- **WHEN** the plugin is opened on a machine with no TypeScript tooling installed
- **THEN** it runs, and the enum has its TypeScript values

#### Scenario: An import outside the marketplace is refused

- **GIVEN** a plugin entry that imports a platform module, a bare package name, or a relative path leading outside its marketplace
- **WHEN** the plugin is loaded
- **THEN** loading fails with a diagnostic naming that specifier, and nothing outside the marketplace was read

### Plugin API

The API is one global object, `tx`. This section owns the object as a whole; the members that belong to other specs are owned there and only named here.

```ts
declare const tx: {
  /** The version of the running tx. */
  readonly version: string;

  /** Offer a screen. Owned by UI. */
  mount(screen: Screen): void;
  /** Offer a headless command. Owned by Plugin Commands below. */
  command(run: Command): void;
  /** Offer a capability to other plugins, and use one. Owned by Provided Capabilities below. */
  provide(functions: Provided): void;
  use<T>(provider: string): T;
  /** Be told before tx stops the plugin. Owned by Stopping below; needs no capability. */
  stopping(handler: () => void | Promise<void>): void;

  /** Host capabilities. Each is refused unless declared and approved. */
  readonly clipboard: { write(text: string): void };
  browse(url: string): void;
  readonly storage: Storage;                              // owned by Config
  fetch(request: FetchRequest & { stream: true }): Promise<FetchStream>;
  fetch(request: FetchRequest & { stream?: false }): Promise<FetchResponse>;
  fetch(request: FetchRequest): Promise<FetchResponse | FetchStream>;
  listen(request: ListenRequest): Promise<Listener>;
  exec(request: ExecRequest): Promise<ExecResult>;
  spawn(request: SpawnRequest): Promise<Spawned>;
  readonly audio: { play(request: AudioRequest): Promise<Playback> };
  readonly plugins: Plugins;
  readonly marketplaces: Marketplaces;

  /** Wait. Owned by Waiting below; needs no capability. */
  sleep(ms: number): Promise<void>;

  /** Interactive requests and tabular output. Owned by Dialogs and Grid. */
  select<T>(request: SelectRequest<T>): Promise<SelectResult<T> | undefined>;
  input(request: InputRequest): Promise<string | undefined>;
  readonly grid: GridApi;
};
```

- `tx` MUST be the only thing a plugin can reach beyond the ECMAScript standard library.
- The type declarations of this API MUST be published with every release, as [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution) requires, and MUST be all an author needs in order to type-check a plugin.
- The API MUST be the same object with the same members on every target. A member a target cannot honour MUST exist and MUST refuse, per [Capabilities](#capabilities).
- A change that makes a plugin written against the published declarations stop working is a breaking change and MUST be released as a new major version.

#### Scenario: The same members everywhere

- **GIVEN** a plugin that calls `tx.exec`
- **WHEN** it runs on the web, where no local program can be run
- **THEN** `tx.exec` exists and the call is refused with an error naming the capability, rather than `tx.exec` being absent

### Isolation

- This section is about the code the host runs, which a plugin's `entry` names. Each plugin MUST run in its own isolate. A plugin MUST NOT be able to read or change another plugin's state, the host's state, or the screen of another plugin. The only way one plugin passes anything to another through the host is a call under [Provided Capabilities](#provided-capabilities); what a plugin sends to an address another plugin listens on is a request like any other program's. A plugin approved for `marketplaces` reads installed marketplaces, and may have one updated, only as [Reading Marketplaces](#reading-marketplaces) allows. Opening another plugin's screen under the `plugins` capability passes nothing.
- A plugin MUST have no ambient authority: no file access, no network access, no process access, no environment variables, no clipboard, no timers, and no way to load code from outside its marketplace. The only route to any of these is a capability, except waiting, which is `tx.sleep` under [Waiting](#waiting) and needs none.
- A single synchronous run of plugin code — evaluating its modules, describing its screen, answering a key, an event, a call or the stop notice, or continuing after an asynchronous result — MUST be bounded in time. A plugin that exceeds the bound MUST be stopped and reported as a plugin failure — while a stop that ends the plugin is in progress, as [Stopping](#stopping) reports one — and the application MUST remain responsive throughout.
- On the desktop that bound MUST count the processor time the run uses, not the time that passes, so waiting for a machine short of CPU, a slow disk or a slow reader does not use it up. An endless loop always does: it is stopped once it has computed for the bound, however long that takes on a busy machine. On the web the bound MUST count elapsed time, because a page cannot read a worker's processor time. What ends a run when `tx` stops the plugin is unchanged by this: [Stopping](#stopping) states it.
- A plugin's memory MUST be bounded wherever the target can enforce a bound. Exceeding it MUST be a plugin failure and MUST NOT terminate the host.
- A plugin failure — a load error, an uncaught exception, an exceeded bound, or an invalid screen description, but not an answer to an HTTP request that fails, under [Accepting Requests](#accepting-requests) — MUST be reported with its message and, where known, its source position, MUST be shown in place of that plugin's screen or written to standard error for a headless command, and MUST leave every other plugin and the host unaffected. A failure while a stop that ends the plugin is in progress is the one exception to where it is reported: it MUST be reported only as [Stopping](#stopping) states, never shown and never changing the exit status.
- A failed plugin MUST be recoverable by reloading it, without restarting the application.
- These guarantees MUST hold on the web as on the desktop: plugin code on the web MUST NOT be able to make a network request, read or write browser storage, reach the page, start another worker, or load a script, other than through an approved capability.

#### Scenario: A plugin that never returns

- **GIVEN** a plugin whose key handler loops forever
- **WHEN** the user presses a key in it
- **THEN** the plugin is stopped once it exceeds the time bound, a diagnostic replaces its screen, the reserved keys still work, and reloading starts it afresh

#### Scenario: A machine short of CPU

- **GIVEN** a command on the desktop that computes for a few milliseconds each time a sleep resolves, on a machine so busy that one of these runs takes longer than a second to finish
- **WHEN** that run goes on
- **THEN** the command is not stopped, while a command that loops forever on the same machine is stopped once it has computed for a second

#### Scenario: No ambient authority

- **GIVEN** a plugin that declares nothing and probes for file, network, process, timer and storage facilities by every global name it can enumerate
- **WHEN** it runs on the desktop and on the web
- **THEN** it finds none, and every `tx` capability it calls is refused

### Waiting

```ts
/** Resolve after at least ms milliseconds. */
sleep(ms: number): Promise<void>;
```

- `tx.sleep(ms)` MUST return a promise that resolves with `undefined` no sooner than `ms` milliseconds after the call. When `ms` is less than the shortest sleep [Initial Limits](#initial-limits) sets — zero and negative values included — it MUST resolve no sooner than that shortest sleep instead, so that a loop of sleeps cannot keep a plugin running without pause.
- An `ms` that is not a finite number MUST make the call reject.
- Sleeping MUST need no capability and no declaration, and MUST be offered on every target, to a screen and a provider alike, and on the desktop, where commands exist, to a command.
- A resolved sleep is an asynchronous result the plugin was waiting on: the plugin continues as after any other, and while its screen is shown the host asks for a new description, under [UI: Screens](../ui/index.md#screens).
- Time spent sleeping MUST NOT count against the bound on one synchronous run that [Isolation](#isolation) sets. The code that runs once a sleep resolves is a run of its own, bounded like any other.
- Sleeps MUST resolve in the order their deadlines fall, and two sleeps with the same deadline in the order they were made.
- A pending sleep MUST end with the plugin: when the plugin fails, is reloaded, or exits, or the command it was made in ends, a sleep still pending MUST NOT resolve and MUST run nothing.

#### Scenario: A screen that ticks

- **GIVEN** a plugin whose `open` starts a loop that increments a counter after each `await tx.sleep(1000)`, and whose screen shows the counter
- **WHEN** three seconds pass with no key pressed
- **THEN** the screen has shown 1, 2 and 3 in turn, each drawn without the plugin asking for a redraw

#### Scenario: A loop of empty sleeps is slowed

- **GIVEN** a plugin whose key handler starts a loop of `await tx.sleep(0)` that counts its turns
- **WHEN** one second passes
- **THEN** the loop has turned no more often than once per shortest sleep, the plugin was not stopped, and every key pressed meanwhile was answered

#### Scenario: Sleeping is not running

- **GIVEN** a plugin whose key handler awaits `tx.sleep(5000)` and then changes what it shows
- **WHEN** the user presses the key
- **THEN** the plugin is not stopped by the bound on one synchronous run, and the change is shown after five seconds

#### Scenario: A sleep ends with its plugin

- **GIVEN** a plugin approved for `storage` that awaits `tx.sleep(10000)` and then writes a value
- **WHEN** the plugin is reloaded after one second
- **THEN** the value is never written, and the reloaded plugin starts afresh

### Plugin Commands

A command is a plugin's headless entry: it is run by `tx <plugin> [arguments]` on the desktop, with no window. [Architecture: Command Line](../architecture/index.md#command-line) owns when a command is run and how exit statuses map to the process; this section owns what a command is given and what it may do.

```ts
type Command = (invocation: Invocation) => number | void | Promise<number | void>;

type Invocation = {
  /** Everything after the plugin's name, unchanged. */
  readonly args: readonly string[];
  /** The directory tx was run from. */
  readonly cwd: string;
  /** Whether each standard stream is a terminal, and the width of the terminal standard output is attached to. */
  readonly terminal: {
    readonly stdin: boolean; readonly stdout: boolean; readonly stderr: boolean;
    readonly columns?: number;
  };
  /** The next piece of standard input as text, or undefined at its end. */
  read(): Promise<string | undefined>;
  /** Write to standard output or standard error. */
  out(text: string): void;
  err(text: string): void;
  /** End the command by opening this plugin's screen with these arguments. */
  open(args?: readonly string[]): void;
};
```

- A command MUST receive its arguments exactly as typed. The host MUST NOT parse, reorder, or remove any of them.
- A command MUST be able to read standard input as it arrives and write standard output and standard error as it goes; what it writes MUST reach the stream in the order written and MUST NOT be held until the command ends.
- A command runs until the value it returned settles. A returned integer from 0 to 255 MUST be its exit status; returning nothing MUST be status 0; any other returned value, an uncaught exception, or a rejection MUST be reported on standard error and MUST be a failure, except when it settles after SIGINT or SIGTERM has begun a stop, as the last rule of this section states.
- The time bound in [Isolation](#isolation) applies to each synchronous run of a command, not to its lifetime. A command MAY run for as long as it is waiting on input, on a capability, or on another plugin.
- A command MAY end by asking to open its plugin's screen. The application then opens on that screen with the arguments given, as if the plugin offered only a screen. Asking when the plugin offers no screen MUST be a plugin failure.
- A command MUST NOT draw to the terminal by any means other than writing text to its streams. Interaction with the user belongs to the screen.
- Capabilities apply to a command exactly as to a screen, with the exceptions [Capabilities](#capabilities) states.
- `terminal.columns` MUST be present exactly when standard output is a terminal whose width is known.
- The members of `tx` that show something to the user — `tx.select`, `tx.input` and `tx.grid.select` — MUST be refused in a command, and `tx.grid.print` MUST be refused outside one. [Dialogs: Dialog Forms](../dialogs/index.md#dialog-forms) and [Grid: Printing](../grid/index.md#printing) own those rules.
- Commands MUST NOT exist on the web target.
- A command that ends other than by handing over to its screen, and a command interrupted by a signal, stops the plugins of its process under [Stopping](#stopping). The exit status stays the command's own, or the signal's, as [Architecture: Command Line](../architecture/index.md#command-line) states; the stop notice never changes it, and neither does what a command's value settles to after a signal began the stop, nor any failure while the stop is in progress, each of which Stopping reports.

#### Scenario: A command in a pipeline

- **GIVEN** a plugin `notes` whose command writes one line per note
- **WHEN** the user runs `tx notes list | head -n 1`
- **THEN** one line is printed, no window opens, and the exit status is the command's

#### Scenario: A command hands over to its screen

- **GIVEN** a plugin whose command opens its screen when run with no arguments on a terminal
- **WHEN** the user runs `tx <plugin>` in a terminal
- **THEN** the application opens on that plugin's screen and nothing is drawn in the terminal

#### Scenario: A failing command

- **GIVEN** a plugin command that throws
- **WHEN** it is run
- **THEN** its message is written to standard error and the process exits non-zero

### Capabilities

A capability is access to something outside the plugin. The host provides eleven; plugins provide the rest, under [Provided Capabilities](#provided-capabilities).

```ts
type FetchRequest = {
  url: string;
  /** "GET" when absent. */
  method?: string;
  headers?: Record<string, string>;
  body?: string | Uint8Array;
  /** Resolve once status and headers arrive, with the body as a stream. Owned by Streamed Responses below. */
  stream?: boolean;
  /** The only origins this request may reach, of those the plugin is approved for. */
  origins?: readonly string[];
};

type FetchResponse = {
  readonly status: number;
  /** Header names in lower case; a repeated header's values joined with ", ". */
  readonly headers: Readonly<Record<string, string>>;
  /** The body as received. */
  readonly bytes: Uint8Array;
  /** The body decoded as UTF-8. */
  readonly text: string;
};

type ExecRequest = {
  /** A declared program name. */
  program: string;
  args?: readonly string[];
  /** Working directory. Absent: the directory tx was run from. */
  cwd?: string;
  /** Given to the program on standard input exactly: text as UTF-8, bytes unchanged. Absent: its standard input is empty. */
  stdin?: string | Uint8Array;
  /** In a headless command only: run attached to the command's own standard streams. */
  attach?: boolean;
};

type ExecResult = {
  /** The exit status, or null when a signal ended the program. */
  readonly status: number | null;
  /** Collected output decoded as UTF-8. Empty when the program ran attached. */
  readonly stdout: string;
  readonly stderr: string;
};

type SpawnRequest = {
  /** A declared program name. */
  program: string;
  args?: readonly string[];
  /** Working directory. Absent: the directory tx was run from. */
  cwd?: string;
};

type Spawned = {
  /** Give the program more of its standard input: text as UTF-8, bytes unchanged. Resolves once written; an empty write resolves unless input is closed, the program was killed or ended, an earlier write failed because it stopped reading, or the bound on input not yet written is reached. */
  write(data: string | Uint8Array): Promise<void>;
  /** Close its standard input after what was written before. */
  close(): void;
  /** End the program and its process group at once. */
  kill(): void;
  /** Resolve once it has ended, as exec resolves; the same promise on every call. Once settled, tx holds nothing more for the program. */
  wait(): Promise<ExecResult>;
};

type AudioRequest =
  | {
      /** A RIFF WAVE file: integer samples of 8, 16, 24 or 32 bits, or float samples of 32 bits. */
      format: "wav";
      /** The whole file. Absent: it is written through the playback. */
      data?: Uint8Array;
    }
  | {
      /** Interleaved little-endian samples with no header. */
      format: "pcm";
      encoding: "s16le" | "f32le";
      /** Samples a second for each channel: a whole number from 1,000 to 384,000. */
      rate: number;
      /** A whole number from 1 to 8. */
      channels: number;
      /** All of the samples. Absent: they are written through the playback. */
      data?: Uint8Array;
    };

type Playback = {
  /** Give the playback more of its data, in order. Resolves once queued to play. */
  write(data: Uint8Array): Promise<void>;
  /** End its input, so that it ends once everything written has played. */
  close(): void;
  /** Silence it at once. */
  stop(): void;
  /** Resolve once it has ended: "ended" when everything written has played, "stopped" otherwise; the same promise on every call. */
  wait(): Promise<"ended" | "stopped">;
};

type PluginInfo = {
  readonly name: string;
  readonly marketplace: string;
  readonly description?: string;
  /** Whether it has an entry, and so may have a screen or a command. */
  readonly entry: boolean;
};

type Plugins = {
  /** Every plugin that owns its name, in listing order. */
  list(): Promise<readonly PluginInfo[]>;
  /** Open a plugin's screen in place of this one, as the user opening it would. */
  open(name: string): void;
};
```

- A plugin's manifest entry MAY declare a `capabilities` object. Its recognised members are `clipboard` (`true`), `browse` (`true`), `storage` (`true` or an object with optional `value` and `total` bounds), `fetch` (a non-empty array of origins, or `true`), `listen` (a non-empty array of addresses, or `true`), `images` (a non-empty array of origins, or `true`), `exec` (a non-empty array of program names), `audio` (`true`), `plugins` (`true`), `marketplaces` (`true`), and the bounds `memory` (a whole number of MiB from 1 to 1,024) and `response` (a whole number of MiB from 1 to 256). A member of any other shape, an origin that is not an `http` or `https` origin with nothing after the host and optional port — for `images`, not an `https` origin — an address [Accepting Requests](#accepting-requests) does not allow in a list, a program name that is empty or contains a path separator, or a `response` greater than a quarter of the plugin's memory — its declared `memory`, or the default when it declares none — MUST make the manifest invalid. The quarter rule applies only to a declared `response`: a plugin that declares no `response` MUST be given the default response bound whatever its memory. A member this section does not define MUST make the manifest invalid, so that a plugin written for a later `tx` is not run with less than it declared.
- A capability that takes an origin list MUST also accept `true` in its place, which allows every origin a list for that capability could name: for `fetch`, every `http` and `https` origin; for `images`, every `https` origin. The list is the default form, and the one a plugin SHOULD declare when it knows the origins it needs. Wherever a rule names the declared origins — what may be requested, and to which origin a redirect may be followed — `true` stands for every such origin. Every other rule is the same for `true` as for a list: what is sent, what is refused before anything is sent, the bounds, the redirect rule on the web, and the browser's cross-origin rules.
- Calling a capability the plugin has not declared, or has declared and the user has not approved under [Approval](#approval), MUST be refused with an error naming the capability, and MUST have no effect.
- Calling a capability the target cannot provide MUST be refused in the same way, with an error stating that the target does not provide it.
- A capability given a `Uint8Array` — a `fetch` body, `exec` input, a `write` to a spawned program or a playback, `audio` data — MUST take as its bytes the elements of the view when the request is handed to the host: its own offset and length into its buffer, whatever a subclass defines for iterating, its length or its tag, and none from a detached array. A change to the array after the request is handed to the host MUST NOT reach it. Whether a value is a `Uint8Array` MUST be decided by what the value is, not by its prototype: a value given where bytes are taken that is neither a `Uint8Array` nor one of that field's other accepted forms — a string where the capability accepts text, or the field left out where it is optional — MUST make the call reject with a `TypeError`, whatever its prototype, and a `Uint8Array` whose prototype was replaced MUST still be taken as one. On the desktop the bytes MUST cross to the host as bytes, and on the web from the plugin's worker to the page as a `Uint8Array` in a structured-clone message, costing the plugin's memory nothing beyond its own array and leaving that array as it was.
- **`clipboard`** — writing text to the system clipboard. A write MUST be honoured only while the plugin is answering a key the user pressed or an event that key caused; at any other time, and in a headless command, it MUST be refused. Once a stop that ends the plugin has been asked for, [Stopping](#stopping) refuses it even while the plugin is answering such a key. Reading the clipboard is not offered; text the user pastes into a screen reaches it without this capability, under [UI: Paste](../ui/index.md#paste), and is all of the clipboard the plugin is given. The text a plugin may write in one call is bounded. In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), a write these rules permit MUST NOT reach the system clipboard: it is recorded for the driver instead, and the call returns as a permitted write does. Because a driven paste shortcut pastes nothing, under [UI: Paste](../ui/index.md#paste), what was written cannot be pasted back.
- **`browse`** — opening an address in the user's browser, or in the mail client for `mailto`, from the plugin's own code. A link the user follows opens without it, under [UI: Links](../ui/index.md#links). `tx.browse(url)` MUST return nothing, and MUST NOT wait for the address to open or tell the plugin whether it did. The address MUST pass the check UI: Links defines and MUST be opened as its serialisation; an address the check refuses MUST be refused with an error naming the capability and saying why. A call MUST be honoured only while the calling plugin's screen is the one being shown and the plugin is answering a key the user pressed or an event that key caused, and only once for each such key: a second call while answering the same key MUST be refused. At any other time it MUST be refused. Once a stop that ends the plugin has been asked for, [Stopping](#stopping) refuses it even while the plugin is answering such a key. In a headless command it MUST be refused as a capability the target does not provide, because a command has no window to open an address from. The address is then opened as UI: Links opens a link: handed to the platform's handler for its scheme on the desktop, and opened by the page on the web, which opens nothing when it holds no user activation; by then the call has returned, and nothing fails. In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), an address a call these rules permit would open MUST NOT be handed to the platform: it is recorded for the driver instead, and the call returns as a permitted call does, counting as the one call its key allows. Approval of `browse` MUST say that the plugin can open web addresses in the user's browser and mail addresses in their mail client while the user presses a key in it.
- **`storage`** — values that persist between runs. [Config](../config/) owns it.
- **`fetch`** — HTTP requests to the declared origins. A request to any other origin MUST be refused before anything is sent, and a redirect that leaves the declared origins MUST NOT be followed. On the web, where a page cannot inspect a redirect before it is followed, a redirect MUST NOT be followed at all: a response that redirects is a failed request. The host MUST send only what the plugin put in the request: no cookies, no stored credentials, and no headers that identify the user. On the web a request is also subject to the browser's cross-origin rules; a request the browser blocks is a failed request, not a refused capability. The size of a response is bounded, except a streamed one, which [Streamed Responses](#streamed-responses) bounds instead. A response MUST resolve whatever its HTTP status; a request that was refused, blocked, failed in transit, or exceeded the bound MUST reject.
  - When the host follows a redirect to another origin than that of the request it answers, it MUST drop the `authorization`, `cookie` and `proxy-authorization` headers from there on. Every other header the plugin set goes to every origin the redirects reach, so a request that carries a credential in one SHOULD give that credential's own origin alone in `origins`.
  - `origins`, when given, MUST be an array of origins as a `fetch` list in the manifest takes them; anything else MUST make the call reject with a `TypeError`, naming the element at fault if there is one, with nothing sent. The plugin's own grant MUST be checked next, with the refusals it already has. A URL the grant allows and `origins` does not name MUST then be refused before anything is sent, and on the desktop such a redirect MUST NOT be followed and MUST make the call reject, each with an error naming the origin; on the web a redirect fails as it does without `origins`. Origins are compared as declared ones are: neither the case of the host nor a default port written out makes a difference. `origins` never adds an origin, and an empty array refuses every URL.
- **`listen`** — accepting HTTP requests on a declared address of the user's machine. [Accepting Requests](#accepting-requests) owns it.
- **`images`** — showing pictures from the declared origins, by naming their `https` address in an image's `src`, which [UI: Remote Images](../ui/index.md#remote-images) owns. The host requests and keeps the pictures; the plugin is given none of their bytes, and is not told whether a picture loaded or how large it is. `images` gives nothing else: reading a response from the same origins needs `fetch`. What a refused or failed picture shows is UI: Remote Images's to say; nothing throws. Approval of `images` declared as an origin list MUST show every declared origin and say that the plugin can load and show pictures from them; approval of `images` declared as `true` MUST instead show a plain statement that the plugin can load and show pictures from any `https` address, including addresses on the user's own machine and network, as [Approval](#approval) states for both. In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), no picture is requested, whatever is approved, as [UI: Remote Images](../ui/index.md#remote-images) states.
- **`exec`** — running a declared program on the desktop and collecting its exit status and output. The program MUST be found by name on the user's `PATH`, MUST be run directly and never through a shell, and MUST receive the arguments exactly as given, and its standard input exactly as given: text as UTF-8 and bytes unchanged, or empty when none is given. It runs with the user's permissions and environment, and approval MUST say so. The size of collected output is bounded. Within a headless command, a plugin MAY instead run a declared program attached to the command's own standard streams, for programs that need the terminal. `exec`, `tx.spawn` included, MUST be refused on the web. A program that ran MUST resolve whatever its exit status; a program that could not be found or started MUST reject. `attach` outside a headless command, or together with `stdin`, MUST be refused.
- `tx.spawn` starts a program under `exec` and returns while it runs, so the plugin can feed it its standard input in pieces. It needs no capability of its own: the program MUST be one the plugin declared under `exec` and the user approved, `spawn` MUST be refused wherever `tx.exec` would be — an undeclared or unapproved program, and the web — with the errors `tx.exec` gives, naming `tx.spawn` in place of `tx.exec`, and approval of `exec` says nothing more for it. The program MUST be found and run as for `tx.exec`, with its arguments exactly as given, in `cwd` or the directory `tx` was run from. `spawn` MUST resolve with a handle once the program has started and MUST reject when it could not be found or started. A request with `stdin` or `attach` MUST be rejected with a `TypeError`: input is written through the handle, and a spawned program is never attached.
  - `write(data)` MUST give the program text as UTF-8 and a `Uint8Array` unchanged, in the order the writes were made, whether or not each was awaited, and MUST resolve once the data is written to the program's standard input, which is not the same as the program having read it. It MUST reject after `close()`; once the program no longer reads its standard input because it ended, was killed or closed it; and, leaving the program running, when the writes not yet fully written to its standard input would exceed the bound [Initial Limits](#initial-limits) sets, each counting as at least one byte and counting whole until it completes, so a write blocked behind a program that reads slowly holds its whole length against the bound. An empty write writes nothing and MUST resolve unless input was already closed, the program was killed or has ended, an earlier write failed because it stopped reading, or the bound on input not yet written is reached, since a program that closed its own standard input is not seen until something is written. Anything else MUST make it reject with a `TypeError`.
  - `close()` MUST close the program's standard input after everything written before it, so that the program reads all of that and then the end of its input. `kill()` MUST end the program and every process in its process group at once. Neither fails, and each does nothing once it has been done or the program has ended.
  - `wait()` MUST resolve once the program has ended, whether or not its standard input was closed, with its exit status — `null` when a signal ended it, a kill included — and its standard output and standard error collected and decoded as `tx.exec` collects them, and MUST return the same promise on every call. Output beyond the bound on collected output MUST end the program and make `wait()` reject. Output reaches the plugin only through `wait()`, once the program has ended. The host MUST hold an ended program's collected output until `wait()` has settled or the plugin ends, and MUST then release it; a `write()` after `wait()` has settled MUST reject as for a program that has ended.
  - A program `spawn` started MUST end, with its process group, when its plugin fails, is reloaded or exits, or when the command it was started in ends; for a plugin given the [stop notice](#stopping), when the stop ends. A command ends when the value it returns settles or when it hands over to its screen, whatever its programs are doing, and that ends them; a command that needs a program's output awaits `wait()` before returning. A handle kept past that still answers: `write()` MUST reject, and `wait()` MUST resolve as for a killed program unless the program had already ended.
  - A handle is not plain data: it cannot cross a call between plugins.
- **`audio`** — playing sound on the system's default output device. `tx.audio.play(request)` MUST accept a WAV file or raw PCM samples as `AudioRequest` describes, and MUST reject any other request, a member the other format takes included, with a `TypeError`. A WAV file MUST hold integer samples of 8, 16, 24 or 32 bits or float samples of 32 bits, at a rate and a number of channels `pcm` accepts; any other file, a chunk that runs past the length its RIFF header gives, and data that is not a WAV file, MUST make `play` or the `write` that gave it reject. A data chunk whose size is 0 or 0xFFFFFFFF, as a program that streams a WAV file writes before it knows the length, MUST run to the end of the input whatever length the RIFF header gives, and a RIFF length of 0 or 0xFFFFFFFF bounds nothing; otherwise the chunks after the samples, the data chunk's pad byte included, MUST be checked up to the RIFF length, and what follows that length MUST be ignored. A RIFF length that ends at the last byte of an odd-sized data chunk, leaving out its pad byte as many programs write it, MUST be accepted, and what follows it ignored; the pad byte of every other chunk MUST lie within the RIFF length. Input that ends before the WAV header and samples it declares, or part-way through a frame, is incomplete: with `data`, `play` MUST reject without playing any of it; written through the handle, `close()` MUST stop the playback, so that `wait()` resolves with `"stopped"`. `play` MUST resolve with a handle once the playback has started, and MUST reject when the system's default output device cannot be opened, without falling back to another device. On the desktop, `play` MUST check its request and decode whole `data` before it returns, and, for a playback that needs a device, MUST then open it without holding up the plugin, so the time the device takes to open MUST NOT count against the bound on one run. On the desktop, whole `data` that holds no samples needs no device: it MUST open none, and its `wait()` MUST resolve with `"ended"`. A playback that needs a device and whose plugin or command ends before or while its device opens MUST play nothing, and MUST open no device when it ended before its turn to open one or while the previous device was being released; its `play` MUST still resolve with a handle whose `wait()` resolves with `"stopped"`, or reject when the device cannot be opened. With `data`, the playback is given that data and its input is closed; without it, the data is written through the handle. Several playbacks MUST play at once, mixed, each converted to the device's rate. On the desktop, the plugins `tx` runs MUST share one output device, opened by the first `play` of any plugin whose playback needs a device and closed once the last playback of every plugin has ended, while each plugin keeps its own playbacks, so that whatever ends a plugin stops only those; a device MUST NOT be opened until the one before it has been released, and plays at once MUST open at most one device. When the output device fails or is disconnected, every playback on it MUST stop, whichever plugin started it, and the next `play` of any plugin whose playback needs a device MUST open the default device again. On the web, sound MUST play through Web Audio, in one audio context per plugin that the first `play` opens and that closes once the plugin's last playback has ended; a context that stops on its own MUST stop every playback on it, and the next `play` MUST open a new one. A browser plays sound only once the page has had a user activation, so on the web `play` MUST reject at once, with an error saying that sound plays only once the page has been clicked or a key pressed on it, when the page has had none and the plugin's context is not already running; a browser that offers no Web Audio MUST refuse `tx.audio` as a capability the target does not provide. Approval of `audio` MUST say that the plugin can play sound.
  - `write(data)` MUST take a `Uint8Array`, and anything else MUST make it reject with a `TypeError`. It MUST give the playback the bytes in the order the writes were made, a sample or a WAV header split between two writes included, and MUST resolve once the data is queued to play, not once it has played. It MUST reject after `close()`; once the playback has ended or been stopped; leaving the playback playing, when the data queued and not yet played would exceed the bound [Initial Limits](#initial-limits) sets, each write counting as at least one byte and counting whole until it has played; and when the data cannot be decoded, which stops the playback.
  - `close()` MUST end the playback's input, so that it ends once everything written before it has played, or stop it when that input is incomplete. `stop()` MUST silence the playback at once and drop what was not yet played. Neither fails, and each does nothing once it has been done or the playback has ended.
  - `wait()` MUST resolve with `"ended"` once the input was closed and everything written has played, and with `"stopped"` when the playback was stopped, failed to decode, was closed with incomplete input, lost its output device or ended with its plugin, and MUST return the same promise on every call. Once it has settled, the host MUST hold nothing more for the playback, and a `write()` MUST reject as for a playback that has ended.
  - A playback MUST end exactly when a program `tx.spawn` started would: when its plugin fails, is reloaded or exits, or the command it was started in ends, and for a plugin given the [stop notice](#stopping) when the stop ends. A handle kept past that still answers: `write()` MUST reject, and `wait()` MUST resolve with `"stopped"` unless the playback had already ended.
  - A handle is not plain data: it cannot cross a call between plugins.
- **`plugins`** — learning which plugins are installed and opening one, which is what a launcher needs. `tx.plugins.list()` MUST resolve with every plugin that owns its name under [Plugin Names](#plugin-names), in marketplace order and then manifest order, and MUST NOT load any plugin to do so. `tx.plugins.open(name)` MUST open that plugin's screen in the application, with no arguments. The caller MUST NOT be able to pass the opened plugin anything: no arguments, no data, and no identity. It MUST NOT run the plugin's headless command, whether or not the plugin offers one. A plugin that is withheld, refused, or offers no screen, one with no `entry` included, MUST be shown as the approval request or diagnostic the application shows for it however it is opened, and a name no plugin owns MUST be refused. `open` MUST be honoured only while the calling plugin's screen is the one being shown and the plugin is answering a key the user pressed or an event that key caused; at any other time, and in a headless command, it MUST be refused. Once a stop that ends the plugin has been asked for, [Stopping](#stopping) refuses it even while the plugin is answering such a key. Opening a plugin gives the caller nothing of it: not its screen, its state, or its capabilities. The host cannot tell whether the user chose the plugin that is opened, so approval of `plugins` MUST say that the plugin can see which plugins are installed and can open any of them, and that an opened plugin acts with its own approved access.
- **`marketplaces`** — reading the files of every installed marketplace, and updating one. [Reading Marketplaces](#reading-marketplaces) owns it.
- **Storage bounds** — `capabilities.storage` accepts `true` for the defaults or an object that also grants storage. Its optional `value` and `total` MUST be whole MiB from 1 to 128 and 1 to 512 respectively. An omitted member takes the corresponding default of 4 or 64 MiB. The effective value bound MUST be strictly below the effective total because the total includes keys. Unknown members, `false` and invalid bounds MUST be rejected with a message naming the field. A bound above its default MUST be approved, shown again as new if raised above its approval, and recorded for that plugin. Bounds at or below the defaults require only ordinary storage approval. Storage bounds MUST NOT count toward what a provider can reach for the plugins that use it.
- **`memory`** and **`response`** — the plugin's own memory bound, and its own bound on one `fetch` response that is not streamed, in place of the defaults [Initial Limits](#initial-limits) sets. They give access to nothing. Every bound [Initial Limits](#initial-limits) takes from the memory bound — one module, all modules of the plugin together, and the result of one run — MUST follow the plugin's own memory bound, on the web as on the desktop, although the web does not enforce the memory bound itself. A bound at or below its default MUST apply without approval; a bound above its default MUST be approved under [Approval](#approval) before the plugin runs, and the plugin MUST run with the bound it declares. A failure MUST name the bound in force. A bound is the plugin's own and MUST NOT count toward what a provider can reach for the plugins that use it. The ceilings, 1,024 MiB and 256 MiB, are part of `tx`, and neither a manifest nor an approval MAY pass them.
- A capability MUST NOT be widened by anything a plugin does at run time. What a plugin may reach is exactly what its manifest declares and the user approved.

#### Scenario: An undeclared origin is refused

- **GIVEN** a plugin approved for `fetch` to `https://api.example.com`
- **WHEN** it requests `https://other.example.net/`, or a URL on the approved origin that redirects there
- **THEN** the call fails with an error naming the capability and nothing is sent to the undeclared origin

#### Scenario: Any origin

- **GIVEN** a plugin approved for `fetch` declared as `true`
- **WHEN** it requests `https://api.example.org/`, `http://localhost:8080/`, and `https://api.example.com/` with `stream: true`
- **THEN** each request is sent; a request to `ftp://example.com/` or to `https://user@api.example.com/` is refused before anything is sent, as it would be for a plugin with an origin list

#### Scenario: Any origin follows every other rule

- **GIVEN** a plugin approved for `fetch` declared as `true`, run on the desktop and in a browser that holds a cookie for `api.example.com`, where `https://api.example.com/` redirects to `https://api.example.org/`
- **WHEN** it requests `https://api.example.com/`
- **THEN** no cookie is sent on either target; on the desktop the redirect is followed to `api.example.org`; in the browser it is not, and the request fails

#### Scenario: A request narrowed to given origins

- **GIVEN** a plugin approved for `fetch` declared as `true`, run on the desktop, and `https://api.example.com/` redirecting to `http://localhost:8080/`
- **WHEN** it requests `https://api.example.com/` with `origins: ["https://api.example.com"]`, plain or with `stream: true`
- **THEN** the call rejects with an error naming `http://localhost:8080`, and nothing is sent there; without `origins` the redirect is followed

#### Scenario: Given origins add nothing

- **GIVEN** a plugin approved for `fetch` to `https://api.example.com`
- **WHEN** it requests `https://other.example.net/` with `origins: ["https://other.example.net"]`, or `https://api.example.com/` with `origins: []`
- **THEN** each call is refused and nothing is sent

#### Scenario: Pictures from any https address

- **GIVEN** a plugin approved for `images` declared as `true`
- **WHEN** it shows images of `https://img.example.org/cat.png` and `http://img.example.org/cat.png`
- **THEN** the first is requested and drawn, and the second is not requested and shows the placeholder

#### Scenario: A raised memory bound

- **GIVEN** a plugin that declares `memory` as 256 and is approved for it
- **WHEN** a command holds 96 MiB of strings, and later 1 GiB
- **THEN** the first returns its result, where a plugin with the default bound fails, and the second fails with the message that the plugin exceeded the memory bound of 256 MiB; on the desktop and the web, one module may then be 16 MiB

#### Scenario: A lowered bound needs no approval

- **GIVEN** a plugin that declares `memory` as 32 and nothing else
- **WHEN** it is asked for
- **THEN** it runs without approval, and a module of more than 2 MiB is refused

#### Scenario: A raised response bound

- **GIVEN** a plugin approved for `fetch` to one origin and `response` as 8
- **WHEN** it requests a body of 5 MiB, and one of 8 MiB and one byte
- **THEN** the first resolves with the whole body, and the second rejects naming the bound of 8,388,608 bytes

#### Scenario: A bound past its ceiling

- **GIVEN** a manifest whose plugin declares `memory` as 2,048, or `response` as 32 with no `memory`
- **WHEN** the marketplace is added, or the plugin is asked for on the desktop or the web
- **THEN** the manifest is invalid, with a message naming `plugins[0].capabilities.memory` or `plugins[0].capabilities.response`

#### Scenario: Clipboard needs a key press

- **GIVEN** a plugin approved for `clipboard`
- **WHEN** it writes to the clipboard while answering a key, and again later while continuing after a network response
- **THEN** the first write reaches the system clipboard and the second is refused

#### Scenario: A program runs without a shell

- **GIVEN** a plugin approved for `exec` of `git`
- **WHEN** it runs `git` with the argument `status; rm -rf ~`
- **THEN** `git` receives that text as one argument, no shell interprets it, and running any program other than `git` is refused

#### Scenario: A spawned program is fed in pieces

- **GIVEN** a plugin approved for `exec` of `od`
- **WHEN** it spawns `od`, writes the bytes `0x00 0xFF`, the text `h`, the byte `0xC3` and then the byte `0xA9`, closes it and waits
- **THEN** `od` reads `00 ff 68 c3 a9` on its standard input, the bytes of `é` arriving together although they were written apart, and `wait()` resolves with its exit status and output

#### Scenario: A running program ends with its plugin

- **GIVEN** a plugin approved for `exec` of `sleep` that spawns `sleep 1000` and never waits for it
- **WHEN** the plugin fails, is reloaded, or exits, or the command that spawned it ends
- **THEN** `sleep` and its process group are killed, and no program the plugin started is left running

#### Scenario: Sound written in pieces plays through

- **GIVEN** a plugin approved for `audio` on the desktop
- **WHEN** it plays `{ format: "pcm", encoding: "s16le", rate: 48000, channels: 2 }`, writes samples in pieces of any size, closes it and waits
- **THEN** every sample plays in order, a sample split between two writes included, and `wait()` resolves with `"ended"`

#### Scenario: Two plugins play at once on the desktop

- **GIVEN** two plugins approved for `audio` on the desktop, and an output device that holds one stream at a time
- **WHEN** both play sound at once, and one of them is then unloaded
- **THEN** both are heard, mixed through one stream on the device, and the other keeps playing after the first is unloaded

#### Scenario: Sound plays on the web once the page has been used

- **GIVEN** a plugin approved for `audio`, on a web page that has not been clicked and has had no key pressed on it
- **WHEN** it calls `tx.audio.play`, and calls it again after the user has clicked the page
- **THEN** the first call rejects at once with an error saying that sound plays only once the page has been clicked or a key pressed on it, and the second plays the sound through Web Audio and its `wait()` resolves with `"ended"`

#### Scenario: Opening an address needs a key press

- **GIVEN** a plugin approved for `browse` whose key handler calls `tx.browse("https://example.com/")` twice, and then once more after `await tx.sleep(10)`
- **WHEN** the user presses the key
- **THEN** `https://example.com/` is opened once, and the second and third calls are refused

#### Scenario: An address the host refuses

- **GIVEN** a plugin approved for `browse` whose key handler calls `tx.browse("file:///etc/passwd")` and then `tx.browse("https://example.com/")`
- **WHEN** the user presses the key
- **THEN** the first call throws an error naming `browse`, nothing is opened for it, and `https://example.com/` is opened

#### Scenario: A command cannot open an address

- **GIVEN** a plugin approved for `browse` whose command calls `tx.browse("https://example.com/")`
- **WHEN** the user runs the command
- **THEN** the call is refused with an error stating that the target does not provide `browse`, and nothing is opened

#### Scenario: A key the browser does not count

- **GIVEN** a plugin approved for `browse` whose key handler calls `tx.browse("https://example.com/")` when Escape is pressed
- **WHEN** the user presses Escape on the desktop, and in a browser that does not count Escape as a user activation
- **THEN** on the desktop the address is opened; in the browser the call returns without an error as well, nothing is opened, nothing fails, and the plugin goes on answering keys

### Streamed Responses

A `fetch` request MAY ask for its body as a stream, for a body that is worth showing before it has all arrived — a chat plugin streaming a model's answer, a log, an event stream.

```ts
type FetchStream = {
  readonly status: number;
  /** As in FetchResponse. */
  readonly headers: Readonly<Record<string, string>>;
  /** The body as it arrives. Leaving the iteration between chunks closes the connection. */
  readonly body: AsyncIterableIterator<FetchChunk>;
  /** Close the stream now, even while a step of the iteration is waiting; nothing once it is settled. */
  close(): void;
};

type FetchChunk = {
  /** The next bytes of the body, ending on a character boundary. */
  readonly bytes: Uint8Array;
  /** Those bytes decoded as UTF-8. */
  readonly text: string;
};
```

- A `fetch` request whose `stream` is `true` MUST resolve as soon as the response's status and headers have arrived, without waiting for its body, with a `FetchStream` whose `body` yields the body in chunks as it arrives. A request whose `stream` is absent or `false` MUST behave as [Capabilities](#capabilities) states. A `stream` that is not a boolean MUST make the call reject.
- A streamed request MUST need the `fetch` capability exactly as any other request, with no further declaration, and everything [Capabilities](#capabilities) requires of `fetch` MUST apply to it unchanged: the declared origins, the redirect rules, sending only what the plugin put in the request, the browser's cross-origin rules on the web, resolving whatever the status, and rejecting a request that was refused, blocked, or failed before its headers arrived.
- The bytes of all chunks, taken in order, MUST be the body exactly as received. Each chunk MUST hold at least one byte and at most the bound [Initial Limits](#initial-limits) sets for one chunk.
- A chunk MUST end on a character boundary: the bytes of one UTF-8 character that arrive split across reads are held until the rest arrives, so no character is split between chunks. Its `text` MUST be its `bytes` decoded as UTF-8, a sequence that is not valid UTF-8 decoding as U+FFFD as the `text` of a whole response does, and an incomplete sequence at the end of the body decoding as U+FFFD in the last chunk.
- Bytes that have arrived and that the plugin has not yet taken MUST be held for it. While the bytes held, or the chunks they are held in, are at or over the bounds [Initial Limits](#initial-limits) sets, the host MUST NOT start another read from the connection, and once the plugin has taken enough to bring both below them, the host MUST read on. What is held therefore passes either bound by at most what the one read under way brings. The connection's own flow control then slows the server to the plugin's pace. On the web a read is one step of the browser's response reader, as large as the browser makes it: the bounds and the pause apply to what the host asks that reader for, the browser MAY buffer more of its own, and the server is slowed only as far as the browser slows it. A stream MUST NOT fail because it is read slowly. A server that gives up on a connection held back this way has dropped it, and the stream fails as for any dropped connection.
- A stream MUST NOT be otherwise bounded: not in its total size, not in its duration, and not in how long it may go without delivering anything.
- The iteration MUST finish, a step resolving `{ done: true }`, once the server has ended the body and the plugin has taken every chunk held for it. A failure after the headers arrived — the connection dropping, or a body the protocol cannot read — MUST make the iteration's pending or next step reject with a message naming the request and the reason, MUST discard the chunks still held, and MUST close the connection.
- A stream is *settled* once the plugin has been given its end, a step resolving `{ done: true }`, or its failure, a step rejecting. The server ending the body does not settle it: until the plugin has been given the end, the chunks still held are the plugin's to take or to discard by closing.
- `close()` MUST close a stream that is not settled whenever it is called, including while a step of the iteration is waiting for a chunk and after the server has ended the body with chunks still held: it drops the connection if one is still open and discards whatever is held, so no held chunk is delivered; a step that was waiting MUST resolve as finished (`{ done: true }`) rather than reject, and every later step MUST resolve as finished. On a settled stream, and when called again, it MUST do nothing. A `for await` loop waiting on a silent server cannot leave until a step resolves, so `close()` called from elsewhere in the plugin — a sleep that times the stream out, a key that cancels it — is how it is stopped.
- Leaving the iteration between chunks — `break`, `return` or an exception out of a `for await` loop, or calling the iterator's `return` — MUST close a stream that is not settled exactly as `close()` does, held chunks included.
- Closing a stream whose connection is still open MUST drop the connection at once, whatever the server is doing: a close MUST NOT wait for the server to send another byte, so a stream whose server has gone silent, or one the host has stopped reading from, is closed as promptly as one that is sending.
- Chunks MUST be delivered to the plugin as they arrive, except that while its screen is shown and it is not being stopped they are paced by drawing, as [UI: Screens](../ui/index.md#screens) states.
- Every open stream MUST be closed, as promptly as `close()` closes it, when its plugin fails, is reloaded, or exits, or, on the desktop, when the command it was opened in ends.
- A `FetchStream` is not plain data. A provider cannot return one, or pass one on, under [Provided Capabilities](#provided-capabilities), which stays a matter of calls and their results.

#### Scenario: An answer shown as it arrives

- **GIVEN** a plugin approved for `fetch` to one origin, whose server sends the headers and then three pieces of text a second apart
- **WHEN** the plugin requests it with `stream: true` and appends each chunk's `text` to what its screen shows
- **THEN** `tx.fetch` resolves before the first piece arrives, each piece is on screen before the next arrives, and the iteration finishes after the third

#### Scenario: A character split between reads

- **GIVEN** a streamed body `café` whose last character, `é`, arrives with its first byte in one read and its second byte in the next
- **WHEN** the plugin iterates it
- **THEN** the chunk holding `caf` does not hold the first byte of `é`, the next chunk's `text` begins with `é`, and no U+FFFD appears

#### Scenario: Leaving the loop closes the connection

- **GIVEN** a streamed body the server never ends
- **WHEN** the plugin leaves its `for await` loop with `break` after the first chunk
- **THEN** the connection is closed, and nothing more is delivered

#### Scenario: Closing after the server has ended discards what is held

- **GIVEN** a streamed body the server has ended after sending three chunks, with the plugin having taken the first and the other two still held for it
- **WHEN** the plugin calls `close()` and then asks for the next step, and, in a second run, leaves its `for await` loop with `break` after the first chunk and then calls the iterator's `next`
- **THEN** each time the step resolves as finished, neither held chunk is delivered, and a further `close()` does nothing

#### Scenario: A silent server is closed promptly

- **GIVEN** a streamed body whose server sends the headers and then nothing, on the desktop or on the web, and a plugin whose `for await` loop is waiting for the first chunk while a second task awaits `tx.sleep(1000)` and then calls the stream's `close()`
- **WHEN** that sleep ends, and, in a second run, when the plugin is reloaded while its loop is waiting
- **THEN** in the first run the waiting step resolves as finished, the loop ends without an error, and calling `close()` again does nothing; and each time the server sees its connection closed without having sent another byte

#### Scenario: A plugin that stops reading

- **GIVEN** a server that sends a 64 MiB body as fast as the connection takes it, and a plugin that asks for no chunk at first
- **WHEN** the bytes held reach their bound, and the plugin later iterates the body to its end
- **THEN** the host stops reading while what it holds is at the bound, which on the desktop holds the server back, nothing fails, and the plugin receives the whole body byte for byte

#### Scenario: A server that sends tiny chunks

- **GIVEN** a server that sends a body one byte at a time, each arriving as a chunk of its own, and a plugin that asks for no chunk at first
- **WHEN** the chunks held reach their bound, far below the bound on bytes, and the plugin later iterates the body to its end
- **THEN** the host stops reading while it holds that many chunks, nothing fails, and the plugin receives the whole body byte for byte

#### Scenario: A stream is held to the declared origins

- **GIVEN** a plugin approved for `fetch` to `https://api.example.com`
- **WHEN** it streams `https://other.example.net/`, or a URL on the approved origin that redirects there
- **THEN** the call fails with an error naming the capability, and nothing is sent to the undeclared origin

### Accepting Requests

A plugin MAY accept HTTP requests: a webhook receiver, a preview of a file being edited, a small API over its own data. It names an address and gives a function, and the function's result is the answer.

```ts
type ListenRequest = {
  /** An IP address and a port, such as "127.0.0.1:8080" or "[::1]:8080". */
  address: string;
  /** Called once for each request. What it returns, or resolves with, is sent. */
  answer: (request: Incoming) => Answer | Promise<Answer>;
};

type Incoming = {
  readonly method: string;
  /** The path and query, exactly as sent, or "*". */
  readonly url: string;
  /** By lower-case name. */
  readonly headers: Readonly<Record<string, string>>;
  /** The request's body as it arrives. */
  readonly body: AsyncIterableIterator<FetchChunk>;
  /** Resolve "sent" once the whole answer is handed to the system, or "left" once the connection has ended before that; the same promise on every call. */
  readonly wait: () => Promise<"sent" | "left">;
};

type Answer = {
  /** A whole number from 200 to 599. Absent: 200. */
  status?: number;
  /** An array sends the header once for each value. */
  headers?: Readonly<Record<string, string | readonly string[]>>;
  /** Text is sent as UTF-8. Absent: an empty body. */
  body?: string | Uint8Array | AsyncIterable<string | Uint8Array | FetchChunk>;
  /** Compress the body for a client that accepts gzip. Absent: false. */
  gzip?: boolean;
};

type Listener = {
  /** The address in use, with the port the system picked when port 0 was asked for. */
  readonly address: string;
  /** Accept nothing more; requests in progress finish. */
  readonly close: () => void;
  /** Resolve once closed and every request in progress has finished; reject if the listening socket fails. The same promise on every call. */
  readonly wait: () => Promise<void>;
};
```

**Addresses**

- `listen` MUST be declared as a non-empty array of addresses, or as `true`. An address MUST be an IP address and a port, an IPv6 address in square brackets, with no host name and no scope identifier. A port in a list MUST be from 1 to 65535.
- Addresses MUST be compared as parsed addresses and ports, and exactly: `0.0.0.0:8080` does not cover `127.0.0.1:8080`, nor the reverse. A listener on an IPv6 address MUST accept IPv6 connections only, so that what is accepted is what was approved.
- `true` allows every address and port. Only then MAY a call ask for port 0, for which the system picks a free port that the listener's `address` tells.
- `tx.listen` MUST resolve once the address accepts connections, and MUST reject when it cannot be used, such as one already in use. An address outside the declared ones MUST be refused with an error naming it, and a malformed request MUST be rejected with a `TypeError`; neither opens anything.
- `tx.listen` MUST be offered to a screen, a command and a provider alike, and in an application driven without a window. [Initial Limits](#initial-limits) bounds the listeners of one plugin, past which a call MUST reject, and the connections of all listeners together. On the web it MUST be refused, saying that this target does not provide the `listen` capability because a browser cannot accept connections.
- A listener MUST NOT keep a command running. A command ends when its value settles, under [Plugin Commands](#plugin-commands), so one that serves awaits the listener's `wait()`.

**The protocol**

- What this section does not say, the host MUST do as HTTP/1.1 ([RFC 9110](https://www.rfc-editor.org/rfc/rfc9110), [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112)) requires of a server. It speaks HTTP/1.1 without TLS, keeps connections open between requests, and offers no protocol upgrade and no `CONNECT`.
- `method` MUST be as sent. `url` MUST be the path and query exactly as sent, or `*` for `OPTIONS *`; a request that names its target as a whole URL gives that URL's path and query, an empty path as `/`, with its authority as `host`. A header sent more than once MUST be joined with `, `, and `cookie` with `; `. Header values are UTF-8 text in both directions, as they are for `tx.fetch`: bytes of a request's header that are not UTF-8 MUST arrive as U+FFFD, as those of a response do.
- The host MUST itself answer a request whose head it cannot accept, with status 400, 408 or 431, without calling the plugin. `answer` is called as soon as the head is accepted, so a body that turns out malformed or cut short is found by the iteration of `body`.
- A connection carries one request at a time, answered in order. The host MUST close it after an answer when the request's body has not wholly arrived by then.
- The host MUST own how a body is framed, and MUST ignore the `connection`, `content-length`, `keep-alive`, `te`, `trailer`, `transfer-encoding` and `upgrade` headers of an answer, so a plugin need not remove them from a response it passes on. Every other header MUST be sent as given, as often as given. `tx.fetch` joins a repeated header into one string, which cannot be split again for `set-cookie`; a plugin that sends several cookies gives an array. The host MAY add `date`. It MUST NOT guess a content type, nor add a header that names `tx` or the plugin.
- An answer to `HEAD`, and one with status 204, 205 or 304, MUST be sent without its body. The iterator of a streamed one is still taken, and is returned at once. An answer to `HEAD` MUST carry the headers the same answer to `GET` would, `content-length` included when the body is text or an array, and MUST leave out `content-length` when the body is streamed and `transfer-encoding` always.

**Answering**

- `answer` MUST be called once for each request, as an asynchronous delivery like a finished `fetch`: requests in progress interleave where they await, and a screen being shown is asked for a new description afterwards, except during a stop, under [Stopping](#stopping). A request is not a key the user pressed.
- `body` of a request MUST follow the rules [Streamed Responses](#streamed-responses) sets for chunks, for holding them and slowing the sender, and for pacing, with a bound of its own in [Initial Limits](#initial-limits). A plugin MAY leave a body unread. Once it leaves the iteration, or calls the iterator's `return` without having started it, the host MUST read and drop what still arrives until the answer is sent, so a client that uploads before it reads is not stuck; a body the plugin does neither with is held at the bound. Its iteration MUST finish once the plugin has taken the whole body or leaves it, and MUST reject once, then finish, when the body is malformed or cut short, or when `wait()` has settled before the plugin took it all.
- The host MUST take a streamed body's iterator, and then send the status and headers, before it asks for the first chunk. It MUST ask for one chunk at a time, only while the bytes not yet sent are under their bound, and MUST send each on without waiting for the next. A `FetchChunk` sends its `bytes`. The bytes of an array, of a streamed body or a whole one, MUST be taken from the plugin's own array as the bound leaves room, costing the plugin's memory no copy. That is the one exception to the rule on changing an array in [Capabilities](#capabilities): a change made before the next chunk is asked for, or before `wait()` settles, MAY reach the client, and an array detached before then fails the answer.
- `wait()` MUST resolve `"sent"` once the whole answer has been handed to the system, and `"left"` when the connection ends before that, whichever side ended it. It MUST NOT reject. The host MUST notice a client that leaves while the answer has nothing to send, too, unless bytes the client sent before leaving are still held for the plugin. A client that ends only its sending side counts as having left. Once the request's body has ended, whole or cut short, the host MUST look whether the client has left before it takes up an answer, and MUST send nothing of the answer to one it finds has left; `wait()` then resolves `"left"`. It need not see that while what the client sent after this request fills the 64 KiB the host reads ahead.
- The host MUST call `return` on a streamed body's iterator, when it has one, as soon as the body will not be sent to its end, without waiting for a pending `next`, and MUST ignore what `return` throws or rejects with. A `FetchStream`'s `body` given as an answer's body is therefore closed when the client leaves. A generator waiting at an `await` runs its `finally` only once it continues, so one that waits on something slow races it against `wait()`. The host MUST NOT call `return` once the plugin has failed or its stop has ended, when no plugin code runs and what the plugin held ends with it.

**Compression**

- An answer whose `gzip` is `true` and that names no `content-encoding` MUST have `accept-encoding` added to its `vary`, whatever its status and whether or not the request accepts gzip. When it has a body and the request accepts gzip, the host MUST compress the body with gzip and set `content-encoding`, and MUST send what each streamed chunk compresses to without holding it back for a later one. It MUST change no other header: a plugin that sets `gzip` answers for its validators, digests and ranges fitting a compressed body.
- An answer to `HEAD` MUST get the headers the same answer to `GET` would get. One with status 204, 205 or 304 is never compressed, and neither is any answer that does not set `gzip`.

**Failures**

- An `answer` that throws or rejects, or that gives something that is not an `Answer`, a streamed body whose iterator cannot be taken, or headers HTTP does not allow or over their bound, MUST be answered with status 500 and a body that says nothing of the cause. A streamed body that fails, or yields something it may not, after the headers were sent MUST have its connection closed without the body being completed, so the client can tell.
- Each such failure MUST be written as one line to standard error, `tx: <plugin> could not answer a <method> request: <message>`, with the source position where known and control characters escaped. The message is the plugin's own text. Of the request the host MUST add nothing but the method, because a path, a query, a header or a body can carry a secret. A failure after the client left MUST be ignored.
- Such a failure MUST NOT be a plugin failure: the plugin, its listeners and its other requests go on. Every other failure under [Isolation](#isolation) stays one, whichever request caused it: a run over the time bound, memory over its bound, and an exception in work the answer did not await.

**Ending**

- `close()` MUST stop accepting connections and requests, close every connection with no request in progress, and let requests in progress finish. A request is in progress once `answer` has been called for it. Called again, `close()` MUST do nothing.
- A listener, one still being opened included, MUST end, and its connections drop, when its plugin fails, is reloaded or exits, or when the command it was made in ends. [Stopping](#stopping) states what happens during a stop. When a reload has ended a listener, its address MUST be free before the plugin starts afresh.
- `Incoming`, `Answer` with a streamed body, and `Listener` are not plain data, and cannot cross to another plugin under [Provided Capabilities](#provided-capabilities).

#### Scenario: A command that serves

- **GIVEN** a plugin approved for `listen` on `127.0.0.1:8080`, whose command listens there and awaits the listener's `wait()`
- **WHEN** the user runs it, a browser requests a page from that address, and the user presses Ctrl+C
- **THEN** the page is what `answer` returned, the command runs until Ctrl+C, and the address is then free

#### Scenario: An address that was not declared

- **GIVEN** the same plugin
- **WHEN** it calls `tx.listen` for `0.0.0.0:8080`
- **THEN** the call is refused with an error naming that address, and nothing listens

#### Scenario: An answer sent as it is made

- **GIVEN** an answer whose body is a generator that yields a line, sleeps for a second and yields another
- **WHEN** a client requests it
- **THEN** the client can read the headers before the first line is made, and the first line before the second is made

#### Scenario: A compressed stream

- **GIVEN** the same answer with `gzip` as `true`
- **WHEN** a client that accepts gzip requests it
- **THEN** the answer is compressed, and the client can decode the first line before the second is made

#### Scenario: The client leaves

- **GIVEN** an answer whose body is the `body` of a streamed `fetch` from a server that has gone silent
- **WHEN** the client closes its connection
- **THEN** `wait()` resolves `"left"`, the connection to that server is closed, and nothing is written to standard error

#### Scenario: One request fails

- **GIVEN** a plugin answering two requests at once, one of which throws an error saying `out of stock` after an await
- **WHEN** it throws
- **THEN** that client receives status 500 with none of the message, one line on standard error holds the plugin's name, the method and `out of stock`, and the other request is answered as usual

#### Scenario: A run that never returns ends the server

- **GIVEN** a command that serves, one of whose answers loops forever
- **WHEN** the run exceeds the bound on one synchronous run
- **THEN** the plugin fails, every connection is dropped, and the command exits 1

### Reading Marketplaces

A plugin MAY read what is installed: to serve the [browser modules](#browser-modules) plugins declare, to show a marketplace's documentation, or to say what is installed and update it.

```ts
type Marketplaces = {
  /** Every installed marketplace, in name order. */
  list(): Promise<readonly InstalledMarketplace[]>;
  /** The bytes of one file. */
  read(file: MarketplaceFile): Promise<Uint8Array>;
  /** One module as JavaScript, with what it imports. */
  module(file: MarketplaceFile): Promise<BrowserModule | ModuleProblem>;
  /** Update one cloned marketplace from its remote. */
  update(marketplace: string): Promise<MarketplaceUpdate>;
};

type InstalledMarketplace = {
  readonly name: string;
  /** True for a referenced local directory. */
  readonly live: boolean;
  /** The full hash of the commit installed; absent for a live one. */
  readonly commit?: string;
  /** Its .tx/config.json as parsed, with members tx does not define; absent when it cannot be read. */
  readonly manifest?: unknown;
  /** The names of its plugins that would not run now, for want of approval or because something they use cannot. */
  readonly withheld: readonly string[];
  /** Those of them that do not wait for their own approval, each with why it would not run. */
  readonly blocked: readonly BlockedPlugin[];
  /** Its plugins that would run now but whose browser module should not be served. */
  readonly withheldWeb: readonly WithheldWeb[];
  /** Why the marketplace is refused or broken, when it is. */
  readonly problem?: string;
};

type BlockedPlugin = {
  readonly plugin: string;
  readonly problem: string;
};

type WithheldWeb = {
  readonly plugin: string;
  /** Why its browser module cannot be served; absent while the module's own approval is missing. */
  readonly problem?: string;
};

type MarketplaceFile = {
  marketplace: string;
  /** Relative to the marketplace's root, with "/" between its parts. */
  path: string;
  /** A full commit hash. Absent: the commit installed. */
  commit?: string;
};

type BrowserModule = { readonly code: string; readonly imports: readonly ModuleImport[] };

type ModuleImport = {
  /** The string the specifier stands for, its escapes resolved. */
  readonly specifier: string;
  readonly dynamic: boolean;
  /** Where the specifier's opening quote or backtick is in the file as written, 1-based, the column in UTF-16 units; absent for an import the source does not contain. */
  readonly line?: number;
  readonly column?: number;
};

type ModuleProblem = {
  readonly problem: string;
  /** The path that was asked for. */
  readonly file: string;
  /** Where in the file as written, 1-based, the column in UTF-16 units; absent when the problem has no place in it. */
  readonly line?: number;
  readonly column?: number;
};

type MarketplaceUpdate = {
  /** The commit installed now. */
  readonly commit: string;
  readonly moved: boolean;
  /** What else tx update would report for it, such as plugins now withheld or a higher version than the one pinned. */
  readonly detail?: string;
};
```

- `marketplaces` MUST be declared as `true`, and MUST be offered to a screen, a command and a provider alike. On the web every member MUST be refused, saying that this target does not provide the `marketplaces` capability because a deployment has no installed marketplaces to read or update.
- `list`, `read` and `module` MUST answer from what the machine holds when they are called, and MUST NOT contact a remote.
- For a clone, the `commit` and `manifest` that `list` gives MUST be those of the commit installed, as [Updates: Marketplace Updates](../updates/index.md#marketplace-updates) defines it, and `read` and `module` MUST answer from the `commit` given, or from the commit installed when it is left out. While an update is applied that is the commit before it or the one after it, never a mix.
- `withheld` MUST be what the host would decide if it loaded the plugins now, as `tx marketplace list` shows it. Plugins load from the checkout, so it can differ from what `manifest` suggests where the checkout was edited. A plugin that serves modules SHOULD NOT serve those of a plugin `withheld` names.
- `blocked` MUST always be present and MUST name each plugin in `withheld` that does not wait for its own approval. Its `problem` MUST say why the plugin would not run and, where the host knows one, what helps. While the plugin's own approval is missing it MUST NOT be named, whatever else is missing too.
- `withheldWeb` MUST always be present and MUST name each plugin that owns its name, is not in `withheld`, and has a browser module that [Provided Capabilities](#provided-capabilities) or [Approval](#approval) holds back. While the module's own approval is missing it MUST carry no `problem`, whatever else is missing too: approval comes first, and the request for it shows what is unsatisfied. Otherwise its `problem` MUST say why the module cannot be served. A plugin that serves modules SHOULD NOT serve those of a plugin it names.
- Reading MUST NOT load a plugin or approve anything.
- `list` MUST include every installed marketplace, one that is refused or broken included. A live marketplace whose manifest cannot be read, or is a link to something the rules for a `path` below do not allow, has a `problem` and no `manifest`.
- Nothing this capability gives a plugin, in a `problem`, a `detail` or a rejection, MAY tell a marketplace's source, its remote's address, what its remote or Git printed, or an absolute path. It names the marketplace, paths relative to its root, commits, and the reason in the host's own words. A rejection MUST repeat an argument only when it is well formed: a `path` that obeys the rule on its parts below, a full hash as `commit`, and as a marketplace's name an ASCII letter or digit followed by ASCII letters, digits, `.`, `_` or `-`.

**Files**

- `path` MUST be one or more parts joined by `/`, none of them empty, `.` or `..`, the first not `.git`, with no NUL and no line break. Symbolic links MUST be followed, and what they lead to MUST be a regular file inside the marketplace and outside its `.git`. These rules are the same for a clone and a live marketplace. Any other path, an unknown marketplace, a missing file, and one over the bound in [Initial Limits](#initial-limits) MUST make the call reject, saying what is wrong.
- A file of a cloned marketplace MUST be read as committed at `commit`, never from the working tree, so one commit and path always give the same bytes.
- `commit` MUST be the commit installed or one that is still kept, under [Updates: Marketplace Updates](../updates/index.md#marketplace-updates). Any other MUST be refused, even when the clone holds it, because it was never installed or is no longer kept.
- A file that exists at the commit but whose content the clone does not hold, because a reduced retrieval under [Minimal Clone Footprint](#minimal-clone-footprint) did not bring it, MUST be refused with an error naming `tx marketplace add --full`. One the clone holds MUST be read, whether or not the manifest names its directory.
- A file of a live marketplace MUST be read as it is at that moment, and a `commit` given for one MUST be refused.

**Modules**

- `module` MUST accept `.ts` and `.mts`, whose types it removes as [Plugin Model](#plugin-model) requires for a plugin; `.tsx`, whose JSX it also compiles to the automatic runtime, importing from `react/jsx-runtime`, or from `<source>/jsx-runtime` when the file names a source with `@jsxImportSource`, and, for a `key` written after spread attributes, `createElement` from `react` or that source itself; no comment in the file selects another runtime; and `.js` and `.mjs`, whose code it MUST return unchanged. Any other extension MUST be refused.
- `imports` MUST have one element for each import left in the returned code, a specifier imported twice listed twice: static imports, re-exports, and each `import()` of a string or of a template without substitutions. Any other `import()` MUST be left out, since what it loads is known only when it runs. Those the source contains come first, in the order they stand in it, and those compiling JSX added come last. The host MUST NOT resolve or rewrite a specifier; a relative one is relative to the `path` that was asked for, links followed or not. An import only of types is gone from the list and the code.
- Source MUST be UTF-8. Source that is not, or that does not parse, MUST resolve with a `ModuleProblem`, not reject: with no position for the first, and with the position where the parser has one for the second. So MUST source that nests brackets deeper than the host can take. A byte order mark at the start of a file counts in no position.
- The work MUST NOT count against the plugin's bound on one synchronous run.
- An `entry` MUST NOT be a `.tsx` file.

**Updating**

- `update` MUST gather and apply the one marketplace named, by the rules [Updates: Marketplace Updates](../updates/index.md#marketplace-updates) and the sections it names set for a cloned marketplace, refusals and validation included. It MUST contact that marketplace's remote and no other, MUST NOT gather or touch any other update item, the executable included even when the name given is `tx`, and MUST NOT approve anything.
- It MUST resolve whether or not the checkout moved, and MUST reject with the reason when the update is blocked or fails. For a live marketplace it MUST reject, since there is nothing to update.
- Updates asked for by the plugins of one process MUST run one at a time, in the order asked. Each is for the marketplace installed under the name when it was asked for, in the state it is in when its turn comes: when that marketplace has been removed or installed again before then, the call MUST reject as for an unknown one.
- When the plugin that asked ends, an update whose checkout has not begun to move MUST be abandoned, leaving the marketplace as it was. One that has begun MUST be finished, even when `tx` exits meanwhile, and no exit or reload waits for it.
- An update MUST NOT reload a running plugin. As after any update, a module or asset it first reads afterwards comes from the new checkout.

#### Scenario: A module served to a page

- **GIVEN** a plugin approved for `marketplaces`, and a marketplace whose `panel.tsx` imports a type and a value from `./data.ts` and contains JSX
- **WHEN** it calls `tx.marketplaces.module` for that file
- **THEN** the code is JavaScript with no JSX, and `imports` lists `./data.ts` once with its position and `react/jsx-runtime` without one

#### Scenario: A page outlives an update

- **GIVEN** a page whose modules were read at the commit a marketplace held, and an update that then moved it
- **WHEN** the page asks for another module of the earlier commit an hour later
- **THEN** the read succeeds with that commit's bytes, while `list` reports the new commit

#### Scenario: A commit that was never installed

- **GIVEN** a clone whose remote was fetched and whose update was blocked
- **WHEN** a plugin reads a file at the fetched commit
- **THEN** the read is refused

#### Scenario: A file that was not brought

- **GIVEN** a marketplace installed with a reduced retrieval, and a file whose content that retrieval did not bring
- **WHEN** a plugin reads that file
- **THEN** the read is refused naming `tx marketplace add --full`, and nothing is sent to the remote

#### Scenario: Reading while an update is validated

- **GIVEN** an update whose target commit has an invalid manifest
- **WHEN** a plugin lists the marketplaces and reads a file while the target is validated, and again after the update has failed
- **THEN** both times it is told of the commit installed all along, and given that commit's manifest and bytes

#### Scenario: Updating from a plugin

- **GIVEN** a cloned marketplace whose remote has a new commit that declares a capability the user has not approved
- **WHEN** a plugin calls `tx.marketplaces.update` with its name
- **THEN** the checkout moves, the result says so and its detail names the plugin now withheld, and nothing is approved

### Provided Capabilities

A plugin MAY provide a capability: a set of named functions that other plugins call. This is how plugins depend on each other — a client for a service, a shared data source, a sign-in helper — without sharing code or state.

```ts
/** What a provider is told about each call. Supplied by the host. */
type Call = { readonly caller: { readonly marketplace: string; readonly plugin: string } };

/** What a provider offers: functions by name. Each receives the call, then the caller's arguments. */
type Provided = Record<string, (call: Call, ...args: any[]) => unknown>;

// In the providing plugin, named `github`:
tx.provide({
  async issues(call, repository: string) { /* uses this plugin's own approved capabilities */ },
});

// In a plugin that declares it uses `github`, called from a command, a key or a view:
const github = tx.use<{ issues(repository: string): Promise<Issue[]> }>("github");
tx.command(async () => {
  const open = await github.issues("fx/tx");
});
```

- A plugin's manifest entry MAY declare `provides`, an object carrying a `version` that is a semantic version, and MAY declare `uses`, a non-empty object mapping the name of each plugin it uses to the range of that plugin's versions it accepts. A plugin with a [browser module](#browser-modules) MAY also declare `webUses`, of the same shape, for the plugins only that module uses; what `uses` names counts for the module too. `webUses` without `web`, and a name in both `uses` and `webUses`, MUST make the manifest invalid. Ranges are read by the grammar [Marketplace Compatibility](#marketplace-compatibility) defines. Any other shape, and a plugin naming itself, MUST make the manifest invalid.
- A plugin provides at most one capability, and it is named by the plugin's own name. A plugin that declares `provides` and an `entry` MUST offer its functions by calling `tx.provide` once while its entry module evaluates; declaring without offering, or offering without declaring, MUST be a plugin failure.
- `tx.use` MUST be given a name the plugin's `uses` declares, and MUST otherwise be refused with an error naming it. What it returns has a function for every name called on it except `then`, which MUST read as undefined so that the value can be awaited; each function sends a call to the provider and returns a promise of the result. `then` is reserved: a function a provider offers under that name cannot be called through `tx.use`.
- A call made through `tx.use` to a provider with an `entry` while the calling plugin's entry module evaluates MUST be delivered once evaluation has finished. When evaluation cannot finish because it awaits such a call, every call made through `tx.use` that has not yet been delivered MUST reject with an error saying that `tx.use` is answered only after the entry module has evaluated, MUST NOT be delivered afterwards, and evaluation MUST continue; if it still cannot finish, the plugin fails to load as an entry module that never finishes. The members of [Capabilities](#capabilities) are not affected by this rule.
- The provider of a name MUST be the plugin that owns that name under [Plugin Names](#plugin-names). Which plugin provides what, and whether every `uses` and `webUses` is satisfied, MUST be decided from manifests alone, without loading any plugin.
- A plugin MUST NOT run while something it uses cannot: no installed plugin owns the name, the owner declares no `provides`, the owner's version is outside the accepted range, the owner is itself refused or withheld, or the declarations form a cycle. The diagnostic MUST name the plugin that is needed, the range that was asked for, what was found, and the remedy, which for a withheld provider names the command that approves it. The host MUST NOT install, update, or approve anything in order to satisfy a `uses` or a `webUses`.
- `webUses` MUST NOT affect whether a plugin runs, its own or that of a plugin that uses it: a cycle that keeps a plugin from running is one of `uses` alone, and `tx.use` MUST refuse a name only `webUses` declares.
- A browser module SHOULD NOT be served while its plugin would not run, or while something the module needs is not to be had. It needs what `uses` and `webUses` of its plugin name and, through each provider, what that provider's `uses` and `webUses` name. Something is not to be had for the reasons that keep a plugin from running, a cycle being one of `uses` and `webUses` taken together, and when a provider's own browser module is held back. The host serves no module; it MUST report such a one in `tx marketplace list`, in the output of `add` and `install`, and in `withheldWeb` under [Reading Marketplaces](#reading-marketplaces): as withheld while the module's own approval is missing, and otherwise with the reason.
- A provider that declares no `entry` satisfies a `uses` like any other: its `version` describes what its browser module exports. It offers no functions to plugin code, so `tx.use` MUST return as usual and every call made through it MUST reject with `tx.use is refused: <name> declares no entry, so it offers no functions here`, decided from the provider's manifest as it was last read, which is the same for every caller, and loading nothing. That refusal comes first: it is given while the caller's entry module evaluates and during a stop as at any other time.
- Arguments and results MUST be plain data and MUST cross as copies; a function, a class instance, or anything else that is not plain data MUST make the call reject. A call to a function the provider does not offer MUST reject with an error naming it. The size of a call's arguments and of its result is bounded.
- Every call MUST carry the identity of the calling plugin, supplied by the host. A caller MUST NOT be able to set or alter it.
- The host MUST NOT load a plugin because another plugin declares that it uses it. A provider with an `entry` that is not already running MUST be loaded when a call first reaches it, except before a stop under way has finished, when [Stopping](#stopping) refuses the call instead. It runs in its own isolate under [Isolation](#isolation), and there MUST be exactly one running instance of a plugin per running `tx`: every caller reaches the same instance, and so do the plugin's own screen and command when it has them.
- Calls MUST be delivered to a provider in the order they were made. A call lasts until the value the provider's function returned settles.
- A provider acts with its own approved capabilities and no others. Using a provider MUST NOT give the caller any capability: the caller receives results, and nothing else.
- A provider answering a call is not answering a key and is not showing a screen. The `clipboard` capability's key-press rule is therefore not met by a call, and the members of `tx` that show something are refused, as [Dialogs: Dialog Forms](../dialogs/index.md#dialog-forms) states. A provider MAY return [UI](../ui/) description nodes as data for the caller to place in its own screen; it MUST NOT be able to draw on a caller's screen.
- An exception or rejection in a provider's function MUST reject the caller's promise with the provider's message, and MUST NOT be a plugin failure of the caller. When a provider itself fails, every call waiting on it MUST reject, the callers MUST keep running, and the next call MUST start the provider afresh, from its definition as it was last loaded or reloaded, unless a stop under way has not yet finished, until which [Stopping](#stopping) refuses that call from every caller, and the first call once it has finished starts it afresh. A provider that fails while a stop that ends it is in progress is reported as Stopping states.
- Reloading a plugin, per [Architecture: Application Shell](../architecture/index.md#application-shell), MUST also read again the manifest of every provider it uses, directly or through other providers, and stop each of them that is running with the reloaded plugin, under [Stopping](#stopping), so that an edited provider takes effect. Such a provider goes on answering calls until that stop ends. A call another plugin was still waiting on from it then MUST reject, exactly as when a provider fails. The reload itself MUST NOT start a provider: once the stop has finished, the first call to one with an `entry` starts it afresh.
- Removing a marketplace SHOULD report the plugins of other marketplaces that use what it provides, and say so when only a plugin's browser module does.
- Provided capabilities MUST work the same on every target and in headless commands, where the providers a command uses run in the same process for as long as the command does.
- A provider's `version` is its author's promise: changing a provided function so that existing callers break SHOULD be released as a new major version.

#### Scenario: One plugin uses another

- **GIVEN** a plugin `github` that provides version `1.2.0` and is approved for `fetch` to one origin, and a plugin `issues` that declares `"uses": { "github": "^1.0.0" }` and no capability of its own, both approved
- **WHEN** `issues` is opened and calls a function of `github`
- **THEN** `github` is loaded on that first call, makes its request under its own approval, and `issues` receives the result as a copy

#### Scenario: Only the browser module misses its provider

- **GIVEN** an approved plugin `notes` with an `entry`, a `web` and `"webUses": { "widgets": "^1.0.0" }`, and no installed plugin named `widgets`
- **WHEN** the user runs `tx notes` and then `tx marketplace list`
- **THEN** the command runs as if `webUses` were not there, and the listing says that the browser module of `notes` cannot be served, and why

#### Scenario: Using a provider grants nothing else

- **GIVEN** the same two plugins
- **WHEN** `issues` calls `tx.fetch` itself
- **THEN** the call is refused, although the provider it uses is approved for `fetch`

#### Scenario: Something a plugin uses is missing

- **GIVEN** a plugin that declares `"uses": { "github": "^2.0.0" }` when no installed plugin is named `github`, or the installed one provides `1.2.0`
- **WHEN** the plugin is asked for
- **THEN** it does not run, the diagnostic names `github`, `^2.0.0` and what was found, and nothing was installed or updated

#### Scenario: A failing provider is contained

- **GIVEN** a plugin waiting on a call to a provider whose function throws
- **WHEN** the function throws
- **THEN** the caller's promise rejects with the provider's message, the caller's screen keeps working, and a later call to the provider succeeds

#### Scenario: The provider knows who is calling

- **GIVEN** a provider that returns the caller it was told about
- **WHEN** two plugins of different marketplaces call it
- **THEN** each receives its own marketplace and plugin name, and neither could have supplied another's

### Stopping

A plugin keeps what it has not yet written in memory: a draft, a cursor, a cache. When `tx` stops it on purpose, the plugin is told first and given a moment to save.

```ts
/** Called once when tx stops the plugin on purpose. tx waits for the promise it returns, within a bound. */
stopping(handler: () => void | Promise<void>): void;
```

A *stop* is `tx` ending running plugins on purpose. There are exactly these:

| Stop | Plugins it stops |
|---|---|
| Quitting the application: F10, a request to close the window, or SIGINT or SIGTERM, under [Architecture: Application Shell](../architecture/index.md#application-shell) and [Architecture: Command Line](../architecture/index.md#command-line) | Every running plugin |
| Reloading a plugin, under [Architecture: Application Shell](../architecture/index.md#application-shell) | That plugin and the running providers it uses, directly or through other providers |
| A headless command ending, because the value it returned settled without the command handing over to its screen, or because SIGINT or SIGTERM arrived while it ran | Every running plugin of the process |
| On the web, the page being discarded, under the rules for the web below | Every running plugin of the page |

- `tx.stopping(handler)` MUST register the plugin's stop handler. It MUST be called while the entry module evaluates and at most once: calling it afterwards, or a second time, MUST be a plugin failure, exactly as for `tx.mount`, `tx.command` and `tx.provide`. A `handler` that is not a function MUST make the call throw. Registering a handler offers nothing: a plugin that registers one and offers no screen, command or provided capability still fails under [Plugin Model](#plugin-model).
- Registering and being notified MUST need no capability and no declaration, and MUST be offered on every target, to a screen, a provider and a command alike.
- The plugins a stop *notifies* are those it ends that registered a handler, whose entry module finished evaluating, and that have not failed. Each plugin MUST be given the notice at most once.
- `tx` MUST NOT give the notice on any other occasion. Returning to the home screen, opening another plugin, and a command handing over to its screen leave the plugin running and are not stops. A plugin failure is not a stop: a plugin that has failed MUST NOT be given the notice, and neither is a provider started afresh because it failed. Nothing can be run when the process is killed, crashes or loses power.
- A stop begins at the moment it is asked for: F10 is pressed, the window is asked to close, a signal arrives, F8 is pressed, or a command's value settles. The bound is measured from then, wherever the plugin's code is at that moment. `tx` runs one plugin's code at a time, so a run in progress then goes on, its time counting against the stop's bound, until it returns, exceeds the bound on one synchronous run, or, when it is a run of a plugin the stop ends, the stop ends.
- `tx` MUST call the handlers one at a time, each as its own run: first that of the plugin the stop is about — the plugin on screen for a quit or a reload, the command's plugin at the end of a command — and then those of the other plugins it notifies, in the order they started. Each handler MUST be called as soon as the previous handler's run has returned, without waiting for a promise it returned. Between those runs and after them, `tx` MUST go on running every plugin being stopped as at any other time: what one was waiting on is still delivered, and each answers calls from other plugins, including others being stopped.
- The stop ends when every handler has been called and has returned something other than a promise or had its promise settle, or when the bound [Initial Limits](#initial-limits) sets has passed since the stop was asked for, whichever comes first; a stop that notifies no plugin ends at once. The bound is for the whole stop, not for each plugin. A handler not yet called when the bound passes MUST NOT be called. The bound limits the code of the plugins the stop ends: a run of one of them still going when it passes MUST be stopped then, and none of their code runs after the stop ends. Their code therefore never delays an exit or a reload by more than the bound after it was asked for; only the storage work below may go on after it.
- A stop has *finished* once it has ended and the storage work below is done. `tx` MUST exit, or start the reloaded plugin afresh, as soon as the stop has finished. A reload is the only stop that leaves plugins running; their code is not the stop's to cut short, so the reloaded plugin starts afresh once a run of theirs still going has returned.
- Repeating the request that began a stop MUST end it at once, as the bound passing would: another F10, request to close the window, SIGINT or SIGTERM during a quit or at the end of a command, and another F8 during a reload. A run of a plugin the stop ends that is going when the stop ends, by the bound or by a repeated request, MUST be stopped then, without waiting for it to return, a run that was already in progress when the stop was asked for included. A run that is inside a host storage operation when the stop ends — on the desktop a write or removal is performed inside the run that asks for it — runs no plugin code meanwhile: the operation is finished, as storage work that may outlast the bound, and the run MUST be stopped the moment control would return to its code, by the stop and not as a failure of the bound on one synchronous run, so that no plugin code runs after the stop has ended. The bound and a repeated request MUST NOT stop a run of a plugin the stop does not end: it goes on under its own bound on one synchronous run and the rules of any other time, and exceeding that bound is that plugin's own failure, as it would be without the stop. Because a quit ends every plugin, this matters only for a reload, which MUST NOT disturb a plugin other than the reloaded one and its providers, as [Architecture: Application Shell](../architecture/index.md#application-shell) requires. A quit asked for during a reload, before the reloaded plugin has started afresh — F10, a request to close the window, SIGINT or SIGTERM, or on the web the page being discarded — MUST end the reload's stop at once, exactly as a repeated F8 would: the reloaded plugin and its providers have their code stopped, are not notified again, and a handler of theirs not yet called is never called; their storage requests that reached `tx` are processed under the next rule; and nothing the reload ended is started afresh. The quit is then a stop of its own over every plugin still running, which notifies the plugins the reload left running, with its bound measured from the moment the quit was asked for. On the web it follows the rules for the page being discarded below, and waits for nothing.
- Every `tx.storage` write and removal that reached `tx` before the stop ended MUST be processed, in the order asked, before `tx` exits and before the reloaded plugin or any provider it uses is started afresh, whatever later becomes of the run that asked for it — it returns, fails, or is stopped by the bound or a repeated request — and even when processing them takes `tx` past the bound or past a repeated request. A request reaches `tx` when the host takes it up: on the desktop as the plugin makes it, and on the web when the page takes the worker's message carrying it, which it does as those messages arrive. A request that had not reached `tx` when the stop ended — on the web, one the page had not taken when it ended the plugin's worker — MUST NOT be processed. Processing is what it is at any other time, under [Config: Plugin Storage](../config/index.md#plugin-storage) and [Config: Reading and Writing](../config/index.md#reading-and-writing): a write or removal the host accepts is performed and replaces the key's value whole, and one that is refused — by a plugin not approved for `storage`, or over a bound — or that fails rejects and changes nothing. Its outcome reaches the plugin only while the stop has not ended. A write already being performed is finished, and is never cut short. Stopping a plugin's code never waits for this work beyond an operation its run is inside, under the rule above: no plugin code runs after the stop has ended, and only the exit and the fresh start wait for the rest of the storage work to be done. Because a write replaces a value whole, a process killed even while one is performed leaves the key's previous value or its new one.
- While a plugin is being stopped, every member of `tx` MUST behave as at any other time, except for the refusal of a call that would start a provider, in the next rule, and:
  - `tx.select`, `tx.input` and `tx.grid.select` MUST be refused, because nothing is shown during a stop; a dialog already open stays unanswered.
  - A command's `open` MUST be refused, because the process is ending.
  - `tx.clipboard.write`, `tx.browse` and `tx.plugins.open` MUST be refused from the moment the stop is asked for, even in a run still answering a key the user pressed before it, such as a run already in progress then. No key, pointer event or paste is delivered during a stop, as [Architecture: Application Shell](../architecture/index.md#application-shell) states, so no later run answers one either. A plugin a reload leaves running is not being stopped, and their rules apply to it as at any other time.
  - `tx.listen` MUST be refused, a call still opening an address MUST reject with nothing accepted on it, and a listener the plugin has MUST accept no request from the moment the stop is asked for. Requests in progress go on being answered until the stop ends.
- From the moment a stop is asked for until it has finished — while it waits, and after it has ended while its storage work is done — `tx` MUST NOT start a provider, or start one afresh, for any caller: a plugin being stopped, and a plugin a reload leaves running, alike. A call through `tx.use` from any plugin to a provider with an `entry` that is not running — never started, failed before the stop, or failed during it — MUST reject with an error saying that `tx` is stopping. A call to a provider that is running, one being stopped included, MUST be delivered as at any other time. Once the stop has finished, the first call to a provider with an `entry` starts it under [Provided Capabilities](#provided-capabilities), afresh when it failed or the reload retired it. Only a reload leaves plugins running to make a call between a stop's end and its finish: at a quit or the end of a command no plugin's code runs after the stop ends, and `tx` exits once it has finished.
- A plugin being stopped is asked for no description, and the chunks of a streamed response are not held for one to be drawn, under [UI: Screens](../ui/index.md#screens); a handler reading a stream takes its chunks as they arrive.
- For a plugin given the notice, whatever this spec ends when a plugin is reloaded or exits, or when its command ends — a pending sleep, an open stream, a request still in flight, a listener with its requests in progress, a running program — ends when the stop ends instead, whether it was begun before the notice or during it.
- A plugin can fail while a stop that ends it is in progress: its handler throws, returns a promise that rejects or exceeds the bound on one synchronous run, or any other run of its own — answering a call, continuing after an asynchronous result, a command's value settling after a signal, or a run already in progress when the stop was asked for — meets a plugin failure under [Isolation](#isolation). The failure ends that plugin as it would at any other time: none of its code runs again, its handler is never called if it has not been, and calls waiting on it reject as [Provided Capabilities](#provided-capabilities) states. Such a failure, a handler still pending when the stop ends, and a handler the stop ended before calling MUST NOT be shown as a diagnostic or change the exit status, and none of them affects another plugin's notice. On the desktop `tx` MUST write one line to standard error for each, naming the plugin and what happened: the failure's message, with its source position where known; that the handler did not finish before the stop ended; or that the stop ended before it was notified. On the web it MUST write that line to the browser's console. A run that the stop's bound or a repeated request stops is not a failure and has no line of its own. A plugin a reload leaves running is not being stopped: its failure during the reload's wait MUST be reported as at any other time, under [Isolation](#isolation).

On the web, a reload is a stop as on the desktop, because the page that waits stays open. Closing, reloading or leaving the page is not one `tx` can wait for:

- When the page is hidden and is not being kept in the browser's back-forward cache, the page MUST send the notice to every running plugin that registered a handler and has not already been notified, and MUST NOT wait for it. A page discarded during a reload ends that reload's stop first, as a quit does under the rules above. The browser may end a plugin before or while its handler runs, and nothing a handler asks of `tx` afterwards, storage writes included, is guaranteed to be done.
- A `tx.storage` write whose promise resolved before the page was hidden MUST still hold its value when the page is next opened.
- Hiding the page in any other way — showing another tab, minimising the window — MUST NOT give the notice. A page kept in the back-forward cache is frozen with its plugins, not stopped, and they continue when it is shown again; when the browser later discards it from that cache, no notice is given.

#### Scenario: Saving on quit

- **GIVEN** a plugin approved for `storage` that keeps a draft in memory as the user types, and whose stop handler writes the draft under `draft`
- **WHEN** the user types a line and presses F10
- **THEN** the handler is called once, the value under `draft` is the line typed, and the process exits 0 once the handler's promise has settled, without waiting for the bound

#### Scenario: A handler that never finishes

- **GIVEN** a plugin whose stop handler returns a promise that never settles
- **WHEN** the user presses F10
- **THEN** the process exits 0 when the bound has passed since F10 and not before, and standard error names the plugin and says it did not finish before the stop ended

#### Scenario: A run in progress counts against the bound

- **GIVEN** a plugin whose key handler runs synchronously for 900 milliseconds, and whose stop handler returns a promise that never settles
- **WHEN** the user presses the key, and presses F10 300 milliseconds later
- **THEN** the stop handler is called once the key's run has returned, 600 milliseconds after F10, and the process exits when the bound has passed since F10, not since the key's run returned

#### Scenario: Pressing F10 again ends the wait

- **GIVEN** the same plugin
- **WHEN** the user presses F10, and F10 again half a second later
- **THEN** the process exits at the second press

#### Scenario: Pressing F10 again stops a busy plugin at once

- **GIVEN** a plugin with a stop handler whose key handler runs synchronously for 900 milliseconds
- **WHEN** the user presses the key, F10 100 milliseconds later, and F10 again 200 milliseconds after that
- **THEN** the key's run is stopped at the second F10 without running to its end, the stop handler is never called, standard error names the plugin as not notified before the stop ended, and the process exits at the second press

#### Scenario: Quitting during a reload

- **GIVEN** `notes` on screen, approved for `storage`, with a stop handler that asks to write `"saved"` under `draft` and then awaits a promise that never settles; and `clock`, approved for `storage`, which the user opened and then left by opening `notes` through a launcher, with a stop handler that writes its count
- **WHEN** the user presses F8 on `notes`, and F10 500 milliseconds later
- **THEN** the reload's stop ends at F10 with standard error naming `notes` as not finishing, `notes`'s handler is not called again and `notes` is not started afresh, `clock`'s handler is called once, both writes land, and the process exits 0 once `clock`'s handler has settled, which is before the bound has passed since F10

#### Scenario: A reload leaves another plugin's run alone

- **GIVEN** a plugin `clock` the user opened and then left by opening `notes` through a launcher, where `clock` keeps a count in memory and, each time a sleep it awaits resolves, runs synchronously for 900 milliseconds before sleeping again; and `notes`, on screen, with a stop handler
- **WHEN** one of `clock`'s runs begins, the user presses F8 on `notes` 100 milliseconds later, and F8 again 100 milliseconds after that
- **THEN** `clock`'s run goes on to its end and is not reported as a failure, the stop ends at the second F8 with `notes`'s handler never called and standard error naming `notes` as not notified before the stop ended, `notes` starts afresh once `clock`'s run has returned, and `clock` shows its count unchanged when the user returns to it

#### Scenario: A write refused while stopping changes nothing

- **GIVEN** a plugin approved for `storage` holding `"old"` under `draft`, whose stop handler writes a value larger than one value's bound under `draft`, then writes `"new"` under `note`
- **WHEN** the user presses F10
- **THEN** the first write rejects as it would at any other time and `draft` still holds `"old"`, `note` holds `"new"`, and the process exits once the handler has settled

#### Scenario: Reloading saves through a provider

- **GIVEN** a plugin `notes` approved for nothing, using a provider `vault` approved for `storage` that `notes` has already called, each with a stop handler, where `notes`'s handler calls a function of `vault` that writes a value and `vault`'s handler writes another
- **WHEN** the user presses F8 on `notes`
- **THEN** both handlers are called, `vault` answers the call made from `notes`'s handler, both values are written before the reloaded `notes` evaluates its entry module, and the next call to `vault` starts it afresh

#### Scenario: Handlers are called in turn within the bound

- **GIVEN** a plugin `a` on screen and plugins `b`, `c` and `d` started after it in that order, each with a stop handler that runs synchronously for 800 milliseconds, and no plugin code running
- **WHEN** the user presses F10
- **THEN** the handlers of `a` and `b` run to the end, the run of `c`'s handler is stopped when the bound passes, `d`'s handler is never called, standard error names `c` as not finishing and `d` as not notified before the stop ended, and the process exits 0 when the bound has passed

#### Scenario: A write made before a run is stopped is kept

- **GIVEN** a plugin approved for `storage` holding `"old"` under `draft`, whose stop handler asks to write `"saved"` under `draft` and then, without awaiting the write, runs synchronously for 900 milliseconds
- **WHEN** the user presses F10, and presses it again 500 milliseconds later
- **THEN** the handler's run is stopped at the second press without running to its end, standard error names the plugin as not finishing, the process exits once the write is done, and a later read of `draft` resolves with `"saved"`

#### Scenario: A busy plugin on the web is stopped on time while its write finishes

- **GIVEN** a plugin approved for `storage` on the web, whose stop handler asks to write a value under `draft` and then, without awaiting the write, runs synchronously for 900 milliseconds, where performing the write takes longer than a second
- **WHEN** the user presses F8, and presses it again 500 milliseconds later
- **THEN** the handler's run is stopped at the second press, the write is finished after it, and the reloaded plugin starts only once the write is done and reads the value

#### Scenario: A slow write outlasts the bound

- **GIVEN** a plugin approved for `storage` whose stop handler writes a value of 4 MiB after a synchronous run of 900 milliseconds, where performing the write takes longer than what remains of the bound
- **WHEN** the user presses F10, and presses it again while the write is being performed
- **THEN** the write is finished before the process exits, after the bound has passed; on the desktop, where the write is performed inside the handler's run, that run is stopped as soon as the write returns, runs none of its code after the second press, and is not reported as a failure; and a later read resolves with the whole value

#### Scenario: A provider is not started while a reload's write is processed

- **GIVEN** on the web, `notes` on screen, approved for `storage`, using a provider `vault` that it has already called, whose stop handler asks to write a value under `draft`, where performing the write takes longer than a second, and then awaits a promise that never settles; and `clock`, which the user opened and then left by opening `notes` through a launcher, and which calls a function of `vault` each time a sleep it awaits resolves
- **WHEN** the user presses F8 on `notes`, and presses it again 500 milliseconds later
- **THEN** the stop ends at the second press; a call `clock` makes after that while the write is still being performed rejects with an error saying that `tx` is stopping, and `vault` is not loaded for it; `notes` starts afresh once the write is done; and the first call `clock` makes after that starts `vault` afresh and resolves

#### Scenario: A provider is not started during a stop

- **GIVEN** a plugin `notes` that uses a provider `vault` which is not running, and whose stop handler calls a function of `vault`
- **WHEN** the user presses F10
- **THEN** the call rejects with an error saying that `tx` is stopping, `vault` is never loaded, and the process exits once the handler has settled

#### Scenario: A plugin a reload leaves running cannot restart a provider during the stop

- **GIVEN** `notes` on screen, using a provider `vault` that it has already called, where `notes`'s stop handler calls a function of `vault` that runs forever and then awaits a promise that never settles; and `clock`, which the user opened and then left by opening `notes` through a launcher, and which calls another function of `vault` each time a sleep it awaits resolves
- **WHEN** the user presses F8 on `notes`
- **THEN** `vault` fails when that run exceeds the bound on one synchronous run; a call `clock` makes after that and before the stop has finished rejects with an error saying that `tx` is stopping, `vault` is not loaded for it, and `clock` keeps running; `notes` starts afresh when the bound has passed since F8; and the first call `clock` makes after that starts `vault` afresh and resolves

#### Scenario: A stream is read while stopping

- **GIVEN** a plugin approved for `fetch` whose stop handler streams a response of three chunks a hundred milliseconds apart and writes what it read
- **WHEN** the user presses F10
- **THEN** each chunk reaches the handler as it arrives, with no description drawn, the value written holds all three, and the process exits once the handler has settled

#### Scenario: Leaving a screen is not a stop

- **GIVEN** a plugin with a stop handler that counts its calls in storage
- **WHEN** the user presses F9, opens another plugin through a launcher, returns to the first, and then presses F10
- **THEN** the handler has been called exactly once, at F10

#### Scenario: A failed plugin is not notified

- **GIVEN** a plugin with a stop handler whose key handler throws
- **WHEN** the user presses the key, and then F10
- **THEN** the diagnostic replaces its screen, the stop handler is never called, and the process exits at once

#### Scenario: A command saves before it exits

- **GIVEN** a plugin approved for `storage` whose command returns 3 and whose stop handler awaits a write
- **WHEN** the user runs the command
- **THEN** the value is written, and the process exits with status 3 once the handler's promise has settled

#### Scenario: An interrupted command

- **GIVEN** a plugin whose command waits on standard input and whose stop handler writes a value
- **WHEN** the process is sent SIGTERM while the command waits
- **THEN** the handler is called, the value is written, and the process exits with status 143

#### Scenario: A handler that throws changes nothing

- **GIVEN** a plugin whose command returns 0 and whose stop handler throws `"disk full"`
- **WHEN** the user runs the command
- **THEN** the process exits 0, and standard error carries one line naming the plugin and `disk full`

#### Scenario: A provider that fails while stopping is not shown

- **GIVEN** a plugin `notes` on screen, using a provider `vault` that `notes` has already called, where `notes`'s stop handler calls a function of `vault` that runs forever and then awaits a write
- **WHEN** the user presses F8 on `notes`
- **THEN** `vault` is stopped when that run exceeds the bound on one synchronous run, the call from `notes`'s handler rejects and its write lands, standard error carries one line naming `vault` and the exceeded bound, no diagnostic is shown, and `notes` starts afresh on its screen once its handler has settled

#### Scenario: A plugin a reload leaves running fails as usual

- **GIVEN** a plugin `clock` the user opened and then left by opening `notes` through a launcher, where each time a sleep `clock` awaits resolves it runs forever; and `notes`, on screen, with a stop handler whose promise never settles
- **WHEN** one of `clock`'s runs begins, and the user presses F8 on `notes` 100 milliseconds later
- **THEN** `clock` is stopped when its run exceeds the bound on one synchronous run, standard error carries no line naming `clock`, `notes` starts afresh when the bound has passed since F8, and returning to `clock` shows the diagnostic in place of its screen

#### Scenario: A key pressed before the stop no longer counts

- **GIVEN** a plugin approved for `clipboard`, `browse` and `plugins`, with a stop handler that returns at once, whose handler for a key runs synchronously for 300 milliseconds and then writes to the clipboard, opens an address and opens another plugin
- **WHEN** the user presses the key, and presses F10 100 milliseconds later
- **THEN** the key's run goes on to its end, all three calls are refused, the clipboard is unchanged, no address and no plugin is opened, and the process exits once the stop handler has returned

#### Scenario: Nothing is shown during a stop

- **GIVEN** a plugin whose stop handler calls `tx.input` and then `tx.clipboard.write`
- **WHEN** the user presses F10
- **THEN** both calls are refused, nothing is drawn, and the process exits once the handler has settled

#### Scenario: A registration after evaluation fails

- **GIVEN** a plugin whose key handler calls `tx.stopping`, and another whose entry module calls it twice
- **WHEN** the first plugin's key is pressed, and the second plugin is opened
- **THEN** the first fails with a diagnostic saying `tx.stopping` was called after the entry module finished evaluating, and the second with one saying it was called more than once

#### Scenario: Closing the page during a reload

- **GIVEN** on the web, `notes` on screen with a stop handler whose promise never settles, and `clock`, which the user opened and then left by opening `notes` through a launcher, with a stop handler
- **WHEN** the user presses F8 on `notes`, and closes the page 500 milliseconds later
- **THEN** the page sends the notice to `clock` and not again to `notes`, and waits for neither

#### Scenario: A reload on the web waits for the handler

- **GIVEN** a plugin approved for `storage` on the web, whose stop handler awaits a write
- **WHEN** the user presses F8
- **THEN** the write has landed before the reloaded plugin starts, and the reloaded plugin reads the value

#### Scenario: A page that closes keeps what was written

- **GIVEN** a plugin approved for `storage` on the web whose key handler writes a value and shows when the write has resolved
- **WHEN** the write has resolved, and the user closes the page and opens the deployment again
- **THEN** the plugin reads the value

#### Scenario: Another tab is not a stop

- **GIVEN** a plugin on the web with a stop handler that counts its calls in storage
- **WHEN** the user shows another tab and comes back
- **THEN** the handler has not been called, and the plugin goes on as it was

### Approval

- A plugin MUST NOT run while its manifest declares, for it, a capability or a `uses` the user has not approved. A plugin that declares neither needs no approval to run, and a bound at or below its default needs none. A provider named in `webUses`, and what a provider named in `uses` can reach only through the `webUses` of others, need the user's approval for the browser module: until it is given, the module is withheld and the plugin runs. A plugin without `web` is asked for nothing on account of the `webUses` of others; what it needs approved for its capabilities and its `uses` stays as stated.
- Approval MUST be an explicit act of the user who will run the plugin: a confirmation given interactively, or an option given on the command that states the intent. It MUST NOT be inferred from installing, updating, or having approved something else.
- What is approved MUST be exactly what was shown. Each request for approval MUST show, for every plugin in the marketplace that declares something to approve: the plugin's name; each capability; for `fetch`, every declared origin, or, when `fetch` is declared as `true`, a plain statement that the plugin can send requests to any address, including addresses on the user's own machine and network; for `listen`, `listen: accept HTTP requests on these addresses` with every declared address, each followed by `(this machine only, including web pages open in a browser on it)` when it is a loopback address and `(any machine that can reach this one)` otherwise, or, when `listen` is declared as `true`, `listen: accept HTTP requests on any address and port, including from other machines that can reach this one`; for `images`, every declared origin, or, when `images` is declared as `true`, a plain statement that the plugin can load and show pictures from any `https` address, including addresses on the user's own machine and network; every program name for `exec`, with a statement that the program runs with the user's permissions; for `audio`, a statement that the plugin can play sound; for `marketplaces`, `marketplaces: read every file of your installed marketplaces, private ones and local directories included, and update them from their remotes`; for storage bounds above their defaults, the bounds declared, as `storage value: up to 128 MiB` and `storage total: up to 512 MiB`; for `memory` or `response` above its default, the bound declared, as `memory: up to 256 MiB` or `response: fetch responses up to 16 MiB`; and, for every plugin it uses, that plugin's name, the marketplace that provides it, and what that provider is itself approved to reach, including through the plugins it uses in turn. For a plugin with `web` it MUST show the same, marked `its browser module uses`, for each provider in `webUses`, and for each in `uses` that can reach more through `webUses` than without, or that is part of a cycle only together with `webUses`. For a plugin that declares `web` and has something to approve, the request MUST also show `web: its browser module may share a page with other plugins' modules; a page does not keep them apart, so whatever it lets one reach, over the network included, all can`. That line is information, not something approved or recorded.
- A `uses` or `webUses` whose provider cannot be shown — because [Provided Capabilities](#provided-capabilities) finds it missing, not providing, outside the accepted range, refused, or part of a cycle — MUST be shown as unsatisfied and MUST NOT be approved, by a confirmation or by `--approve`. The plugin's capabilities MAY still be approved. Once the provider can be shown, the plugin MUST stay withheld until the user approves that `uses`, or for a `webUses` its browser module.
- The host MUST record, per marketplace and plugin, the capabilities approved and, for each plugin it uses, the marketplace that provided it and what that provider was shown as able to reach. It MUST record what was shown for the browser module apart from the rest. A record MUST hold nothing else. Approving what only a plugin's browser module waits for MUST leave the capabilities and the `uses` the record holds for that plugin when the user confirms exactly as they are, also where the manifest or a provider has since come to declare less, and MUST replace only what it holds for the module.
- An entry of a record that this `tx` cannot read MUST count as approving nothing for its plugin, which is then treated exactly as a plugin that was never approved: withheld until approved again when it declares a capability or a `uses`, and run without approval when it declares neither. Such an entry MUST NOT keep the other entries of the record from being read. Writing the record MAY drop such an entry; it MUST keep every entry that was read. When only what an entry records for the browser module cannot be read, in whole or for one provider, that part alone MUST count as absent.
- When a marketplace's manifest later declares, for a plugin, a capability, origin, address, program or `uses` outside what is recorded, or a bound above both its default and what is recorded, that plugin MUST be withheld until the user approves the new declaration. A list of origins or addresses replaced by `true` is a wider declaration, and `true` replaced by a list only removes. A declaration that only removes something needs no new approval. What a plugin may reach MUST be settled when it is loaded, from the declaration and the approval as they then stand: a plugin loaded after its declaration narrows has the narrower reach, and a running plugin keeps the reach it was loaded with until it is reloaded or `tx` exits.
- When it later declares a `webUses` outside what is recorded, the plugin's browser module alone MUST be withheld until the user approves it. Moving a name from `uses` to `webUses` declares nothing wider and needs no new approval; moving it from `webUses` to `uses` does.
- When the plugin that owns a used name comes to belong to a different marketplace than the one recorded, the using plugin MUST be withheld until the user approves the new provider, or its browser module alone when the name is in `webUses`.
- When a plugin it uses comes to be able to reach more than the record shows for it — because that provider's own approval widened, or the approval of a plugin that provider uses did — the using plugin MUST be withheld until the user approves the wider reach, or its browser module alone when only that can use what was added.
- A request to approve a widened declaration of a provider MUST also show the installed plugins that use it, directly or through other plugins, since what they can cause widens with it, and MUST say so where only a plugin's browser module is affected. A plugin whose browser module alone the same request asks for is shown among them when what running it can cause widens. Approving that request MUST approve the wider reach for the plugins it showed, and for no others. For each of them, and for a browser module alike, it MUST add to the record only what the request showed: when the plugin or the module has come to reach more through a plugin the request did not show, it stays withheld until that is approved too.
- `tx marketplace add` MUST ask for approval when it is run on a terminal, after validating the marketplace and before reporting success. When it is not run on a terminal it MUST NOT ask and MUST approve only if `--approve` was given. A marketplace whose declarations were not approved MUST still be installed, MUST have the affected plugins withheld, and the command MUST say how to approve or remove it.
- `tx marketplace approve <name>` MUST show what the marketplace declares beyond what is recorded and ask for approval. Not run on a terminal, it MUST require `--approve`.
- `tx marketplace install` MUST follow the same rule as `add` for each marketplace it installs.
- In the application, opening a withheld plugin MUST show the same information and let the user approve from the keyboard, on the desktop and on the web alike.
- Removing a marketplace MUST delete its approval records before the marketplace itself is removed. When they cannot be deleted, the marketplace MUST NOT be removed and the command MUST fail.
- `tx marketplace add` MUST discard any approval record already held under the name it installs, before it asks for approval. An approval never precedes the marketplace it approves.
- A withheld plugin MUST be reported as withheld, with the command that approves it, wherever it is asked for. It MUST remain listed.

#### Scenario: Approval at installation

- **GIVEN** a marketplace whose plugin declares `fetch` to one origin and `exec` of one program
- **WHEN** the user adds it on a terminal
- **THEN** the origin and the program are shown with the statement about the program's permissions, and the plugin runs only after the user confirms

#### Scenario: Approval shows pictures and any origin

- **GIVEN** a marketplace whose plugin declares `images` to `https://img.example.com` and `fetch` as `true`
- **WHEN** the user adds it on a terminal
- **THEN** the request shows that the plugin can load and show pictures from `https://img.example.com`, and says plainly that it can send requests to any address, including addresses on the user's own machine and network

#### Scenario: Approval shows a list and any https address

- **GIVEN** a marketplace whose plugin declares `fetch` to `https://api.example.com` and `images` as `true`
- **WHEN** the user adds it on a terminal
- **THEN** the request shows that the plugin can send requests to `https://api.example.com`, and says plainly that it can load and show pictures from any `https` address, including addresses on the user's own machine and network

#### Scenario: Any origin is wider than a list

- **GIVEN** an approved plugin declaring `fetch` to `https://api.example.com`
- **WHEN** its declaration becomes `true`, and later becomes `["https://api.example.com"]` again
- **THEN** the plugin is withheld until the user approves any origin, and the return to the list needs no approval

#### Scenario: Non-interactive installation approves nothing by itself

- **GIVEN** the same marketplace
- **WHEN** it is added by a script with no terminal and without `--approve`
- **THEN** it is installed, its plugin is withheld, and the output names `tx marketplace approve`

#### Scenario: A widened declaration is withheld

- **GIVEN** an approved plugin whose marketplace is updated, or whose local source is edited, to declare one more origin
- **WHEN** the plugin is next asked for
- **THEN** it does not run, the new origin is shown, and it runs again once approved

#### Scenario: A raised bound is approved like a capability

- **GIVEN** an approved plugin declaring `fetch` to one origin
- **WHEN** its declaration adds `memory` as 256, and later lowers it to 128
- **THEN** the plugin is withheld until the user approves the line `memory: up to 256 MiB`, marked new, and the lowering needs no approval; a provider's raised bound is not part of what the plugins that use it reach, so their approvals stay as they are and they need no new approval, and like the users of any provider awaiting approval they run again once the provider's raise is approved

#### Scenario: A provider that widens stops the plugins that use it

- **GIVEN** an approved plugin `notes` that uses `github`, where `github` is approved for `fetch` to one origin
- **WHEN** `github`'s marketplace is updated to declare `exec` of one program
- **THEN** neither plugin runs, the request to approve `github` shows the program and shows `notes` as a plugin that uses it, and both run once the user approves that request

#### Scenario: An approval carries a user only as far as it showed

- **GIVEN** an approved plugin `notes` that uses `github`, which uses `auth`, each from its own marketplace
- **WHEN** `auth` is updated to declare one more program, `github` is updated to also use the approved plugin `cache`, and the user approves the request for `auth`
- **THEN** the record of `notes` gains that program and nothing `cache` can reach, `notes` stays withheld, and the request to approve `github` shows `notes` as a plugin that uses it

#### Scenario: Approval shows what a used plugin can reach

- **GIVEN** a plugin that declares no capability and uses a provider approved for `exec` of one program
- **WHEN** approval is requested for it
- **THEN** the request names the provider, the marketplace it comes from, and that program

#### Scenario: A different marketplace takes over a used name

- **GIVEN** an approved plugin using `github` from marketplace `tools`
- **WHEN** a marketplace whose name sorts before `tools` is added and also declares a plugin `github`
- **THEN** the using plugin is withheld until the user approves `github` from the new marketplace

#### Scenario: An update adds a provider for the browser module

- **GIVEN** an approved plugin `notes` with an `entry` and a `web`, and an installed plugin `widgets` that provides `1.0.0`
- **WHEN** an update adds `"webUses": { "widgets": "^1.0.0" }` to `notes`
- **THEN** `tx notes` runs as before, the update's detail names the browser module of `notes` as withheld, and `tx marketplace approve` shows what that module uses

### Marketplace Manifest

- A marketplace MUST carry its manifest at `.tx/config.json`, relative to the repository root.
- The manifest MUST be a JSON object with a non-empty `plugins` array, and MAY carry the compatibility fields [Marketplace Compatibility](#marketplace-compatibility) owns. Keys this document does not define MUST be ignored at the top level.
- Each element of `plugins` MUST be an object with a `name`, and with an `entry`, a `web`, which [Browser Modules](#browser-modules) owns, or both. It MAY carry a `description` string, a `home` boolean that [Home Screen](#home-screen) owns, the `capabilities` object [Capabilities](#capabilities) owns, the bounds `memory` and `response` included, and the `provides`, `uses` and `webUses` objects [Provided Capabilities](#provided-capabilities) owns.
- `name` MUST begin with an ASCII letter or digit and continue with ASCII letters, digits, `.`, `_` or `-`; MUST be unique within the manifest; and MUST NOT be a name [Architecture: Command Line](../architecture/index.md#command-line) reserves.
- `entry` MUST be a non-empty repository-relative path that stays inside the marketplace, and MUST resolve, after symbolic links are resolved, to a regular file inside the marketplace.
- An element carrying a `package` member MUST be refused with a diagnostic stating that the plugin targets an earlier major version of `tx`. `tx` installs no dependencies and runs no lifecycle scripts. A manifest cannot always tell: a plugin for an earlier major version whose element carries no `package` member is refused when it is loaded, by the import rule in [Plugin Model](#plugin-model) or because it offers nothing this `tx` can run, and a marketplace that declares its `tx` range is refused before that under [Marketplace Compatibility](#marketplace-compatibility).
- The order of `plugins` is significant: it is the order plugins are listed in.
- A manifest violating any rule above MUST be rejected as invalid, with a message naming the offending element and field, wherever a manifest is validated: when a marketplace is added, when an update validates its target, and when one of its plugins is asked for.

```json
{
  "version": "1.4.0",
  "tx": "^3.0.0",
  "plugins": [
    {
      "name": "github",
      "description": "GitHub client other plugins use",
      "entry": "plugins/github/index.ts",
      "provides": { "version": "1.2.0" },
      "capabilities": { "fetch": ["https://api.github.com"] }
    },
    {
      "name": "notes",
      "description": "Notes kept beside the code",
      "entry": "plugins/notes/index.ts",
      "uses": { "github": "^1.0.0" },
      "capabilities": { "storage": true, "exec": ["git"] }
    }
  ]
}
```

#### Scenario: A plugin for an earlier major version is refused clearly

- **GIVEN** a marketplace whose manifest declares a `package` for a plugin
- **WHEN** it is added, or one of its plugins is asked for
- **THEN** the diagnostic names the plugin and states that it targets an earlier major version of `tx`, and no file of the plugin is run

### Browser Modules

A *browser module* is an ES module a plugin offers to web pages. A page is served by whatever reads the marketplace, which decides which modules the page loads and what it gives them. A plugin that accepts requests, under [Accepting Requests](#accepting-requests), is one way to serve one. It is not the [web target](../architecture/index.md#web-target), which runs a plugin's `entry` in a browser and never loads a browser module.

```json
{
  "name": "clock",
  "description": "A clock for web pages",
  "web": { "module": "clock/clock.ts", "styles": ["clock/clock.css"], "types": "clock/clock.d.ts" }
}
```

- `web` MUST be a path, or an object with a `module` path and, optionally, `styles`, a non-empty array of paths, `types`, a path, and `sandbox`, a boolean. A path alone is short for an object with only `module`. Any other shape or member MUST make the manifest invalid. Each path MUST obey the rule [Marketplace Manifest](#marketplace-manifest) sets for `entry`.
- To whoever serves a page, `styles` names the style sheets the page links before it uses the module, `types` the TypeScript declarations of the module's exports, and `sandbox: true` asks that the module be kept apart from other plugins' modules. Whoever serves the page reads them from the manifest in the marketplace. The host checks these members and does nothing else with them.
- The host MUST NOT load, run or type-check a browser module.
- The plugins only a browser module uses are declared in `webUses`, beside `web`, under [Provided Capabilities](#provided-capabilities).
- A plugin with no `entry` MUST be installed, listed, named, approved and withheld like any other. Asked for once nothing withholds or refuses it, nothing MUST be loaded: `tx <name>` MUST exit 1 with `tx: <name> has no screen or command: it declares only a browser module`, and opening it in the application, by a web address included, MUST show a diagnostic saying the same.
- An earlier `tx` refuses a manifest with an element that has no `entry`, and ignores `web` beside one. A marketplace that declares a plugin with no `entry` SHOULD say so in its `tx` range, under [Marketplace Compatibility](#marketplace-compatibility).

#### Scenario: A plugin with only a browser module

- **GIVEN** an installed marketplace whose plugin `clock` declares `web` and no `entry`
- **WHEN** the user runs `tx marketplace list`, then `tx clock`, and then opens `clock` from a launcher
- **THEN** it is listed, the command exits 1 saying it declares only a browser module, the application shows a diagnostic saying the same, and no file of the plugin was loaded

#### Scenario: A provider for pages only

- **GIVEN** a plugin with a screen and a browser module that uses a provider declaring `web`, `provides` and no `entry`, at a version inside the range
- **WHEN** its screen is opened and calls a function of that provider
- **THEN** the screen runs, and the call rejects saying the provider declares no entry

### Plugin Names

- A plugin name MUST refer to at most one plugin. Where more than one installed marketplace declares the same name, the plugin of the marketplace whose name sorts first owns it, and within one marketplace the manifest already forbids duplicates.
- A plugin that does not own its name MUST NOT be reachable by that name — from the command line, from the application, or by a plugin that uses that name — MUST NOT be reported by `tx.plugins.list` or in root usage, and MUST be reported, naming both marketplaces, by `tx marketplace add` when the addition creates the conflict and by `tx marketplace list` thereafter.
- Marketplace order MUST be the order of marketplace names compared by code unit, and MUST be the same on every invocation.
- Deciding who owns a name MUST read only manifests. It MUST NOT load any plugin.

#### Scenario: Two marketplaces claim one name

- **GIVEN** installed marketplaces `alpha` and `beta`, both declaring a plugin `notes`
- **WHEN** the user runs `tx notes`, and then `tx marketplace list`
- **THEN** the plugin from `alpha` runs, and the listing reports that `beta`'s `notes` is hidden by `alpha`'s

### Home Screen

The host has no home screen of its own. A plugin claims it.

- A plugin claims the home screen by declaring `"home": true` and an `entry` in its manifest element. Without an `entry` it has no screen, and its `home` claims nothing.
- The home screen MUST be the screen of the first plugin that claims it and owns its name, taking marketplaces in the order [Plugin Names](#plugin-names) defines and, within a marketplace, plugins in manifest order. A later claim MUST have no effect and MUST NOT be an error.
- Which plugin has the home screen MUST be decided from manifests alone, without loading any plugin. `tx marketplace list` MUST report which plugin has it, which claims lost to it, and which plugins declare `home` with no `entry`.
- The plugin that has the home screen is an ordinary plugin. It MUST be isolated, approved, withheld and refused by the same rules as any other, and MUST have no access another plugin could not declare. When it is withheld, refused, or offers no screen, the home screen MUST show that approval request or diagnostic; the host MUST NOT fall through to the next claim.
- What the application shows when nothing claims the home screen is owned by [Architecture: Application Shell](../architecture/index.md#application-shell).

#### Scenario: The first claim wins

- **GIVEN** installed marketplaces `alpha` and `beta`, each with a plugin that declares `"home": true`
- **WHEN** the user runs `tx`, and then `tx marketplace list`
- **THEN** the application opens on `alpha`'s plugin, and the listing reports that it has the home screen and that `beta`'s claim lost to it

#### Scenario: A launcher is an ordinary plugin

- **GIVEN** a plugin that claims the home screen and is approved for `plugins`
- **WHEN** it lists the installed plugins and the user picks one
- **THEN** the picked plugin's screen replaces it, and the key that returns to the home screen brings the launcher back as it was left

### Marketplace Management

- The host MUST own marketplace storage, local names, discovery, ordering, Git operations, diagnostics, and the commands `tx marketplace add`, `list`, `remove`, `install`, `approve`, `pin`, `unpin` and `export`. `install` is owned by [Configured Marketplaces](#configured-marketplaces), `approve` by [Approval](#approval), `pin` and `unpin` by [Updates: Marketplace Versions and Pins](../updates/index.md#marketplace-versions-and-pins), and `export` by [Web Deployments](#web-deployments).
- An installed marketplace MUST have a local name. `--name` sets it; otherwise it MUST be derived from the last component of the source — with a `.git` suffix removed for a Git source — and a name that cannot be derived safely MUST be reported as requiring `--name`. A name already installed MUST be rejected.
- Installed marketplaces MUST live under the per-user data directory, one entry per name, per [Architecture: State Ownership](../architecture/index.md#state-ownership).
- What `marketplace remove` does with approval records and with stored values, in which order, and what makes it fail instead, is owned by [Approval](#approval) for approval records, by [Config: Plugin Storage](../config/index.md#plugin-storage) for stored values, and by [Updates: Marketplace Updates](../updates/index.md#marketplace-updates) for an update in progress.
- `marketplace add` MUST accept Git clone sources and expand bare GitHub `owner/repository` shorthand to its HTTPS clone source.
- A Git source that is HTTP(S), whether typed as such or produced by shorthand expansion, MUST be attempted over HTTP(S) first.
- When that attempt fails, for any reason, `marketplace add` MUST retry the clone exactly once against the SSH source derived from it, under the same requested name and the same target path. A Git source that is not HTTP(S) MUST be attempted exactly once.
- The derived SSH source MUST be `git@host:path` in SCP syntax, taking only the host and the path from the HTTP(S) source. The source's userinfo MUST NOT be carried into it: a userinfo is an HTTP credential rather than an SSH login, so carrying one would transmit it to the remote as a login name, and the SSH login of a hosted forge is `git` regardless. The source's port MUST NOT be carried into it either, because an HTTP(S) port is not an SSH port. Percent-escapes in the path MUST be decoded, since Git decodes them in an `ssh://` URL but not in SCP syntax; a path whose escapes cannot be decoded MUST derive no SSH source at all, and query and fragment MUST NOT be carried into the derived source. An SSH login other than `git`, or a non-standard SSH port, MUST be reached by giving that SSH source directly rather than by guessing it from an HTTP(S) one.
- Git's own terminal prompt MUST be disabled for every clone attempt, so a missing HTTP(S) credential fails rather than blocking on a prompt, which would otherwise keep the SSH retry from ever running. Configured credential helpers and askpass programs MUST remain in effect. Every clone attempt, not only the derived SSH retry, MUST run SSH in batch mode when no SSH command is configured, so a missing key or an unknown host key fails rather than asking: Git MAY rewrite an HTTP(S) source to SSH before the first attempt ever dials, through an `url.<base>.insteadOf` rule, and ssh(1) reads its own host-key and passphrase prompts from the terminal, where disabling Git's prompt does not reach them. An SSH command the caller configured — through `GIT_SSH_COMMAND`, through `GIT_SSH`, or through Git's own `core.sshCommand` in a scope a clone applies — MUST be used as it stands rather than overridden, and such a command MAY still prompt, its prompting behavior belonging to whoever configured it. The scopes a clone applies MUST include command scope supplied by the environment through `GIT_CONFIG_COUNT` with its `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` entries, whose key MUST be matched case-insensitively as Git matches configuration names, alongside the global and system files: command scope outranks both files, and a clone applies it. A repository-local `core.sshCommand` MUST NOT count as configured: `git clone` creates the repository it writes into and never applies the local configuration of the repository the command was invoked from, so counting it would suppress batch mode for a command the clone cannot use and leave the attempt free to block on a prompt. These environment changes MUST apply to operations against a remote only, per the bullet on non-interactive network operations below; reading Git configuration and `marketplace list` MUST keep the invoking environment unchanged.
- Only the clone MUST be retried. A failure in manifest validation or the installed-name check MUST NOT trigger another clone attempt.
- When every attempt fails and more than one was made, the reported failure MUST name every attempted source and MUST preserve every underlying failure message. In that combined failure, the source's userinfo password, and every `userinfo@` run Git quotes, MUST be removed throughout: from the sources it names, from the preserved messages, which quote Git output repeating the clone URL, and from any underlying failure attached to it as a cause. Removal MUST be anchored on the userinfo run including its trailing `@`, which is the only way Git spells a credential — in the URL it was handed, in the URL it echoes with the password stripped, and in the host-only form it prints when a source has a username and no password. A userinfo *user* that appears without its `@`, such as a server message naming the account, MAY remain: deleting a bare identifier would rewrite the surrounding text and report repositories the user never typed, and the password is covered regardless because Git never spells one outside a userinfo run. An empty userinfo component MUST contribute no removal at all — a source MAY leave the user out and carry its token as the password, or spell an empty userinfo outright — because the run built from one is a bare `@`, and removing that would take the `@` out of every host the failure names. When only one attempt was made, its failure MUST be reported as it is, without redaction, since that is the failure Git itself reported.
- A marketplace installed through the SSH retry MUST report its SSH source in `marketplace list`, since that is the source it was cloned from.
- For local directory sources, see [Local Marketplace Sources](#local-marketplace-sources). That section owns the requirement and states it in RFC 2119 terms; this bullet is a pointer to it, not a second statement of it.
- The `<source>@<ref>` suffix `marketplace add` accepts, marketplace version labels, and marketplace updates are owned by [Updates](../updates/); which commit adding selects when the newest is incompatible is owned by [Updates: Compatible Marketplace Versions](../updates/index.md#compatible-marketplace-versions).
- The non-interactive execution required of clone attempts above MUST apply to every network operation the host performs against a remote, fetching included, and MUST NOT extend to reading Git configuration or `marketplace list`.
- Automatically loading `.tx/config.json` from the current working repository is out of scope. A working repository is loaded by adding it as a local marketplace source.
- A marketplace MUST be validated in full — its manifest and every file its plugins name: each `entry` and, under [Browser Modules](#browser-modules), each path in `web` — before it is published under its name. A marketplace that fails validation MUST publish nothing.
- Cloned marketplace addition MUST remove staging and publish no checkout when validation fails. Each clone attempt MUST stage into its own fresh, empty directory, and every staging directory the addition creates MUST be removed on every exit path — an attempt that fails may leave a partial checkout behind, which the next attempt cannot clone into. A removal the filesystem refuses MUST NOT replace the failure that preceded it — a clone failure between attempts, or a validation or installed-name failure at publication — or keep a remaining attempt from running, since abandoning the retry loses both the failure the user needs and the installation they asked for while leaving the directory behind regardless. A local source has no staging to remove; its failure contract is in [Local Marketplace Sources](#local-marketplace-sources).
- A marketplace that is installed and later found invalid, incompatible, or missing MUST be reported with marketplace-aware diagnostics when one of its plugins is asked for, MUST NOT affect any other marketplace except through the plugins that use what it provides, and MUST remain listable and removable.
- `marketplace list` MUST list every installed marketplace, including one whose source cannot be determined. A marketplace whose source is undeterminable MUST be listed with an explicit unknown-source placeholder rather than omitted, and MUST NOT fail the listing. The placeholder's spelling is implementation-defined, but it MUST be non-empty and MUST be the same for every such marketplace, so the listing never leaves a source column blank or varies its wording between rows.

#### Scenario: SSH retry after a failed HTTP(S) clone

- **GIVEN** a marketplace is added by `owner/repository` shorthand or an HTTP(S) URL, and cloning it over HTTP(S) fails
- **WHEN** the addition retries
- **THEN** it clones the SSH source derived from that URL into a fresh staging directory, publishes the marketplace under the same name, and `marketplace list` reports the SSH source

#### Scenario: One attempt for a source that is not HTTP(S)

- **GIVEN** a marketplace is added by an `ssh://` URL, SCP-style syntax, or a `file://` URL, and cloning it fails
- **WHEN** the addition aborts
- **THEN** exactly one clone was attempted and the failure is reported as Git reported it

#### Scenario: Both attempts reported without credentials

- **GIVEN** an HTTP(S) source carrying a credential in its userinfo, and both the HTTP(S) clone and the SSH retry fail with Git output repeating the clone URL
- **WHEN** the addition aborts
- **THEN** the reported failure names both attempted sources and both underlying messages, and neither it, the Git output quoted in it, nor the failures it carries as its cause contain any part of that credential, no staging directory remains, and no marketplace is published

#### Scenario: Broken marketplace recovery

- **GIVEN** an installed marketplace whose manifest has become invalid
- **WHEN** the user asks for one of its plugins, and then runs `tx marketplace list` and `tx marketplace remove`
- **THEN** the first reports the marketplace and what is wrong with it, the listing still shows it, removal succeeds, and plugins of other marketplaces that use nothing from it were never affected

### Minimal Clone Footprint

Some marketplace repositories carry substantially more tree content — file content no plugin the manifest declares ever reads — than their `.tx/config.json` manifest and its plugins need. This section governs how much file content a Git-sourced `marketplace add` and an update retrieve and materialize, without changing what either accepts, rejects, or installs, and without changing how much commit history either retrieves.

- In this section a plugin's *entries* are every file its manifest element names: its `entry` and each path in its `web`.
- Installing or updating a Git-sourced marketplace SHOULD retrieve and materialize from the remote only the manifest's file content and the file content its validated plugin entries require, rather than the complete file content of the marketplace's tree, whenever the local Git installation and the remote support doing so. This governs file content only; it does not reduce how much commit history is retrieved (see [Constraints](#constraints)).
- A marketplace installed or updated with a reduced retrieval MUST validate identically to one installed or updated with its complete tree: a manifest or entry that would be accepted against the complete tree MUST be accepted, and one that would be rejected MUST be rejected with the same reported cause, regardless of how much of the tree was actually retrieved.
- A validation failure whose cause depends on which files a retrieval brought — a manifest or entry path that exists in the repository but does not resolve to a regular file, is not contained, or whose target a reduced retrieval has not made available — MUST NOT be reported while a reduced retrieval could itself explain the unresolved path; installation or update MUST retrieve the marketplace's complete tree and re-validate before reporting such a failure. This covers a manifest or entry path that is itself a symbolic link whose target the reduced retrieval has not made available, exactly as it covers an entry field naming such a path. An update looks its target's files up in the commit, whose tree names every path whatever was retrieved, so it reports such a failure without retrieving more.
- A validation failure whose cause does not depend on which files are present — the manifest not existing in the repository at all, invalid JSON, an empty or missing `plugins` array, a field of the wrong shape or type, a capability declaration of the wrong shape, or an entry value that is empty, absolute, or lexically escapes the repository — MUST be reported without first retrieving the complete tree, since retrieving more of the tree cannot change that outcome.
- When the local Git installation or the remote does not support a reduced retrieval, or an attempt at one fails for a reason unrelated to the marketplace's own manifest, installation or update MUST fall back to retrieving the marketplace's complete tree.
- Updating a marketplace to a new commit MUST re-derive what a reduced retrieval needs from that commit's manifest before moving to it, since a later commit MAY declare different plugin entries than the commit currently installed.
- A reduced retrieval MUST make `.tx/config.json` available before determining whether a manifest is present, and MUST make available the directory containing each validated entry; it MAY retrieve more.
- `marketplace add` MUST accept an explicit request to skip a reduced retrieval and always retrieve the complete tree, for a marketplace whose author knows it needs content a reduced retrieval would not make available.
- [Local Marketplace Sources](#local-marketplace-sources) is unaffected: a local source is never cloned, so nothing in this section changes its contract.

A plugin's modules and assets MAY live outside the directories a reduced retrieval materialized: a relative import, or an asset path, that leaves the entry's directory while staying inside the marketplace. Validation under this section resolves only the files the manifest names and does not load a plugin; a plugin is loaded, and its imports resolved, only later, when it is asked for. Such an import is therefore not guaranteed to find that path, exactly as it would not from any other intentionally partial checkout; this is a known limitation of reduced retrieval rather than a defect in it, tracked in [Open Questions](#open-questions).

#### Scenario: Reduced retrieval matches full validation

- **GIVEN** a marketplace whose manifest and referenced entries would validate successfully against its complete tree
- **WHEN** it is installed with a reduced retrieval
- **THEN** it validates successfully and installs exactly as it would from a complete clone

#### Scenario: Ambiguous absence retries against the complete tree

- **GIVEN** a reduced retrieval that did not materialize a path a valid manifest entry resolves to
- **WHEN** validation is attempted
- **THEN** installation retrieves the complete tree and re-validates before reporting any failure

#### Scenario: Genuine manifest error reported without retrying

- **GIVEN** a marketplace manifest that is missing, unreadable, or malformed independent of which files are present
- **WHEN** installation attempts to validate it
- **THEN** the failure is reported without first retrieving the complete tree

#### Scenario: Unsupported mechanism falls back

- **GIVEN** a Git installation or remote that does not support a reduced retrieval
- **WHEN** a marketplace is installed
- **THEN** installation retrieves the complete tree and proceeds exactly as it would from a complete clone

#### Scenario: Update re-derives footprint for a new commit

- **GIVEN** an installed marketplace updates to a commit whose manifest declares a plugin entry in a directory not previously retrieved
- **WHEN** the update applies
- **THEN** that directory is made available before the checkout moves to the new commit

### Local Marketplace Sources

A plugin author needs to run their uncommitted work through the real `tx` executable. Cloning cannot serve that: a clone captures a commit, so every edit would have to be committed and reinstalled before it could be run. A local source is therefore a live reference to a directory the author owns, not a copy of it.

- `marketplace add` MUST accept a local directory as a source.
- An empty source MUST be rejected before classification begins. Resolving an empty path against the working directory yields that directory, so classifying it would silently install and reference whatever directory the user happens to be standing in.
- Source classification MUST be decided without network access and MUST be deterministic. Exactly three outcomes exist, and every non-empty source MUST fall into one of them:
  - A source that carries neither a URL scheme nor SCP-style Git syntax and resolves, relative to the working directory, to an existing directory MUST be classified as local.
  - A source that carries a URL scheme or SCP-style Git syntax, or that is genuinely absent from the filesystem, MUST keep Git handling, so `owner/repository` shorthand and `file://` URLs are unaffected. Absent means absent — an inspection that fails for any other reason is not this case, per the rule below.
  - A source that carries neither and resolves to an existing non-directory MUST be rejected, rather than reinterpreted as a Git source.
- Only genuine absence MUST count as absence. If inspecting a scheme-free source fails for any other reason — an unreadable ancestor, a symbolic-link cycle, or any other filesystem error — classification MUST report that failure rather than treat the source as missing and hand it to Git, where it would resurface as an unrelated clone error.
- Where a bare `owner/repository` argument also names an existing local directory, the local directory MUST win. The Git source remains reachable by its full URL.
- A local source MUST be recorded as a live reference to the directory, never as a copy. Every later invocation MUST read that directory's current contents, so an author's uncommitted edits take effect on the next run with no reinstall.
- The reference MUST be recorded against the source's fully resolved real path at the time it is added, so a later working-directory change or an edit to an intermediate symbolic link cannot redirect it.
- A local source MUST be validated exactly as a cloned marketplace is, and approved under [Approval](#approval) exactly as one is. The source MUST NOT be copied in order to validate it.
- If validation of a local source fails, no reference MUST be published, and `tx` MUST NOT delete, empty, or roll back the referenced directory. It is the author's working tree; only the reference is withheld. `tx` MUST NOT write anything into a referenced directory, when it is added or at any later time.
- Adding a local source MUST reject a name that is already installed, whether that name holds a clone or a reference.
- Without `--name`, a local marketplace's name MUST be derived from the final component of the resolved real path, so `.` and a trailing-separator path name the directory they resolve to. The component MUST be taken as it is on disk; a `.git` suffix MUST NOT be stripped, because a local source names a directory rather than a repository URL, and a directory called `tools.git` is called that. A name that cannot be derived safely MUST be reported as requiring `--name`, exactly as for a Git source.
- Marketplace discovery MUST include every reference it holds, whatever that reference now resolves to — a directory, a non-directory, or nothing at all. A reference that occupies a name MUST stay visible under that name; discovery MUST NOT drop one because its target degraded, which would leave the name installed and unusable while `marketplace list` reports nothing holding it, recoverable only by an author who still remembers the name.
- `marketplace list` MUST report a referenced marketplace's recorded target path as its source, including when that target no longer resolves to a usable directory.
- `marketplace remove` MUST remove only the reference. It MUST NOT delete, empty, or otherwise modify the referenced directory.
- A reference whose target no longer exists, no longer resolves to a directory, or no longer holds a valid manifest MUST be reported through marketplace-aware recovery diagnostics while marketplace management commands and healthy marketplaces stay available. Classifying that failure is loading's job, not discovery's.
- A referenced marketplace's manifest can change at any time. A change that declares a capability, origin, program or `uses` the user has not approved MUST withhold the affected plugin, and one that declares such a `webUses` its browser module, until it is approved, exactly as [Approval](#approval) requires after an update.

#### Scenario: Uncommitted edits run against the real executable

- **GIVEN** an author adds their working repository as a local marketplace source
- **WHEN** they edit a plugin entry and run its command again, or reload it in the application, without committing, pushing, or reinstalling
- **THEN** the edited behavior runs

#### Scenario: Local directory beats repository shorthand

- **GIVEN** a bare `owner/repository` argument that also names an existing directory relative to the working directory
- **WHEN** the marketplace is added
- **THEN** the local directory is referenced, and the remote repository remains reachable by its full URL

#### Scenario: Removal leaves the author's tree intact

- **GIVEN** an installed marketplace that references a local directory
- **WHEN** it is removed
- **THEN** the reference is gone and the referenced directory and its contents are unchanged

#### Scenario: Stale reference stays recoverable

- **GIVEN** a referenced local directory is moved, deleted, or replaced by a non-directory after it was added
- **WHEN** one of its plugins is asked for
- **THEN** the stale marketplace is reported through marketplace-aware recovery diagnostics, still appears in `marketplace list` with its recorded target, is removable, and does not affect any other marketplace

#### Scenario: Rejected local source publishes nothing

- **GIVEN** a local source whose manifest or entries fail validation
- **WHEN** addition aborts
- **THEN** no marketplace is published and `tx` leaves the referenced directory where it is, neither deleting nor rolling it back

### Configured Marketplaces

A user can seed the list of marketplaces they want installed before ever running `marketplace add`, and install every one of them in a single explicit step rather than adding each individually. Installing configured marketplaces MUST remain a user-invoked action; it MUST NOT run automatically as a side effect of an unrelated command, for the same reason [Updates: Never Automatic](../updates/index.md#never-automatic) prohibits automatic update checking.

- The host MUST keep an ordered list of configured marketplaces under the `marketplace` property of the persisted document, which [Config: Host Properties](../config/index.md#host-properties) reserves for it. Each entry MUST be a JSON object carrying a `source` string and MAY carry a `name` string naming the resolved local name it was, or would be, installed under; an absent property is an empty list.
- Wherever this section matches, replaces, deletes, or checks a persisted entry by name, "an entry's name" MUST mean its explicit `name` when it carries one, and otherwise the name `marketplace add` would derive from its `source`; a name-less entry is not exempt from being matched, replaced, deleted, or checked, and comparing only the literal `name` property MUST NOT be treated as satisfying any of the requirements below.
- Because the persisted document lives at a fixed, documented location per [Config: Storage and Persistence](../config/index.md#storage-and-persistence), a user MAY hand-seed this key directly, before ever running any command, and `marketplace install` MUST accept a list seeded this way exactly as one written by `marketplace add`.
- `marketplace add` MUST record its resolved name in that persisted list, replacing any existing entry with the same name, after the marketplace is successfully installed. For a Git source, the recorded source MUST be a credential-free form of it, MUST NOT contain a userinfo credential, exactly as `marketplace list` already never reports one; installing a recorded entry later relies on Git's own configured credential helpers or SSH keys, not a persisted credential. For a local source, the recorded source MUST be the same fully resolved real path the reference itself is recorded against, per [Local Marketplace Sources](#local-marketplace-sources), and MUST NOT be the path as the user typed it; a relative path recorded as given would resolve against whatever directory `marketplace install` is later run from, which could be a different directory holding different, untrusted code.
- `marketplace remove` MUST delete the entry with the removed marketplace's name from that persisted list, if one is present, after the marketplace is successfully removed. A name-less entry whose derived name matches MUST be deleted exactly as a same-named entry with an explicit `name` would be; leaving it behind would let a later `marketplace install` reinstall a marketplace the user just removed.
- If updating the persisted list after a successful install or removal fails, `marketplace add` or `marketplace remove` MUST still report the install or removal it already performed as successful, and MUST separately report the write-back failure so the user knows the persisted list may not reflect it. Neither command MUST undo the install or removal it already performed because the write-back failed.
- Before installing anything, `marketplace install` MUST resolve the name of every entry in the persisted list and MUST reject the whole list, naming the collision, without installing any entry from it, if two entries resolve to the same name. Write-back from `marketplace add` cannot itself produce two persisted entries with the same name, since it replaces the existing same-named entry, but it cannot prevent two hand-seeded or externally edited entries from resolving to the same name without one, so this check MUST cover both an explicit and a derived collision alike.
- `marketplace install` MUST install every marketplace in the persisted list that is not currently installed, using the same source and name it was recorded with, and MUST leave a marketplace already installed under that name unchanged.
- A marketplace installed by `marketplace install` MUST become subject to every other marketplace requirement in this document exactly as one added directly through `marketplace add`, including validation, staging, approval, diagnostics, and honoring a version pin. A recorded source that carries that section's `<source>@<ref>` pin suffix MUST retain it, so `marketplace install` reproduces the same pinned version `marketplace add` would; this section does not define pin parsing, storage, or resolution, which that section owns.
- Failure to install one configured marketplace MUST NOT prevent `marketplace install` from attempting the rest of the persisted list.
- The persisted list is a record of desired marketplaces, not a manifest read automatically; `.tx/config.json` and the persisted list remain distinct, and neither substitutes for the other. Marketplace manifest information and an installed marketplace's current version label continue to be read directly from each marketplace's own checkout, per [Marketplace Management](#marketplace-management); the persisted list carries only what is needed to install a marketplace at the version it was configured for, never manifest contents or a version label read back from a checkout.

#### Scenario: Seeded list installs on request

- **GIVEN** a persisted list names a marketplace that is not currently installed
- **WHEN** a user runs `marketplace install`
- **THEN** that marketplace is installed exactly as `marketplace add` would install it, and installation does not happen on any earlier or unrelated command

#### Scenario: Hand-seeded list installs without ever running `marketplace add`

- **GIVEN** a user hand-edits the persisted document to add a `marketplace` entry before ever running `marketplace add`
- **WHEN** the user runs `marketplace install`
- **THEN** the marketplace named by that entry is installed exactly as if `marketplace add` had been run for it

#### Scenario: Already-installed entries are left alone

- **GIVEN** a persisted list names a marketplace that is already installed under its recorded name
- **WHEN** a user runs `marketplace install`
- **THEN** that marketplace is left unchanged and installation proceeds for any other configured marketplace not yet installed

#### Scenario: Write-back never records a credential

- **GIVEN** a marketplace is added from an HTTP(S) source carrying a credential in its userinfo
- **WHEN** the addition succeeds and the persisted list is written back
- **THEN** the recorded source contains no part of that credential

#### Scenario: Local write-back records the resolved real path

- **GIVEN** a marketplace is added from a local source given as a relative path
- **WHEN** the addition succeeds and the persisted list is written back
- **THEN** the recorded source is the same fully resolved real path the reference itself was recorded against, not the relative path as typed

#### Scenario: Write-back failure does not undo a successful operation

- **GIVEN** `marketplace add` successfully installs a marketplace but the subsequent write-back to the persisted list fails
- **WHEN** the command finishes
- **THEN** the marketplace remains installed, the command reports it as installed, and the write-back failure is reported separately

#### Scenario: Add and remove keep the list current

- **GIVEN** an empty persisted list
- **WHEN** a user runs `marketplace add` for a new marketplace and later `marketplace remove` for it
- **THEN** the list gains an entry for it after the add and loses that entry after the remove

#### Scenario: Removing a name-less entry deletes it

- **GIVEN** a hand-seeded persisted list has a name-less entry whose derived name matches an installed marketplace
- **WHEN** a user removes that marketplace with `marketplace remove`
- **THEN** the entry is deleted from the persisted list, so a later `marketplace install` does not reinstall it

#### Scenario: One failure does not block the rest

- **GIVEN** a persisted list naming two marketplaces not yet installed, one of which fails to install
- **WHEN** a user runs `marketplace install`
- **THEN** the other configured marketplace is still installed and the failure is reported against the one that failed

#### Scenario: Duplicate name rejected

- **GIVEN** a hand-seeded persisted list names two entries with the same explicit name
- **WHEN** a user runs `marketplace install`
- **THEN** the command rejects the list, names the duplicate, and installs nothing from it

#### Scenario: Derived name collision rejected

- **GIVEN** a hand-seeded persisted list has two entries with no explicit name whose sources would derive the same name
- **WHEN** a user runs `marketplace install`
- **THEN** the command rejects the list, names the collision, and installs nothing from it

#### Scenario: Configured install reproduces a pin

- **GIVEN** a persisted entry's recorded source carries a pin suffix
- **WHEN** `marketplace install` installs that entry
- **THEN** it installs the same pinned version `marketplace add` would install from that same source

### Marketplace Compatibility

A marketplace's plugins are written against the plugin API of some range of `tx` releases, and a `tx` release that breaks that API breaks them. This section lets a marketplace declare which `tx` releases it supports, which version of the marketplace a commit is, and which commit carried each of its released versions, and it makes `tx` refuse to run a marketplace's plugins under a `tx` that marketplace does not support. Which commit adding and updating select from that history is owned by [Updates: Compatible Marketplace Versions](../updates/index.md#compatible-marketplace-versions); this section owns the manifest fields, their validation, the range semantics, and what loading does with them. A marketplace remains one checkout that moves as one: compatibility is declared for the marketplace, never for an individual plugin in it.

- A marketplace manifest MAY declare three top-level fields, each optional: `version`, the version of the marketplace this commit is; `tx`, the range of `tx` versions this commit supports; and `versions`, the marketplace's release history. They MUST be read from `.tx/config.json`.
- A manifest that declares no `tx` MUST be treated as compatible with every `tx` version, pre-releases included.
- `version`, when present, MUST be a string that is a semantic version as [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) defines one, written without a `v` prefix. Pre-release and build components are permitted.
- `tx`, when present, MUST be a string that is a valid range under the range grammar below and is not empty or whitespace alone. The grammar reads an empty string as `*`; a manifest spells "every version" by omitting `tx` or writing `*`, never by leaving the value blank.
- `versions`, when present, MUST be an array, which MAY be empty. Each element MUST be an object carrying `version`, a semantic version under the same rule as the top-level field; `ref`, the full object name of the commit that carried that version, written in lowercase hexadecimal — 40 characters, or 64 in a repository that uses SHA-256 object names; and `tx`, a range under the same rule as the top-level field. `tx` is required in an element even though it is optional at the top level: a history entry exists to say which `tx` a version supports, and one without a range would say nothing.
- No two elements of `versions` MAY carry versions of equal precedence. Build metadata does not contribute to precedence, so `1.4.0+a` and `1.4.0+b` are duplicates.
- A manifest violating any rule above MUST be rejected as an invalid manifest whose message names the offending field, and the element's position for a field inside `versions`. It MUST be rejected wherever a manifest is validated — when a marketplace is added, when an update validates its target, and when a marketplace is loaded — exactly as an invalid `plugins` array is. Such a failure depends on content alone and never on which files are present, so [Minimal Clone Footprint](#minimal-clone-footprint) reports it without retrieving the complete tree.
- Keys this section does not define MUST continue to be ignored, at the top level as [Marketplace Manifest](#marketplace-manifest) already permits and inside a `versions` element alike.
- A range MUST be read by the range grammar npm documents for its `semver` package, in its default strict mode: comparator sets separated by `||`, each a whitespace-separated conjunction of comparators; the primitive operators `<`, `<=`, `>`, `>=`, and `=`; a bare version; X-ranges such as `*`, `1.x`, and `1.2`; tilde ranges; caret ranges; and hyphen ranges such as `1.2.0 - 1.9.0`. A string that grammar does not accept MUST be invalid. An invalid range MUST NOT be treated as matching every version, nor as matching none: it is a manifest error.
- Whether a version satisfies a range MUST be decided exactly as that grammar's reference implementation decides it in its default mode. In particular, a version carrying a pre-release component satisfies a comparator set only when some comparator in that set names a pre-release of the same major, minor, and patch version, so `tx` `4.0.0-rc.1` satisfies `^4.0.0-rc.0` and satisfies neither `>=3.0.0` nor `^4.0.0`. Build metadata MUST NOT affect satisfaction.
- The running `tx` version MUST be the version `tx --version` reports and the plugin API exposes. A running version that is not a semantic version MUST satisfy no declared range; a manifest declaring no `tx` is still compatible with it.
- Loading a marketplace MUST compare the `tx` range its checkout's manifest declares with the running `tx` version before any of its plugin entries is loaded. This applies to every installed marketplace — cloned, pinned, or a live local reference — because what loading reads is whatever the checkout or the referenced directory holds.
- A marketplace whose declared range the running version does not satisfy MUST run no plugin: none of its entries is loaded. The refusal MUST be reported when one of its plugins is asked for — on standard error with a non-zero exit for a command-line invocation, and as a diagnostic screen in the application — and MUST NOT affect any other marketplace. Its plugins MUST remain listed, so the refusal can be found. The marketplace management commands and marketplace updates MUST remain available, as they do for every other marketplace failure.
- The refusal's diagnostic MUST name the marketplace, the range it declares, and the running `tx` version. For a cloned marketplace it MUST name `tx update` and `tx marketplace pin <name> <ref>` as remedies; for every marketplace it MUST name the override below. It MUST NOT name `marketplace remove` as the remedy: nothing about the installation is broken, and removing it would lose a marketplace that a compatible `tx` runs.
- Comparing at load time MUST NOT contact any remote. It reads only the manifest already on disk, as [Updates: Never Automatic](../updates/index.md#never-automatic) requires of every invocation that is not an update.
- When the environment variable `TX_IGNORE_COMPATIBILITY` is exactly `1`, loading MUST load a marketplace its declared range would refuse, and MUST write one line to standard error when it does, naming the marketplace, the range it declares, the running `tx` version, and the variable. Any other value, including an empty one, and an unset variable MUST leave refusal in effect.
- The override MUST NOT write anything for a marketplace whose declared range is satisfied, MUST NOT bypass manifest validation — an invalid `tx` is an invalid manifest whether or not the variable is set — and MUST NOT change which commit adding or updating selects, which [Updates: Compatible Marketplace Versions](../updates/index.md#compatible-marketplace-versions) owns.
- The variable MUST be read from the process environment. The web target has no such override.


#### Scenario: An incompatible marketplace is refused in isolation

- **GIVEN** the running `tx` is `3.2.0`, an installed marketplace `tools` whose manifest declares `"tx": "^4.0.0"`, and a second installed marketplace declaring no `tx`
- **WHEN** the user runs a command of the second marketplace, and then a command of `tools`
- **THEN** the first runs with nothing reported about `tools`; the second exits non-zero, no entry of `tools` is loaded, and standard error carries one diagnostic naming `tools`, `^4.0.0`, `3.2.0`, `tx update`, `tx marketplace pin tools <ref>`, and `TX_IGNORE_COMPATIBILITY`

#### Scenario: A marketplace without a range loads everywhere

- **GIVEN** an installed marketplace whose manifest declares no `tx`
- **WHEN** any `tx` version, a pre-release included, loads it
- **THEN** its plugins load

#### Scenario: The override loads an incompatible marketplace

- **GIVEN** the running `tx` is `3.2.0` and an installed marketplace `tools` declares `"tx": "^4.0.0"`
- **WHEN** the user runs a command contributed by `tools` with `TX_IGNORE_COMPATIBILITY=1`
- **THEN** the command runs and standard error carries one warning line naming `tools`, `^4.0.0`, `3.2.0`, and `TX_IGNORE_COMPATIBILITY`, while the same invocation with the variable set to `true`, `0`, or an empty value refuses the marketplace

#### Scenario: A malformed range is a manifest error

- **GIVEN** a marketplace whose manifest declares `"tx": "^3.0.0 garbage"`, or a `versions` element whose `ref` is an abbreviated hash, or two `versions` elements both carrying `1.4.0`
- **WHEN** the marketplace is added, or loaded after being installed
- **THEN** adding fails and publishes nothing, loading reports an invalid manifest naming the field, and neither outcome is treated as compatible or changed by `TX_IGNORE_COMPATIBILITY`

#### Scenario: A pre-release tx is matched by the pre-release rule

- **GIVEN** the running `tx` is `4.0.0-rc.1`
- **WHEN** it loads one marketplace declaring `"tx": "^4.0.0-rc.0"` and another declaring `"tx": ">=3.0.0"`
- **THEN** the marketplace declaring `^4.0.0-rc.0` loads and the one declaring `>=3.0.0` is refused

#### Scenario: Unknown keys are ignored

- **GIVEN** a manifest carrying a top-level key and a `versions` element key that this section does not define
- **WHEN** the marketplace is validated
- **THEN** both keys are ignored and validation succeeds when everything this section defines is valid

### Web Deployments

The web target cannot clone a repository. A deployment offers the marketplaces its publisher placed beside the application.

- A web deployment MUST offer exactly the marketplaces published under `marketplaces/` beside the application: an index naming them, and one directory per marketplace holding its `.tx/config.json` and the files its plugins need.
- The web target MUST validate each offered marketplace by the rules of [Marketplace Manifest](#marketplace-manifest), [Plugin Names](#plugin-names), [Provided Capabilities](#provided-capabilities) and [Marketplace Compatibility](#marketplace-compatibility), except that it MUST NOT require the files `web` names, and MUST apply [Approval](#approval) per browser and per deployment, as [Architecture: State Ownership](../architecture/index.md#state-ownership) defines one.
- `tx marketplace export <directory> [names...]` MUST write that layout for the named installed marketplaces, or for all of them. By default it MUST write only each marketplace's manifest and the directories its plugins' `entry` files live in: the web target loads no browser module, so a plugin with no `entry` adds only its manifest element. It MUST accept an explicit request to write instead every file of each marketplace other than version control metadata, for a marketplace whose plugins import modules or show assets outside those directories. When such a marketplace was installed with a reduced retrieval under [Minimal Clone Footprint](#minimal-clone-footprint), export MUST first retrieve its complete tree at the installed commit, and MUST fail without writing that marketplace when it cannot. Either way it MUST state, before writing, that everything it writes will be readable by anyone who can reach the deployment.
- Export MUST refuse to write into a directory that is not empty and was not produced by a previous export.
- Export SHOULD warn when an exported plugin uses a plugin that is not being exported with it.
- The web target MUST NOT add, remove, update, or pin a marketplace.

#### Scenario: A deployment offers what was exported

- **GIVEN** two installed marketplaces exported into a web bundle's `marketplaces/` directory
- **WHEN** a browser opens the deployment
- **THEN** the plugins of those two marketplaces, and no others, are what `tx.plugins.list` reports, and those with an `entry` can be opened

## Design

### Ownership

The host owns everything in this document: loading and isolating plugins, the `tx` object, capabilities and approval, carrying calls between plugins, and marketplaces. The approval screen and the diagnostics are the host's own, because approving and reporting on plugins is something no plugin may do. Every other screen, the home screen included, is an ordinary plugin's and uses the same API as any other.

### Why Isolation Is the Default

A plugin with the user's permissions is as dangerous as any program the user might run, and nothing about installing one tells the user so. With isolation the question "what can this plugin do in `tx`?" has an answer the host can show — what the manifest declares — and enforce. It is also the only model that works unchanged in a browser, where there is no process or file system to hand over. Isolation makes the answer visible; it does not promise that an approved plugin is safe, which stays the user's judgement under [Architecture: Trust Posture](../architecture/index.md#trust-posture).

### Why Declarations Live in the Manifest

Access requested at run time can be requested at a moment chosen to be approved without thought. A declaration in the manifest is visible before any code runs, can be reviewed in the repository, shows up in a diff when it changes, and lets the host decide ownership, dependencies, approval and withholding without loading a plugin.

### Why Waiting Needs No Capability

A promise that resolves later reaches nothing outside the plugin: it reveals nothing and sends nothing, so there is nothing for the user to approve. What a timer could cost — a plugin running without pause — is bounded by the shortest sleep and by the bound on each synchronous run. The engines' own timer globals stay absent because they differ between engines and targets; one member of `tx` behaves the same everywhere, and its results reach the screen through the delivery every other result uses.

### Why a Run Is Bounded by What It Computes

The bound is there to end code that never returns, and such code computes without pause. Elapsed time also counts what the plugin cannot help: on a machine badly short of CPU, a command whose runs each compute for a few milliseconds was stopped for running longer than a second. Processor time tells the two apart. On the desktop one run stays on one thread, whose processor time the system reports, and plugin code cannot block that thread by itself.

A larger bound on elapsed time was rejected: it only moves the point at which a busy machine ends a healthy plugin, and delays the diagnostic of every endless loop. So was elapsed time as a second, larger bound beside processor time: it would end the same healthy plugin, only later, and an endless loop needs none, because it always uses up its processor time. Meanwhile the user can stop the plugin with F8, F10 or a signal, whose bound counts elapsed time; a run waiting inside a call to the host can end only after that call returns. Restarting the plugin loses its state, and letting an overlong run pass leaves an endless loop running.

The web keeps elapsed time because a page has no clock for a worker's processor time. Counting only the time in which the page itself got to run was tried and rejected: with the worker starved, the page's own timers still ran on time, so it ended the same healthy runs. Commands, whose long lives meet a busy machine most often, exist only on the desktop.

### Why a Stop Notice, and Only One

A plugin that saves as it goes loses nothing when it stops, and on the desktop a storage write is already kept when it is performed. What a plugin loses is what it has not written yet, because writing on every keystroke is wasteful and a plugin cannot tell when it is about to be stopped. One handler, called once, at the moments `tx` itself decides to stop a plugin, closes that gap and no more. It is registered like a screen, a command or a provider, once while the entry module evaluates, so whether a plugin has one is settled when it loads, and a second registration is the mistake it is for those. It is given no argument: what to save does not depend on why the plugin stops, and an argument can be added later without breaking a plugin. It is not the first of a family of lifecycle events: leaving a screen keeps a plugin running, so there is nothing to tell it there.

The wait is bounded for the whole stop, not for each plugin, so that plugin code never keeps `tx` from quitting for longer than two seconds however many plugins are running. It is measured from the moment the stop is asked for, and a run already going then counts against it, because the user's two seconds start when they press the key, not when the host gets round to it; the bound, or a repeated request, stops that run wherever its code is rather than waiting for it to return, letting only a host storage operation it is inside return first, when it belongs to a plugin the stop ends. A run of any other plugin, which only a reload leaves running, is left to finish: stopping it would destroy the state of a plugin the user did not reload, and its own run bound already limits it. The host runs one plugin's code at a time, so handlers are called in turn, each as soon as the previous one's synchronous run returns rather than when its promise settles: every handler is called within its first moments unless handlers spend the bound on synchronous work, and then the ones left are skipped and named. The plugin the stop is about goes first, because it is the one the user was working with; the others follow in the order they started, which needs no knowledge of who uses whom. Every plugin being stopped keeps running and answering calls until the stop ends, so a plugin that saves through a provider reaches it whichever was called first. No provider is started during a stop, for any caller: one started for a plugin being stopped would join a stop that never notified it, and one started for a plugin a reload leaves running could be a provider the reload is about to retire and start again at once. Refusing every caller alike keeps the rule simple, and the refusal lasts until the stop has finished, the moment the reloaded plugin starts afresh, after which the first call starts the provider as usual. It outlasts the wait by the storage work alone, because the providers a reload retires are started afresh only once that work is done, and a provider started before then would be one the reload has not finished with. On the desktop a write is performed as it is asked for, so only the web, where the page carries a write on after the worker that asked for it has stopped, has such a gap.

The bound governs plugin code and not the host's storage work. A write the plugin asked for is processed even past the bound, because a save that does not land is the failure the notice exists to prevent, and a write in progress is blocking file or database work that nothing can interrupt safely. Processing it is no different from any other time: a write the plugin may make and that fits lands, and one that is refused or fails is refused or fails, as it would have been a second earlier. A request is processed once it has reached the host, whatever becomes of the run that made it afterwards, because on the desktop it is performed as it is made, before the run goes on, and a later interruption cannot undo it; on the web the page takes requests from the worker as they arrive and starts each write then, and one the page never took is lost with the worker. That work is bounded by the requests that had reached the host when the stop ended, and every write replaces a value whole, so even a process killed during it leaves the old value or the new one. Everything else a plugin may do goes on as usual within the bound, except what needs the screen or a key: nothing is drawn while plugins stop, so a dialog could not be answered, and a key pressed before the stop stops counting the moment it is asked for, because the user who has pressed F10 or F8 is no longer asking for a copy, an address or another plugin.

A failure while stopping, whether in a handler or in any other run of a plugin being stopped such as a call it answers, is not shown as a diagnostic, because the screen that would show it is going away or about to be replaced by a fresh start; a plugin a reload leaves running is not going away, so its failure is shown as at any other time, and the user finds it on returning to it; standard error, or the browser's console on the web, is where an author looking for it will find it. A signal is treated as a quit because it is how a terminal, a service manager or a script asks a program to stop, and its exit status is the one the shell reported before `tx` handled the signal, so no script sees a difference. A failed plugin is not notified: its state is what made it fail, and running its code again would only repeat that.

On the web the page cannot wait for a worker as it closes: a page cannot block on a message, and its event loop ends with it. The notice is still sent, because a browser that keeps the page alive a little longer lets a handler run, but nothing is promised beyond writes that had already resolved, and the manual says so. The notice is given when the page is discarded rather than whenever it is hidden: a page hidden behind another tab keeps running, and a plugin told it is stopping would save and tear down while the user expects it to be there when they come back. A page kept in the back-forward cache is frozen, not discarded, so it is given no notice either, and its plugins carry on when it is shown again.

### Why a Streamed Body Is Paced by Drawing

A model's answer, a log or an event stream can arrive in hundreds of small pieces a second. Asking for a description after each would draw frames no one sees and keep the plugin running for them. Holding chunks until the previous description has been drawn bounds descriptions to the frames actually drawn, delays no chunk by more than a frame, and needs no timer. What is held is bounded, as the next section explains. A stream's length and its pauses are the server's — a model thinking before it answers, an event stream waiting for an event — and `fetch` sets no time bound of its own, so a stream has none either; a plugin that wants one races `tx.sleep` against the stream and calls its `close()`, which ends a loop even while it waits on a silent server.

### Why a Slow Reader Slows the Sender

A plugin that reads slower than its server sends leaves the host three choices: hold everything, fail the stream, or read less. Holding everything puts a body of any size in memory, and failing loses a large download only because the connection was fast. Reading less costs nothing, because the protocols beneath a stream already carry "wait" back to a sender whose receiver has stopped reading. The bound is therefore where the host pauses, not where a stream ends, and a plugin sees no difference except that its body arrives at the pace it reads. Chunks are counted as well as bytes because each one costs memory of its own, however little it carries: a body that arrives a byte at a time would otherwise fill the plugin's memory long before its bytes came near their bound.

### Why an Origin List Can Be `true`

An origin list is what lets the user see where a plugin sends what it sends, so it stays the default and the form the manual shows first. Some plugins cannot know their origins in advance — a feed reader, a client for a service the user hosts, a screen that shows whatever pictures a message links to — and a list would force them to ask for one origin at a time, or not to be written. `true` is how the manifest already says "all of it" for a capability without a list, so it is the spelling for the capability with one too, and one spelling serves every capability that takes origins. A wildcard inside the list, such as `["*"]`, would invite partial patterns and lists that mix a wildcard with origins, each needing rules of its own; `true` cannot be half of anything. Allowing any origin changes where a plugin may reach and nothing else, so what is sent, the bounds and the browser's rules stay the guards they are for a list, and where the approval of a list shows every declared origin, the approval of `true` says in plain words which addresses the plugin can then reach — any address for `fetch`, any `https` address for `images` — the user's own machine and network included, because that is the one thing a user approving it must understand.

### Why a Failed Answer Is Not a Plugin Failure

A server answers many requests in one isolate, and a mistake in one answer usually harms that answer alone: the exception has unwound, `finally` blocks have run, and the rest of the plugin is as consistent as any program that caught an exception. Ending every other request for it would make a server as fragile as its least careful line.

A run stopped at a bound is different. It stops anywhere, with no `finally`, and leaves state every other request shares changed halfway and promises that never settle. An exception in work nothing awaited belongs to no request the host could name. For both the host has nothing sound to go on with, so they fail the plugin as they do everywhere else. A command that serves is then started again by whoever started it, and a provider by the next call to it, as [Provided Capabilities](#provided-capabilities) states.

### Why Listening Addresses Are Exact

The approval names an address so the user can see who can reach the plugin: this machine, or others. That holds only if the address means one thing, so a host name, which resolves to whatever the machine says at the time, is not accepted, and a wider address does not stand for a narrower one. Even a loopback address is open to web pages, because a page can send a request to it, which is why the approval says so.

### Why a Browser Module Is Not Approved

Approval covers what the host gives a plugin, and the host gives a browser module nothing: it never runs one, and cannot know which page, if any, will. Asking the user to approve `web` would withhold a plugin's screen for something the host neither does nor can prevent. What the user should know is that a shared page has no walls between plugins, network access included, so the request says that wherever there is something to approve, and whoever serves the page is the one trusted to choose what it serves.

### Why a Browser Module's Providers Stand Beside `web`

A plugin with a command and a browser module often wants a provider for the module alone, a set of components for instance. Were it in `uses`, the command would stop whenever the components are missing or not yet approved, although it never calls them. So the module's own providers are declared apart, and hold back the module alone. What the user approves there is not `web` but what each provider can reach, as for `uses`.

They stand in `webUses` beside `web`, not in a member of `web`, for the sake of an earlier `tx`: it refuses a manifest whose `web` has a member it does not know, and with it every plugin of the marketplace, but ignores a member of the plugin it does not know. The command therefore runs there from the same commit. A name may be in only one of `uses` and `webUses`, because `uses` already counts for the module, and two ranges for one provider would have no single answer.

### Why an Earlier Commit Stays Readable

A page loads its modules over time: it may import one when the user opens a panel, hours after it was served. When an update moves the marketplace in between, that import has to come from the commit the rest of the page came from, or fail. The clone already holds that commit, so keeping it readable costs a ref. It is kept for a time rather than for ever, and only commits that were installed are kept: a commit that was merely fetched is one no validation accepted. An earlier commit is only bytes. What a plugin may do is still decided from the manifest installed now.

### Why Pictures Have a Capability of Their Own

Showing a picture and reading a response are different powers: a plugin that shows a service's avatars needs the first, and the user can grant it without granting the second. A separate `images` capability with its own origins says that in the manifest and on the approval, and keeps `fetch`'s meaning unchanged. [UI: Remote Images](../ui/index.md#remote-images) explains why the host, not the plugin, fetches them.

### Why Plugins Call Each Other Through the Host

Isolates share no objects, so one plugin cannot hand another a function or a component. What it can do is answer a call: plain data in, plain data out, carried by the host. That keeps every guarantee of isolation — a provider's state is its own, a caller sees only results — while letting a marketplace, or several, be built in layers.

The host being in the middle is also what makes the arrangement safe to approve. A caller borrows what its provider can reach, so approval shows the provider's reach beside the caller's own; the provider is told by the host who is calling, so it can refuse; and a provider with broad access that changes hands, or widens, stops its callers until the user has looked again.

A provider is named by its plugin name rather than by a separate capability name so that there is one namespace to own, list, collide in, and approve. A plugin that wants to offer two things offers two plugins.

### Why the Home Screen Is a Plugin's

A launcher is a feature, and features belong to plugins. A host-drawn home screen would be the one screen no plugin could replace, and would need the host to decide what a launcher looks like. Instead the host offers a surface and one capability, `plugins`, that any plugin may declare and the user approves like any other; a launcher is then an ordinary plugin that claims the home screen. The first claim wins because that is decidable from manifests with no setting to store; letting the user choose is an open question.

### Why There Are No Package Dependencies

Installing packages runs their lifecycle scripts with the user's permissions, which is incompatible with approval, and needs a package manager the web target cannot have. A plugin that needs a library vendors its source into the marketplace and imports it by relative path; a plugin that needs another plugin's behavior uses it as a provider.

### Why Bytes Cross as Bytes

Data a plugin hands a capability can be as large as the capability allows — 32 MiB for one playback — and a plugin's memory is bounded at 64 MiB. Expanding the data into an array of numbers on its way out of the isolate costs many times its size and fails the plugin for data well inside every bound, and copying it inside the isolate to fix its contents costs its size again. The host instead takes the view itself and copies its elements into its own memory before any plugin code runs again, which fixes the bytes when the request is handed to the host, as a copy in the isolate did. The capability first checks and serialises the rest of the request, and plugin code that runs during that check, such as a `toJSON` or a getter, can still change the array; that changes only what the plugin itself sends. The elements are what a capability takes, rather than what the array's iterator yields, because they are what the array holds: a subclass that iterates, measures or names itself otherwise still holds those bytes. For the same reason a value is taken as a `Uint8Array` by the tag the captured `%TypedArray%.prototype` getter reads from the value itself, not by its prototype chain, which the plugin controls: an object made from `Uint8Array.prototype` holds no bytes, and a `Uint8Array` whose prototype was replaced still holds its own.

On the web the worker posts the plugin's view itself to the page in a structured-clone message, which copies its elements outside the isolate when the message is posted, from the view's internal slots, so a subclass, a replaced prototype or a later change cannot alter them. A view onto an `ArrayBuffer` is neither copied in the isolate, which would cost its size again, nor transferred, which would detach an array the plugin may still use. A structured clone refuses a detached buffer, so an empty view is posted as a new empty array instead. A structured clone shares a view onto a `SharedArrayBuffer` rather than copying it, so a later change would reach the page; the worker posts a new `Uint8Array` holding a copy of such a view's elements instead, made and filled only with the constructor and `%TypedArray%.prototype` functions it captured before any plugin code ran, and tells a shared buffer from another by the captured `SharedArrayBuffer.prototype` `byteLength` getter, which runs no plugin code.

### Why a Plugin Declares Its Own Bounds

The defaults suit most plugins, and a few need more: an editor holding a large file, a client reading a large export. A bound is declared in the manifest, under `capabilities`, because raising it gives the plugin more of the user's machine, which is what the user approves; lowering it gives less and needs nothing. It is a member of `capabilities` rather than one of its own beside it because an earlier `tx` refuses a capability it does not know, so a plugin that needs more than an earlier `tx` would give it is refused there instead of failing as it runs. The ceilings keep one approval from handing a plugin the whole machine — 1,024 MiB of memory is far beyond what a screen needs, and a declared response is held to a quarter of the plugin's memory, which keeps its bound well inside the memory bound. That is not a promise that any response within it fits: a response is delivered whole, as `bytes` and as `text`, and text that expands on delivery, such as text full of control characters, can still exhaust the plugin's memory, so a plugin that reads such data raises its memory or streams it. The quarter applies only to a declared `response`; a plugin that declares none keeps the 4 MiB default whatever its memory. The approval record is the user's grant, so no user setting raises a bound beside it.

### Initial Limits

These are starting values, most of them taken from the prototype. They are design values, not contract, and may be tuned.

| Limit | Value |
|---|---|
| One synchronous run of plugin code | 1 second, of processor time on the desktop and of elapsed time on the web, per [Isolation](#isolation) |
| Start-up of a plugin's worker on the web, before any plugin code runs | 30 seconds; a worker that has not reported it is ready by then fails to start with a diagnostic naming start-up. This is host start-up, not plugin code, and is not charged to the bound above |
| Plugin memory, where enforceable | 64 MiB on the desktop, unless the plugin declares `memory` under [Capabilities](#capabilities), from 1 to 1,024 MiB; not enforced on the web, where a browser gives a page no way to cap a worker's memory |
| One module; all modules of one plugin | A sixteenth of the plugin's memory bound; the memory bound, on the desktop and the web alike |
| The result of one run, as JSON text | A sixteenth of the plugin's memory bound |
| One clipboard write | 1 MiB |
| One paste delivered to a screen | 1 MiB, in UTF-8 once normalised, per [UI: Paste](../ui/index.md#paste) |
| One link address | 2,048 characters of its serialisation, per [UI: Links](../ui/index.md#links) |
| Values one plugin stores | A key of 80 bytes, a value of 4 MiB by default up to 128 MiB, 10,000 keys and 64 MiB in all by default up to 512 MiB, per [Config: The Bounds](../config/index.md#the-bounds) |
| One asset | 8 MiB |
| One file read from a marketplace | 8 MiB |
| One `fetch` response | 4 MiB, unless the plugin declares `response` under [Capabilities](#capabilities), from 1 to 256 MiB and at most a quarter of its memory bound |
| Redirects one `fetch` request or remote image follows, on the desktop | 10 |
| One remote image | An address of 2,048 characters of its serialisation, and 8 MiB received, per [UI: Remote Images](../ui/index.md#remote-images) |
| Remote images kept for one plugin | 64 MiB received, pictures that requests still in flight received in full included |
| Remote image requests in flight for one plugin | 6, the rest waiting, each in flight until its picture is decoded, per [UI: Remote Images](../ui/index.md#remote-images) |
| Remote pictures decoded at once for one plugin | 1 |
| Remote pictures drawn for one plugin | 128 MiB of pixels, at four bytes a pixel, per [UI: Remote Images](../ui/index.md#remote-images) |
| One raster picture, decoded | 8,192 pixels on each side, and 256 MiB of pixels |
| Proportions remembered for one plugin's images | 4,096 sources, the least recently shown forgotten first, per [UI: Images](../ui/index.md#images) |
| One chunk of a streamed response or of a request's body | 64 KiB |
| What is held of a streamed response for a plugin that has not taken it, at which the host stops reading until the plugin takes some | 4 MiB, or 256 chunks |
| Listeners of one plugin, open or opening | 16 |
| Connections to every listener of one running `tx` together | 256, further ones waiting for a place |
| Head of one request to a listener | 64 KiB and 4,096 header lines, and 10 seconds from its first byte to arrive whole |
| An idle connection to a listener, until the first byte of a head | 60 seconds |
| A connection the host closes, until the client closes it too | 2 seconds, what still arrives being read and dropped |
| What is held of one request's body for a plugin that has not taken it, at which the host stops reading | 256 KiB, or 256 chunks |
| Headers a plugin gives one answer | 64 KiB, names and values together, and 4,096 header lines |
| Bytes of one answer the host has taken and not yet sent, headers and compressed ones included | 256 KiB |
| The shortest sleep | 16 milliseconds |
| The wait for the plugins one stop notifies | 2 seconds from the moment the stop is asked for, a run already in progress then included, for all of them together and for the code of the plugins it ends only, a run of a plugin a reload leaves running never being cut short by it: storage writes and removals that reached `tx` before the stop ended are still processed after it, per [Stopping](#stopping); set by the maintainer |
| Collected output of one program | 1 MiB for each of standard output and standard error, for `exec` and `spawn` alike |
| Writes to a running program not yet fully written to its standard input | 4 MiB, each write counting as at least one byte and counting whole until it completes |
| Writes to one playback queued and not yet played | 32 MiB, each write counting as at least one byte and counting whole until it has played |
| Samples a second of one playback | 1,000 to 384,000 |
| Channels of one playback | 1 to 8 |
| Arguments or result of one call between plugins | 1 MiB each, as the JSON text that crosses the host |
| Nesting of each argument and of the result of one call between plugins | 64 levels of arrays and objects |

### Storage Layout

```text
<user data directory>/tx/
  config.json              the host's settings (Config)
  storage/<marketplace>/<plugin>/<key>.json
                           a plugin's stored values, one file per key (Config)
  removed/                 stored values of a marketplace being removed, a new directory per removal (Config)
  marketplaces/<name>      a Git checkout, or a reference to a local directory
  approvals                recorded approvals, per marketplace and plugin
```

A version pin is kept with its checkout, so it lives and dies with the marketplace.

## Constraints

- Plugin signing, provenance, rollback, and hosted catalogs are out of scope.
- Automatic update checks are prohibited; see [Updates: Never Automatic](../updates/index.md#never-automatic).
- A marketplace is one checkout that moves as one. Per-plugin versions and per-plugin compatibility are out of scope; a provider's `version` describes what it provides, not which commit carries it.
- A plugin cannot depend on a package manager, a build step, or code outside its marketplace.
- The host never installs a marketplace to satisfy a `uses` or a `webUses`. A plugin that uses a provider from another marketplace relies on the user having installed that marketplace.
- A provider cannot push to its callers: there are no subscriptions or streamed results, only calls and their results.
- Type declarations for a provider's functions are the provider author's to publish and the caller's to copy; the host does not check that a caller's types match what a provider offers.
- A program `spawn` started is ended when its plugin ends, but not when `tx` itself is killed or crashes: then nothing runs to end it, and it may outlive `tx`.
- `exec` gives a plugin whatever the named program can do with the user's permissions. Approving `exec` of a general-purpose program approves a great deal; the host cannot narrow it and only states it. The same holds, at one remove, for every plugin that uses such a provider.
- Approving `browse` is trusting a plugin to open addresses of its choosing when the user presses a key in it. The host limits what it can open — a key press, one address for each key, and only an address a link could name, opened exactly as checked — and does not show the address before opening it, because what a key means is the plugin's to decide. A link shows its address first and needs no approval, under [UI: Links](../ui/index.md#links).
- Approving `fetch` as `true` lets a plugin send requests to any address it chooses, and approving `images` as `true` lets it load pictures from any `https` address it chooses, the user's own machine and network included in both. The host keeps what it sends and the bounds as they are for a list, and where the approval of a list shows every declared origin, the approval of `true` states the reach plainly; whether to trust a plugin that far is the user's decision, under [Architecture: Trust Posture](../architecture/index.md#trust-posture).
- A listener has no sign-in, no TLS and no limit on how often it is asked. Whatever can reach its address can send it requests: on a loopback address that is every program on the machine and every web page open in a browser on it, so a plugin that acts on a request checks its `host` and `origin` headers. Approving `listen` beside another capability lets whoever reaches the address use that capability as far as the plugin's code allows.
- Plugins are not separated from each other inside a page. The host gives a browser module nothing, and what its plugin is approved for does not come with it. Modules that share a page share the page's network access and everything whoever serves it exposes there, whichever of them that was meant for, and the host can neither limit nor divide it. A plugin that declares only `web` is asked for no approval and can do the same. Whoever serves pages therefore trusts every marketplace whose modules they serve.
- Approving `marketplaces` lets a plugin read private marketplaces and every file in a local directory added as one, and a plugin that also has `fetch`, `listen` or `exec` can send what it read wherever those reach.
- Approving `plugins` is trusting a launcher to open what the user picked. The host limits what opening can do — a key press is required, nothing passes to the opened plugin, and the opened plugin has only what the user approved for it — and does not put a confirmation between a launcher and every plugin it opens, because a launcher that needs one is no launcher.
- Timers other than `tx.sleep`, background work while nothing has asked for the plugin, file access other than reading installed marketplaces, environment variables, sockets other than an HTTP listener, and clipboard reads are not offered. A paste the user makes reaches a screen under [UI: Paste](../ui/index.md#paste).
- The stop notice is a chance to save, not a guarantee. It is not given when the process is killed, crashes or loses power, when a plugin fails, or for longer than the bound, and on the web it is given at page close without waiting. A plugin that cannot afford to lose something writes it when it changes.
- Reduced retrieval does not reduce how much commit history is retrieved.
- A marketplace SHOULD declare a `tx` range, so a `tx` that does not understand its manifest refuses it with a clear diagnostic.

## Open Questions

- Which further host capabilities are needed first: reading named environment variables, access to named directories, streaming output from a running program, binary request and response bodies?
- Should a `uses` be allowed to be optional, so a plugin runs with reduced function when a provider is missing?
- Should a provider be able to restrict which plugins may use it, by marketplace or by name?
- Should a provider be able to notify its callers, or stream a result, rather than only answer calls?
- Should two major versions of one provider be installable side by side?
- Should the host help with a provider's types, for instance by letting a caller import them from the provider's marketplace when both are installed?
- Should approval be revocable without removing the marketplace?
- Should marketplaces be manageable from inside the application as well as from the command line?
- Should the host offer a declarative way to describe a command's arguments, so plugins do not each parse them by hand and root usage can show them?
- Whether a marketplace author can declare, short of the user asking for the complete tree, that their plugins reach outside the directories derived from the manifest, so a reduced retrieval is never attempted, remains unresolved. The same question applies to `marketplace export`.
- Should `marketplace export` be able to verify that a plugin's whole module graph and assets were exported, by resolving its imports?
- How does the desktop host keep deeply nested plugin source from aborting it while types are stripped? The transformer has no recursion limit, so a module nested deeply enough overflows the native stack and ends the host process, which [Isolation](#isolation) forbids. [0048](../../changes/0048-run-plugins-in-an-isolate.md) accepted this risk on 2026-12-12 and records the thresholds measured and the remedies considered: a dedicated large-stack thread, a child process for stripping, or a depth-limited pre-parser.
- How is isolation on the web enforced beyond removing globals — in particular, whether a content security policy can restrict plugin code without also blocking the `fetch` capability, which must reach origins unknown when the bundle is built? [0050](../../changes/0050-add-the-web-target.md) ships a policy that stops plugin code from evaluating strings as code and from loading scripts, and leaves `connect-src` open for the `fetch` capability; plugin code reaches no network facility only because the worker's lockdown removes them all. Whether a policy can also close the network to plugin code while `fetch` stays open is unresolved.

## References

- [Architecture](../architecture/)
- [UI](../ui/)
- [Dialogs](../dialogs/)
- [Grid](../grid/)
- [Config](../config/)
- [Updates](../updates/)
- [Change 0048: Run Plugins in an Isolate](../../changes/0048-run-plugins-in-an-isolate.md)
- [Change 0051: Add Marketplaces](../../changes/0051-add-marketplaces.md)
- [Change 0052: Add the Launch Surface](../../changes/0052-add-the-launch-surface.md)
- [Change 0053: Grant Declared Capabilities](../../changes/0053-grant-declared-capabilities.md)
- [Change 0060: Let Plugins Provide Capabilities](../../changes/0060-let-plugins-provide-capabilities.md)
- [Change 0064: Move Plugin Storage Out of the Document](../../changes/0064-move-plugin-storage-out-of-the-document.md)
- [Change 0065: Stream Fetch Responses](../../changes/0065-stream-fetch-responses.md)
- [Change 0066: Let Plugins Sleep](../../changes/0066-let-plugins-sleep.md)
- [Change 0068: Paste Into Screens](../../changes/0068-paste-into-screens.md)
- [Change 0069: Open Links on Nodes](../../changes/0069-open-links-on-nodes.md)
- [Change 0070: Let Plugins Open Addresses](../../changes/0070-let-plugins-open-addresses.md)
- [Change 0071: Size Images by Their Proportions](../../changes/0071-size-images-by-their-proportions.md)
- [Change 0072: Show Remote Images](../../changes/0072-show-remote-images.md)
- [Change 0073: Let a Plugin Allow Any Origin](../../changes/0073-let-a-plugin-allow-any-origin.md)
- [Change 0074: Give Plugins a Stop Notice](../../changes/0074-give-plugins-a-stop-notice.md)
- [Change 0075: Drive tx Without a Window](../../changes/0075-drive-tx-without-a-window.md)
- [Change 0076: Pass Bytes to Exec Stdin](../../changes/0076-pass-bytes-to-exec-stdin.md)
- [Change 0077: Spawn Running Programs](../../changes/0077-spawn-running-programs.md)
- [Change 0078: Play Audio](../../changes/0078-play-audio.md)
- [Change 0079: Share the Desktop Audio Output](../../changes/0079-share-the-desktop-audio-output.md)
- [Change 0080: Pass Bytes to the Host as Bytes](../../changes/0080-pass-bytes-to-the-host-as-bytes.md)
- [Change 0081: Pass Bytes to the Page as Bytes](../../changes/0081-pass-bytes-to-the-page-as-bytes.md)
- [Change 0084: Slow a Stream to Its Reader](../../changes/0084-slow-a-stream-to-its-reader.md)
- [Change 0085: Let Plugins Accept HTTP Requests](../../changes/0085-let-plugins-accept-http-requests.md)
- [Change 0086: Let a Plugin Declare a Browser Module](../../changes/0086-let-a-plugin-declare-a-browser-module.md)
- [Change 0087: Read Installed Marketplaces](../../changes/0087-read-installed-marketplaces.md)
- [Change 0089: Update a Marketplace From a Plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md)
- [Change 0090: Compress Answers](../../changes/0090-compress-answers.md)
- [Change 0093: Bound the Chunks a Stream Holds](../../changes/0093-bound-the-chunks-a-stream-holds.md)
- [Change 0094: Narrow a Request to Given Origins](../../changes/0094-narrow-a-request-to-given-origins.md)
- [Change 0102: Bound a Run by What It Computes](../../changes/0102-bound-a-run-by-what-it-computes.md)
- [Change 0104: Let a Face Declare Its Own Uses](../../changes/0104-let-a-face-declare-its-own-uses.md)
- [Change 0110: Say Why a Face Is Held Back](../../changes/0110-say-why-a-face-is-held-back.md)
- [RFC 9110: HTTP Semantics](https://www.rfc-editor.org/rfc/rfc9110)
- [RFC 9112: HTTP/1.1](https://www.rfc-editor.org/rfc/rfc9112)
- [HTML: the `pagehide` event](https://html.spec.whatwg.org/multipage/indices.html#event-pagehide)
- [Architecture: Trust Posture](../architecture/index.md#trust-posture)
- [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html)
- [npm semver ranges](https://github.com/npm/node-semver#ranges)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0048-run-plugins-in-an-isolate](../../changes/0048-run-plugins-in-an-isolate.md) |
| 2026-12-12 | Open question on deeply nested plugin source overflowing the stack while types are stripped | [0048-run-plugins-in-an-isolate](../../changes/0048-run-plugins-in-an-isolate.md) |
| 2026-12-13 | The web's content security policy recorded against the open question on web isolation; the memory bound is not enforced on the web | [0050-add-the-web-target](../../changes/0050-add-the-web-target.md) |
| 2026-12-13 | The per-plugin storage bound added to the initial limits | [0054-add-plugin-storage](../../changes/0054-add-plugin-storage.md) |
| 2026-12-13 | The start-up watchdog for a plugin's worker on the web added to the initial limits | — |
| 2026-12-13 | The bound on a call between plugins set to 1 MiB for its arguments and for its result | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-13 | The nesting of a call's arguments and result bounded to 64 levels | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-13 | A call to a provider made while the caller's entry module evaluates is delivered after evaluation, and rejects when evaluation awaits it | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-13 | `then` reserved on what `tx.use` returns, so that it can be awaited | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-13 | An approval entry that cannot be read approves nothing and leaves the rest of the record readable | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-13 | A provider that fails starts afresh from its definition as it was last loaded or reloaded | [0060-let-plugins-provide-capabilities](../../changes/0060-let-plugins-provide-capabilities.md) |
| 2026-12-14 | By the maintainer's decision, the user is responsible for what they install and the host does not second-guess what it approved, under Architecture's trust posture; storage is no longer called no secret store, and no constraint says no host capability is one | [0064-move-plugin-storage-out-of-the-document](../../changes/0064-move-plugin-storage-out-of-the-document.md) |
| 2026-12-14 | The storage bounds in the initial limits follow Config: an 80-byte key, a 4 MiB value, 10,000 keys and 64 MiB per plugin; plugin values are kept under `storage/`; resolve whether there is a secret store | [0064-move-plugin-storage-out-of-the-document](../../changes/0064-move-plugin-storage-out-of-the-document.md) |
| 2026-12-14 | A `fetch` request may ask for its body as a stream of chunks split on character boundaries, paced by drawing, with 64 KiB chunks and 4 MiB held for the plugin, and closed at once by `close()` or by leaving the loop, even while the server is silent | [0065-stream-fetch-responses](../../changes/0065-stream-fetch-responses.md) |
| 2026-12-14 | Add `tx.sleep`, with a shortest sleep of 16 milliseconds and no capability; timers are offered through it alone; resolve whether plugins have timers | [0066-let-plugins-sleep](../../changes/0066-let-plugins-sleep.md) |
| 2026-12-14 | Text the user pastes reaches a screen with no capability, under UI: Paste, while reading the clipboard stays not offered; one paste delivered to a screen is bounded at 1 MiB | [0068-paste-into-screens](../../changes/0068-paste-into-screens.md) |
| 2026-12-14 | The address of a link a description names is bounded at 2,048 characters of its serialisation | [0069-open-links-on-nodes](../../changes/0069-open-links-on-nodes.md) |
| 2026-12-14 | Add the `browse` capability: `tx.browse(url)` opens an address a link could name, returning nothing, only while the plugin answers a key the user pressed and once for each such key, refused in a headless command as not provided by the target, and opened as a link is | [0070-let-plugins-open-addresses](../../changes/0070-let-plugins-open-addresses.md) |
| 2026-12-14 | Proportions remembered for one plugin's images are bounded at 4,096 sources | [0071-size-images-by-their-proportions](../../changes/0071-size-images-by-their-proportions.md) |
| 2026-12-14 | Add the `images` capability: pictures from its `https` origins, requested and kept by the host and never given to the plugin; approval of a list shows every declared origin, and approval of `true` says plainly that the plugin can load and show pictures from any `https` address; a remote image is bounded at an address of 2,048 characters and 8 MiB received, 64 MiB are kept for one plugin, six requests are in flight for one plugin, one picture decoded at a time, and 128 MiB of pixels drawn, and a decoded raster picture at 8,192 pixels a side and 256 MiB; the ten redirects a desktop `fetch` follows are stated as a limit and bind remote images too | [0072-show-remote-images](../../changes/0072-show-remote-images.md) |
| 2026-12-14 | `fetch`, streamed requests included, and `images` accept `true` in place of an origin list, allowing every origin a list could name, with every other rule unchanged; the list stays the default; approval of a list still shows every declared origin, and approval of `true` says plainly which addresses the plugin can then reach, any address for `fetch` and any `https` address for `images`, the user's own machine and network included; a list replaced by `true` is a wider declaration | [0073-let-a-plugin-allow-any-origin](../../changes/0073-let-a-plugin-allow-any-origin.md) |
| 2026-12-15 | A remote image request counts as in flight until its picture is decoded, and the 64 MiB kept for one plugin include pictures that requests still in flight received in full | [0072-show-remote-images](../../changes/0072-show-remote-images.md) |
| 2026-12-15 | Add `tx.stopping`: one handler, registered while the entry module evaluates, called once when `tx` stops the plugin on purpose — quitting, reloading, a command ending, SIGINT or SIGTERM, and on the web the page being discarded — and never after a failure or on leaving a screen; handlers are called in turn, the plugin the stop is about first and the rest in the order they started, while every plugin being stopped keeps running, and the code of the plugins a stop ends is given at most 2 seconds in all, measured from the moment the stop is asked for with a run already in progress counted, a handler not reached by then never being called, while a run of a plugin a reload leaves running is never cut short by the stop; storage writes and removals that reached `tx` before the stop ended are processed even past the bound, whatever becomes of the run that asked for them, landing whole or rejecting as at any other time; dialogs, a command's `open` and, from the moment the stop is asked for, the members a key gates are refused meanwhile, and no provider is started for any caller, and streamed chunks are not paced by drawing; a failure while stopping goes to standard error or the console; a quit during a reload ends the reload's stop at once and stops the plugins still running under its own bound; the notice at web page close is sent without waiting | [0074-give-plugins-a-stop-notice](../../changes/0074-give-plugins-a-stop-notice.md) |
| 2026-12-15 | In an application driven without a window, a permitted clipboard write and a permitted `tx.browse` address are recorded for the driver instead of reaching the system clipboard or the platform, and the call returns as a permitted one does; no picture is requested for `images` | [0075-drive-tx-without-a-window](../../changes/0075-drive-tx-without-a-window.md) |
| 2026-12-18 | `exec` accepts `stdin` as text or a `Uint8Array` and gives it to the program exactly: text as UTF-8 and bytes unchanged | [0076-pass-bytes-to-exec-stdin](../../changes/0076-pass-bytes-to-exec-stdin.md) |
| 2026-12-18 | Add `tx.spawn` under `exec`: a declared program started and fed its standard input in pieces through a handle with `write`, `close`, `kill` and `wait`, ended with its plugin, refused as `exec` is; 4 MiB of writes not yet written to a running program's standard input | [0077-spawn-running-programs](../../changes/0077-spawn-running-programs.md) |
| 2026-12-18 | Add the `audio` capability: `tx.audio.play` plays a WAV file or raw PCM on the system's default output, whole or written through a handle with `write`, `close`, `stop` and `wait`, playbacks mixed and ended with their plugin; 32 MiB queued and not yet played for one playback; refused on the web | [0078-play-audio](../../changes/0078-play-audio.md) |
| 2026-12-18 | `tx.audio` plays on the web through Web Audio, in one audio context per plugin opened by its first `play` and closed once idle; `play` rejects at once while the page has had no user activation and the context is not already running; a context that stops on its own stops its playbacks; a browser with no Web Audio refuses `audio` as a capability the target does not provide | [0078-play-audio](../../changes/0078-play-audio.md) |
| 2026-12-18 | On the desktop every plugin plays on one output device, mixed, while each keeps its own playbacks; a lost device stops every plugin's playbacks; a device is opened only once the one before it has been released; `play` opens the device without holding up the plugin, so the open is not charged to its run, and a playback whose plugin ends while it opens plays nothing; a RIFF length that leaves out an odd-sized data chunk's pad byte is accepted | [0079-share-the-desktop-audio-output](../../changes/0079-share-the-desktop-audio-output.md) |
| 2026-12-18 | A capability takes as its bytes the elements of a `Uint8Array` view when the request is handed to the host, whatever a subclass defines, and none from a detached array, deciding what is a `Uint8Array` by the value and not its prototype; on the desktop they cross to the host as bytes, costing the plugin nothing beyond its own array | [0080-pass-bytes-to-the-host-as-bytes](../../changes/0080-pass-bytes-to-the-host-as-bytes.md) |
| 2026-12-18 | On the web a capability's bytes cross from the plugin's worker to the page as a `Uint8Array` in a structured-clone message, the plugin's view posted as it is and left whole, rather than as an array of numbers in JSON | [0081-pass-bytes-to-the-page-as-bytes](../../changes/0081-pass-bytes-to-the-page-as-bytes.md) |
| 2026-12-20 | A plugin may declare its own memory bound, `memory`, from 1 to 1,024 MiB, and its own bound on one `fetch` response, `response`, from 1 to 256 MiB and at most a quarter of its memory, under `capabilities`; the bounds on modules and on the result of one run follow its memory bound on both targets; a bound above its default is approved like a capability, one at or below it needs no approval, and a provider's bound widens nothing for its users | [0082-configure-plugin-bounds](../../changes/0082-configure-plugin-bounds.md) |
| 2026-12-24 | While the bytes held for a stream are at their bound, the host reads no more from its connection, or on the web from the browser's reader, which slows the server, on the web as far as the browser slows it, and reads on once the plugin has taken some; a stream no longer fails for being read slowly | [0084-slow-a-stream-to-its-reader](../../changes/0084-slow-a-stream-to-its-reader.md) |
| 2026-12-24 | Add the `listen` capability: on the desktop a plugin accepts HTTP/1.1 requests on declared addresses, or any with `true`, and answers each with a function, with streamed bodies both ways, notice of a client that left, and bounds; an answer that fails is one failed request and not a plugin failure, while an exceeded bound still ends the plugin | [0085-let-plugins-accept-http-requests](../../changes/0085-let-plugins-accept-http-requests.md) |
| 2026-12-24 | A plugin may name a browser module, with its style sheets and type declarations, in `web`, beside or in place of `entry`; the host checks, retrieves and updates those files and never runs them; a plugin with no `entry` is installed, listed and named, has no screen or command, may satisfy a `uses` and offers no functions to `tx.use`; approval says what sharing a page means | [0086-let-a-plugin-declare-a-browser-module](../../changes/0086-let-a-plugin-declare-a-browser-module.md) |
| 2026-12-24 | Add the `marketplaces` capability: on the desktop a plugin lists the installed marketplaces with their manifests, reads their files at the commit installed or an earlier one still kept, and gets a TypeScript or JSX module as JavaScript with its imports listed | [0087-read-installed-marketplaces](../../changes/0087-read-installed-marketplaces.md) |
| 2026-12-24 | A plugin approved for `marketplaces` may have one cloned marketplace updated from its remote, through `tx.marketplaces.update` | [0089-update-a-marketplace-from-a-plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md) |
| 2026-12-24 | An answer to an HTTP request may ask for its body to be compressed with gzip | [0090-compress-answers](../../changes/0090-compress-answers.md) |
| 2026-12-25 | A `fetch` request may give the origins it may reach, out of those approved, for its URL and every redirect followed; state that `authorization`, `cookie` and `proxy-authorization` are dropped when a redirect changes origin | [0094-narrow-a-request-to-given-origins](../../changes/0094-narrow-a-request-to-given-origins.md) |
| 2026-12-25 | The host also stops reading a streamed response while 256 chunks of it are held for the plugin, however few bytes they carry, and reads on once the plugin has taken some | [0093-bound-the-chunks-a-stream-holds](../../changes/0093-bound-the-chunks-a-stream-holds.md) |
| 2026-12-25 | On the desktop the bound on one synchronous run counts the processor time the run uses instead of elapsed time; the web keeps elapsed time | [0102-bound-a-run-by-what-it-computes](../../changes/0102-bound-a-run-by-what-it-computes.md) |
| 2026-12-26 | A plugin may name in `webUses` the plugins only its browser module uses: one that is missing or not approved holds back the module and not the plugin, the record keeps what was approved for it apart, and `tx.marketplaces.list()` tells it in `withheldWeb` | [0104-let-a-face-declare-its-own-uses](../../changes/0104-let-a-face-declare-its-own-uses.md) |
| 2026-12-26 | Approving a widened provider records for the plugins that use it only what the request showed, for `uses` as for `webUses` | — |
| 2026-12-26 | Once a request's body has ended, the host looks whether the client has left before it takes up an answer, and sends nothing to one that has | — |
| 2026-12-26 | `tx.marketplaces.list()` tells in `blocked` why a plugin that does not wait for its own approval would not run; the reason names the command that approves a withheld provider | [0110-say-why-a-face-is-held-back](../../changes/0110-say-why-a-face-is-held-back.md) |
| 2026-12-29 | Make plugin storage bounds configurable with ceilings of 128 MiB per value and 512 MiB total | [0114-raise-plugin-storage-bounds](../../changes/0114-raise-plugin-storage-bounds.md) |
