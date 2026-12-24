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
- The manifest and approval MUST be tested for each allowed and refused form of `listen`, the text of a loopback address, of any other address and of `true`, a widened list, and a provider's `listen` counting toward what it reaches.
- `tx.listen` MUST be tested refused when undeclared, unapproved, outside the list or while the plugin is being stopped, and rejecting for an address in use, one listener too many and a malformed request.
- The protocol MUST be tested over real sockets: several requests on one connection and on several at once, each head the host answers itself, bodies both ways that arrive in pieces, a slow client and a slow plugin, an array of more than half the plugin's memory, answers without a body, and each bound.
- Each way the iteration of a request's body ends, with a client that reads nothing until its upload is done among them, and `return` called before the first `next`, each way a connection ends before the answer is whole, with `wait()` and the iterator's `return` observed, and each way a listener ends, one still being opened included, MUST be tested.
- Failures MUST be tested: each that fails one request while another goes on, before and after the headers, with the line written and what it leaves out; and each that fails the plugin, with a command exiting 1 and a provider starting again on the next call.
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

The desktop engine runs the listeners on threads of their own with an HTTP/1.1 server library — `hyper` is in the build already — and hands each request to the plugin as a delivery, as an arriving chunk or a finished `fetch` is handed over. No plugin code runs while bytes move. A request body uses the splitter and the pause [0084](./0084-slow-a-stream-to-its-reader.md) gives `fetch` streams, with a smaller bound; an answer's body is pulled a chunk at a time by the host through a request to call `next`, and its bytes are taken out of the plugin's array as the bound leaves room.

The runtime half lives beside `fetch` in `tx-plugin`. It keeps the plugin's `answer`, normalises what it returns, calls the iterator, and catches what an answer throws, so a failed request never becomes an uncaught exception.

### Decisions

- **One function answering requests, not an event stream of them.** A function's result is the answer and its rejection is the failure, so there is nothing to forget: a request always has exactly one answer.
- **An IP address and port, never a host name.** A name resolves to whatever the machine's resolver says at that moment, so approving `localhost:8080` would not say what was approved. For the same reason an address covers only itself, and `[::]` does not also accept IPv4.
- **`true` for any address.** It follows `fetch`: a plugin whose port the user chooses cannot declare it. Only `true` allows port 0, because a system-picked port is one no list could show.
- **A failed answer fails the request, a stopped run fails the plugin.** [Plugin System: Why a Failed Answer Is Not a Plugin Failure](../specs/plugin-system/index.md#why-a-failed-answer-is-not-a-plugin-failure) gives the reason. Three alternatives were rejected. Going on in the same isolate after a run was interrupted would leave other requests on state changed halfway. Starting a fresh isolate and running the command again would repeat its side effects. An isolate for each request would share no state between requests and pay a plugin's start-up for each. A failed command already stays failed (`crates/tx-plugin/tests/command.rs:391`) and is started again by whoever started it; a failed provider starts again on the next call, as [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities) states.
- **`wait()` on the request, beside the iterator's `return`.** A generator that waits at an `await` cannot see `return` until it continues, so a plugin that waits for something before its next chunk needs a promise it can race. A `fetch` stream's iterator closes its connection the moment `return` is called (`crates/tx-plugin/src/fetch.ts:258`), so passing one on needs nothing more.
- **Headers go out before the first chunk is asked for.** A client that opens an event stream learns at once that it is open, however long the first event takes.
- **No server features beyond the protocol.** Routes, sessions, static files and sign-in are plugin code; the host adding them would be deciding what a server looks like.

### Non-Goals

- TLS, HTTP/2, HTTP/3 and WebSockets. A plugin that must be reached over TLS runs behind a proxy that ends it.
- Compressing answers, and raw TCP, UDP and Unix sockets.
- Accepting requests on the web target.
- A service or daemon: a server runs until it is closed or its plugin or command ends, as [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests) states.
- Limiting who may connect, or how often.

## Tasks

- [ ] Desktop: `listen` in the manifest, approval and the grant; `tx.listen` with streamed bodies both ways, a leaving client, failures, bounds and every end of a listener; the web's share, which is small: validating the declaration, its approval text and the refusal, with their tests; the declarations and type fixtures; the demonstration plugin; the manual's capability, bounds, commands and stopping sections

## Open Questions

Details this change does not settle. Each is decided in the implementing pull request, with its test, and written into the spec before the declaration lands there:

- What a header value that is not valid UTF-8 becomes on arrival, following what `tx.fetch` does.
- Which headers an answer to `HEAD` leaves out because only the body would tell them.

## References

- Spec: [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests), [Plugin System: Isolation](../specs/plugin-system/index.md#isolation), [Architecture: State Ownership](../specs/architecture/index.md#state-ownership)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0074-give-plugins-a-stop-notice](./0074-give-plugins-a-stop-notice.md), [0084-slow-a-stream-to-its-reader](./0084-slow-a-stream-to-its-reader.md)
- [RFC 9110: HTTP Semantics](https://www.rfc-editor.org/rfc/rfc9110), [RFC 9112: HTTP/1.1](https://www.rfc-editor.org/rfc/rfc9112)
