# 0085: Let Plugins Accept HTTP Requests

## Summary

Add `tx.listen`: a plugin approved for the new `listen` capability accepts HTTP requests on an address it declared and answers each one with a function, reading and writing bodies as streams. The host owns the protocol and the bounds. Implements [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0053, 0074, 0084

## Motivation

- A plugin can call a service and cannot be one. A webhook receiver, a preview of a file being edited, or a small API over a plugin's data needs a program outside `tx` today, reached through `exec`, which approves far more than accepting requests.
- A headless command already runs for as long as it waits, so `tx <plugin>` can be a server the user starts and stops like any other; only the socket is missing.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. On the web, `tx.listen` being refused MUST be tested in the worker harness (`crates/tx-plugin/tests/worker.rs`), and a deployment whose plugin declares `listen` being validated and showing its approval text in the deployment tests (`crates/tx-web/tests/`); everything else exists only on the desktop.
- The manifest MUST be tested accepting an IPv4 and an IPv6 address, several addresses and `true`, and refusing an empty array, a host name, an address without a port, port 0, a scope identifier, `false` and any other shape, each with a message naming the field.
- Approval MUST be tested for the text of a loopback address, of any other address and of `true`, for a list widened by an address or replaced by `true`, and for a provider's `listen` counting toward what it reaches.
- `tx.listen` MUST be tested refused when undeclared, unapproved, for an address outside the list, for `0.0.0.0` when only `127.0.0.1` on that port is declared, and while the plugin is being stopped; and rejecting for an address in use, for one listener too many and with a `TypeError` for a malformed request.
- Requests MUST be tested over real sockets: several on one connection, the second sent while the first answer is still being made, in the same packet as the first request too, and not reaching `answer` until that has been sent, with the whole time for its head then, several at once interleaving at awaits, bodies both ways that arrive and leave in pieces, a client slower than the answer and a plugin slower than the request, `HEAD`, 204, 205 and 304, a client that expects `100-continue` while `answer` awaits something else first, every malformed or late head the host answers itself without calling `answer`, a body found malformed or cut short after `answer` was called, an answer sent before the body has arrived, with another request behind it that MUST NOT be answered, a small body never read and one left after its first chunk, each with the connection used again and nothing of it held, a step of the iteration pending when the answer has been sent and one first taken afterwards, each rejecting once and finishing from then on, a step pending when the plugin leaves the iteration, a head with no `host`, two or an invalid one, a target that is a whole URL with another `host`, `OPTIONS *`, a connection idle past its time, when new and after an answer, a first byte that comes late in the idle time and still leaves its head the whole time a head may take, and each bound, the one on connections shared by two listeners of two plugins, with one chunk, one whole body and one compressed answer each far over the unsent bound, an array changed after it was given as a body or a chunk that does not change what is sent, and a header value outside ASCII and one that is not UTF-8.
- A client that leaves MUST be tested before, during and after the answer, with a generator, with an iterator whose `return` is observed, and with a `fetch` stream passed on as the answer, whose server sees its connection close; and `wait()` MUST be tested for each way a connection ends before the answer is whole.
- The line a failure writes MUST be tested to hold only what [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests) allows, for a request with a query, headers and a body, and to escape control characters in the method and the message.
- Failures MUST be tested: a throw, a rejection, an invalid answer, an invalid header name and value, headers over their bound, a body that fails after the headers, none of which stops another request in progress; and an exceeded time bound, an exceeded memory bound and an unawaited exception, each of which fails the plugin and makes a command exit 1.
- The end of a listener MUST be tested for `close()` with an idle connection, a head half arrived and a request in progress, a command ending, a reload that listens on the same address again, a quit with a request in progress, and a plugin failure.
- Compression MUST be tested asked for and not, with a client that accepts gzip and one that does not, with a `content-encoding` already named, for the headers it changes and the ones it leaves, for a `HEAD` that gets the headers a `GET` does with nothing taken from a streamed body, and for a streamed chunk being decoded by the client before the next is produced.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The `listen` capability, its approval text, `tx.listen`, its bounds and its ends MUST behave as [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests), [Plugin System: Approval](../specs/plugin-system/index.md#approval), [Plugin System: Stopping](../specs/plugin-system/index.md#stopping) and [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) state.
- The demonstration marketplace MUST gain a plugin whose command serves a small page and a streamed answer on a loopback address.

## Design

The desktop engine runs the listeners on threads of their own with an HTTP/1.1 server library — `hyper` is in the build already — and hands each request to the plugin as a delivery, as an arriving chunk or a finished `fetch` is handed over. No plugin code runs while bytes move. A request body uses the splitter and the pause [0084](./0084-slow-a-stream-to-its-reader.md) gives `fetch` streams, with a smaller bound; an answer's body is pulled a chunk at a time by the host through a request to call `next`, its bytes copied within the isolate when it is given, and taken out in pieces no larger than the room left under the bound.

The runtime half lives beside `fetch` in `tx-plugin`. It keeps the plugin's `answer`, normalises what it returns, calls the iterator, and catches what an answer throws, so a failed request never becomes an uncaught exception.

### Decisions

- **One function answering requests, not an event stream of them.** A function's result is the answer and its rejection is the failure, so there is nothing to forget: a request always has exactly one answer.
- **An IP address and port, never a host name.** A name resolves to whatever the machine's resolver says at that moment, so approving `localhost:8080` would not say what was approved. For the same reason an address covers only itself, and `[::]` does not also accept IPv4.
- **`true` for any address.** It follows `fetch`: a plugin whose port the user chooses cannot declare it. Only `true` allows port 0, because a system-picked port is one no list could show.
- **A failed answer fails the request, a stopped run fails the plugin.** [Plugin System: Why a Failed Answer Is Not a Plugin Failure](../specs/plugin-system/index.md#why-a-failed-answer-is-not-a-plugin-failure) gives the reason. Three alternatives were rejected. Going on in the same isolate after a run was interrupted would leave other requests on state changed halfway. Starting a fresh isolate and running the command again would repeat its side effects. An isolate for each request would share no state between requests and pay a plugin's start-up for each. A failed plugin already stays failed (`crates/tx-plugin/tests/command.rs:391`), and starting a server again belongs to whoever started it.
- **`wait()` on the request, beside the iterator's `return`.** A generator that waits at an `await` cannot see `return` until it continues, so a plugin that waits for something before its next chunk needs a promise it can race. A `fetch` stream's iterator closes its connection the moment `return` is called (`crates/tx-plugin/src/fetch.ts:258`), so passing one on needs nothing more.
- **Headers go out before the first chunk is asked for.** A client that opens an event stream learns at once that it is open, however long the first event takes.
- **The host compresses when asked, with gzip only.** Compression in plugin code would count against the bound on one run and need a library in every marketplace. Browsers offer brotli only over secure connections and gzip on every one, and this protocol is plain. Compressing by content type without being asked was rejected: entity tags, digests and ranges the plugin computed for the plain body would then need rules of their own.
- **No server features beyond the protocol.** Routes, sessions, static files and sign-in are plugin code; the host adding them would be deciding what a server looks like.

### Non-Goals

- TLS, HTTP/2, HTTP/3 and WebSockets. A plugin that must be reached over TLS runs behind a proxy that ends it.
- Raw TCP or UDP sockets, and Unix sockets.
- Accepting requests on the web target.
- A service or daemon: a server runs until it is closed or its plugin or command ends, as [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests) states.
- Limiting who may connect, or how often.

## Tasks

- [ ] Desktop: `listen` in the manifest, approval and the grant; `tx.listen` with streamed bodies both ways, a leaving client, failures, bounds and every end of a listener; the web's share, which is small: validating the declaration, its approval text and the refusal, with their tests; the declarations and type fixtures; the demonstration plugin; the manual's capability, bounds, commands and stopping sections
- [ ] Desktop: `gzip`, with its declaration, its tests and the manual's account of it

## References

- Spec: [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests), [Plugin System: Isolation](../specs/plugin-system/index.md#isolation), [Architecture: State Ownership](../specs/architecture/index.md#state-ownership)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0074-give-plugins-a-stop-notice](./0074-give-plugins-a-stop-notice.md), [0084-slow-a-stream-to-its-reader](./0084-slow-a-stream-to-its-reader.md)
- [RFC 9110: HTTP Semantics](https://www.rfc-editor.org/rfc/rfc9110), [RFC 9112: HTTP/1.1](https://www.rfc-editor.org/rfc/rfc9112)
