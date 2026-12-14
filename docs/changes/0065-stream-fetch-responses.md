# 0065: Stream Fetch Responses

## Summary

Let a `fetch` request ask for its body as a stream: `tx.fetch` resolves once status and headers arrive, with a body the plugin iterates asynchronously in chunks of bytes and UTF-8 text split only on character boundaries. `close()` on the response closes the connection at once, even while the loop is waiting on a silent server, and leaving the loop between chunks does the same; the origin, redirect and cross-origin rules of `fetch` apply unchanged, what the host holds for a plugin that has not taken it is bounded, and chunks that arrive faster than the screen is drawn are delivered together before one description. Implements [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), the `stream` member of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), and the pacing of streamed chunks in [UI: Screens](../specs/ui/index.md#screens).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0050, 0053, 0066

## Motivation

- A chat plugin streaming a model's answer shows nothing until the whole answer has arrived, which for a long answer is tens of seconds of an empty screen, and an answer longer than 4 MiB fails outright. Logs and event streams cannot be followed at all.
- A plugin cannot decode a stream itself: the isolate has no `TextDecoder`, and bytes split in the middle of a character would decode wrongly in any case.
- A stream that asked for a description after every piece would draw hundreds of frames a second nobody sees.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Every capability MUST be tested refusing what was not declared, what was declared but not approved, and what the target cannot provide, as well as granting what was approved.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), the `stream` member and the `fetch` bullet of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), the two limits [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) adds for streams, and the pacing bullet of [UI: Screens](../specs/ui/index.md#screens) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Splitting received bytes into chunks — at most the chunk bound, each ending on a character boundary, with the trailing bytes of an unfinished character held and an unfinished character at the end of the body decoded as U+FFFD — MUST be one piece of code with no dependency on the network, shared by both targets, so it meets the coverage bar and both targets split a body identically. The incremental decoder `tx-plugin` already has in `text.rs` is the starting point.
- The completion a capability delivers today settles one promise once. A streamed request needs a request that delivers its headers once and then chunks until the body ends, fails or is closed; the protocol between the runtime and the host MUST gain that, together with a request from the runtime that closes a stream, in the desktop engine and the web worker alike.
- On the desktop, the body MUST be read so that a close drops the connection at once even while a read is waiting on a silent server: the read is raced against a cancellation signal, or the connection is shut down from the side that closes it. A blocking read on a thread that notices a close only when the next bytes arrive does not meet this, which rules out reading the body as `fetch` reads it today. The cases that close are the plugin calling `close()` or leaving its loop, the held bytes passing their bound, the plugin failing, being reloaded or exiting, and the command it was opened in ending. On the web, where the page sends the request for the plugin's worker, the request MUST be sent with an abort signal, aborted in the same cases, and the body read through the response's stream reader.
- Holding chunks while the previous description is not yet drawn MUST be decided in `tx-ui`'s session, with no dependency on the UI framework, so it meets the coverage bar and behaves the same on both targets. It MUST NOT hold back a key or pointer event.
- `fetch` MUST be tested refusing a streamed request that was not declared, that was declared but not approved, and that goes to an undeclared origin or redirects to one, on both targets; a streamed request on the web to an origin the browser blocks MUST be tested failing as a blocked request. A `stream` that is not a boolean MUST be tested rejecting.
- `plugins/api/tx.d.ts` MUST gain `stream` on `FetchRequest`, `FetchStream` with its `close`, `FetchChunk`, and the three signatures of `fetch` that [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api) declares — `FetchStream` for a request whose `stream` is `true`, `FetchResponse` for one whose `stream` is absent or `false`, and either for a request whose `stream` is only known to be a boolean — in the same pull request as the host.
- The demonstration marketplace MUST stream a response and show it as it arrives, with a key that starts the stream and one that calls `close()` on it, even while it waits, on both targets. It needs a source that streams; [Design: Decisions](#decisions) settles which.
- `docs/manual/plugins.md` MUST describe `stream` and what each of the three `fetch` signatures resolves with, iterating the body, the chunks and their text, `close()` and leaving the loop, how to keep a time bound by racing `tx.sleep` against the stream and calling `close()`, the two bounds, the absence of a time bound, pacing by drawing, and that a streamed response cannot be returned from a provider.

## Design

### Approach

The runtime's `tx.fetch` sends `stream` with the request. The host checks the request exactly as today, then answers the request's promise with the status and headers as soon as they arrive, and keeps the request open: each chunk the shared splitter produces is a further delivery for that request, the body's end or a failure a final one. The runtime turns those deliveries into an async iterator whose `next` resolves with the next held chunk or waits for one. The response's `close` does nothing on a settled stream, as [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses) defines it — one whose plugin has been given `{ done: true }` or a failure. Otherwise it sends the close request while the request is still open, discards what is held even when the server has already ended the body, and resolves a waiting `next` as finished; the iterator's `return` calls it. The host counts the bytes it holds for each open stream and fails the stream past the bound. In `tx-ui`, a delivery that carries a chunk for a plugin whose last description has not yet been drawn is held, and the held chunks are delivered together once it has, followed by one description.

### Decisions

- **Decision**: Opt in with `stream: true` on `FetchRequest`; the same `fetch` capability and declaration.
  - **Why**: A stream reaches exactly the origins a request reaches, so there is nothing new to approve, and a plugin that does not ask gets the response it gets today.
  - **Alternatives considered**: A separate `tx.stream` member and capability, which would need its own declaration and approval for no wider reach.
- **Decision**: The body is an async iterator of `{ bytes, text }` chunks; leaving the loop between chunks closes the connection, and the response's `close()` closes it at any moment.
  - **Why**: `for await` is the shape plugin authors already know, its `break` already calls `return`, and carrying `text` beside `bytes` answers the missing `TextDecoder`. A loop waiting on a silent server cannot `break` until a step resolves, so a timeout or a cancel key needs a member another task can call; resolving the waiting step as finished, rather than rejecting it, lets the loop end as if the body had ended. `close()` stops doing anything only once the stream is settled — the plugin has been given the end or a failure — not once the server stops sending, so closing a stream whose server has finished but whose chunks are still held discards them, and `close()` means the same whether or not the last byte has arrived.
  - **Alternatives considered**: A `ReadableStream`, which the isolate does not have and the declarations cannot describe without the DOM library; callbacks, which have no natural way to stop.
- **Decision**: A chunk holds at most 64 KiB.
  - **Why**: Large enough that a fast download needs few deliveries, small enough that one delivery, in whatever form it crosses into the plugin, stays far below the plugin's memory and the 4 MiB held for it.
  - **Alternatives considered**: Delivering each network read as it comes, which on the desktop can be 1 MiB or more at once and differs between targets.
- **Decision**: The host holds at most 4 MiB a plugin has not taken; past it the stream fails and its connection closes.
  - **Why**: The same as the bound on a whole response, so a stream never holds more than a response would; a plugin that reads its stream never comes near it, and one that stops reading cannot make the host keep a body without end.
  - **Alternatives considered**: Back-pressure — stopping reading the connection while the plugin does not read — which keeps a stalled connection open indefinitely for a plugin that never iterates.
- **Decision**: No bound on a stream's total size, its duration, or how long it may go silent.
  - **Why**: A stream's length and its pauses are the server's — a model thinking before it answers, an event stream waiting for an event — and `fetch` sets no time bound of its own. A plugin that wants one races `tx.sleep` against the stream and calls `close()`, which ends its loop even while the server is silent.
  - **Alternatives considered**: A two-minute idle bound, which would cut off a model that thinks for longer before its first word; a total bound, which would make following a log impossible. Without an idle bound, closing has to reach a connection that is waiting on a silent server, which `close()` and the functional requirements provide.
- **Decision**: Chunks are paced by drawing, not by a timer: held while the previous description is not yet drawn, then delivered together before one description.
  - **Why**: It bounds descriptions to the frames actually drawn, delays no chunk by more than one frame, and adds no timer to the host. Tests drive it by drawing, not by waiting.
  - **Alternatives considered**: Merging held chunks into fewer, larger ones, which would break the chunk bound or need a second split; a fixed interval, which would add a timer and a value to tune.
- **Decision**: The demonstration streams from a source on a fixed loopback address, `http://127.0.0.1:7357`, that the repository's own tools serve: `tx-browser serve` (which `mise run demo:web` runs) serves it alongside the bundle, and a new `mise run demo:stream` serves it alone for `mise run demo:desktop`. It answers with an open CORS header so the page may read it, and sends text slowly, with multi-byte characters split between writes.
  - **Why**: A declared origin must be fixed in the manifest, the demonstration must not depend on a third party's service, and a source the repository serves can split characters on purpose. With no source running, the screen shows the request failing, which is itself worth showing.
  - **Alternatives considered**: A public echo service, which sends the user's requests to a third party and may change or vanish; streaming from the deployment's own origin, which is not fixed and does not exist on the desktop.

### Verification Gates

- The web backend is expected to resolve a response once its headers arrive, to deliver its body through the stream reader in pieces as the server writes them, and to close the connection when the request is aborted, even while the server is silent, as `close()` aborts it. The implementer MUST confirm each in the browser test harness, under WebGPU and under WebGL 2, against the test server's slow, endless and silent streams, and MUST confirm from the server's side that aborting closes the connection. If the browser buffers the body, or keeps the connection open after cancelling, stop and report to the maintainer before working around it.

### Non-Goals

- Streaming a request body, and streaming output from `exec`.
- Streaming or pushing from a provider to its callers; [Plugin System: Constraints](../specs/plugin-system/index.md#constraints) keeps calls and their results.
- WebSockets, server-sent events parsed by the host, and any other protocol than HTTP.
- A time bound on a stream.

## Tasks

- [x] The stream on both targets
  - [x] The shared splitter in `tx-plugin`: the chunk bound, character boundaries, held trailing bytes, U+FFFD for invalid and unfinished sequences, bytes concatenating to the body exactly; unit tests for `café` split inside `é`, a four-byte character split three ways, a chunk at the bound, and an empty body
  - [x] The request that delivers headers and then chunks, and the request that closes a stream, in the protocol, the desktop engine and the web worker
  - [x] `tx-plugin` desktop: a read a close interrupts, the held-bytes bound, close on `close()` while a `next` waits and between chunks, close on `return`, close when the plugin fails, is reloaded or exits and when a command ends; failure after headers; tests against a local server for each, including a server that sends the headers and then nothing, seeing its connection closed on `close()` while a `next` waits, on reload and when the command ends, and for `stream` that is not a boolean
  - [x] `tx-plugin` web: send the request with an abort signal, read through the response's stream reader, abort in the same cases, the same splitter and bound
  - [x] The runtime's async iterator and `close`: `next` waiting for a chunk; `close()` resolving a waiting `next` as finished and every later one too; `close()` twice, and on a settled stream — after `{ done: true }` or a failure was given — doing nothing; `close()`, and leaving the loop, after the server ended the body with chunks held, discarding them and resolving the next `next` as finished; `return` closing as `close()` does; rejection on failure; on both targets
  - [x] Refusal tests on both targets: undeclared, unapproved, an undeclared origin, a redirect to one, and on the web a blocked cross-origin request
- [x] Pacing in `tx-ui`
  - [x] Hold chunk deliveries while the plugin's last description is not drawn, deliver them together, then one description; keys and pointer events never held behind them; session tests with a fake engine
- [x] Browser scenarios under WebGPU and WebGL 2
  - [x] Text arriving a piece at a time is on screen before the next piece; leaving the loop closes the connection, seen from the test server; a server that sends the headers and then nothing sees its connection closed when a sleep-based timeout calls `close()` while the loop waits, the loop ending without an error, and when the plugin is reloaded; the held-bytes bound fails a stream a plugin does not read; every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `stream`, `FetchStream` with `close`, `FetchChunk` and the three signatures of `fetch`
  - [x] Type fixtures `mise run check:types` compiles: in `plugins/api/fixture/`, a request with `stream: true` used as a `FetchStream`, one without `stream` and one with `stream: false` used as a `FetchResponse`, and one whose `stream` is a `boolean` narrowed before either is used; in `plugins/api/rejected/`, the last used as a `FetchResponse` without narrowing, and a streamed response's `text` read, each named after the diagnostic it expects
  - [x] The demonstration's stream source in `tx-browser`, served by `tx-browser serve` and by a new `mise run demo:stream`; a demonstration screen that declares `fetch` to `http://127.0.0.1:7357`, streams from it, and has keys to start it and to call `close()` on it
  - [x] Describe streamed responses in `docs/manual/plugins.md`, including what each of the three `fetch` signatures resolves with, and `mise run demo:stream` in its demonstration section
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

- Is the fixed loopback port 7357 for the demonstration's stream acceptable to the maintainer? When it is taken, `tx-browser serve` should say so and serve the bundle without the stream, and the demonstration screen shows the request failing. This change proceeds with 7357 unless told otherwise.

## Shared Sections

This change, [0066](./0066-let-plugins-sleep.md) and [0064](./0064-move-plugin-storage-out-of-the-document.md) each add rows to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits); this change and 0066 each change the `tx` object in [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), the plugin API declarations, and the manual's capability sections. This change and [0067](./0067-draw-a-spinner.md) each add a requirement to [UI](../specs/ui/), in different sections. This change depends on 0066: its silent-server tests time a stream out with `tx.sleep`, and the manual tells a plugin to keep a time bound the same way, so 0066 lands first. 0064 and 0067 depend on neither. [0068](./0068-paste-into-screens.md) also adds a row to Initial Limits, a member to `Screen` beside this change's bullet in UI: Screens, and rows to the UI changelog, and depends on none of these, nor they on it. Whichever of the others lands later merges its rows and members beside the earlier's.

## References

- Spec: [Plugin System](../specs/plugin-system/), [UI](../specs/ui/)
- Related changes: [0050-add-the-web-target](./0050-add-the-web-target.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
