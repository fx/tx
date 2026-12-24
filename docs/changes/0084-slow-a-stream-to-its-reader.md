# 0084: Slow a Stream to Its Reader

## Summary

Stop reading a stream while a plugin has a full bound of a streamed body waiting, and read on once it has taken some, instead of failing the stream. A body of any size can then be read by a plugin slower than its server. Implements the holding rule in [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0065

## Motivation

- A stream fails today once 4 MiB have arrived that the plugin has not taken. A server that sends faster than the plugin reads always gets there: over a fast connection a 64 MiB body fails every time, while the same body from a slow server arrives whole.
- Nothing the plugin does wrong causes this. A plugin that writes each chunk to a program, or hands it to anything slower than the network, cannot read a large body at all.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and the web MUST be tested on both, the web's in the worker harness (`crates/tx-plugin/tests/worker.rs`) and the browser harness (`crates/tx-browser/src/scenarios.rs`).
- A body of 64 MiB from a server that sends as fast as the connection takes it MUST be tested on both targets, read whole and byte for byte by a plugin that takes nothing at first, with the bytes the host holds never passing the bound by more than one read. On the desktop the server MUST be seen held back; on the web the host MUST be seen asking the browser's reader for nothing while at the bound.
- `close()`, leaving the loop, a reload, a plugin failure and a command ending MUST each be tested dropping the connection while reading is paused.
- A server that drops the connection while reading is paused MUST be tested: once the host reads again and finds the failure, no held chunk is delivered and the pending or next step rejects.
- The tests that expect a stream to fail past the bound MUST be replaced by these.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- Reading from the connection MUST pause and resume as [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses) states, on both targets. The bound stays 4 MiB, in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).
- No message MAY remain that says a stream held too much.
- This change replaces the part of [0065](./0065-stream-fetch-responses.md) that ends a stream whose held bytes pass the bound: that case in its functional requirement on closing, the sentence of its design that fails the stream past the bound, its decision that past 4 MiB the stream fails, and the tests of the held-bytes bound its tasks name. The rest of 0065 stands.

## Design

The runtime already tells the host how many bytes the plugin took, at each step of the iteration (`crates/tx-plugin/src/fetch.ts:161`), and both engines already count what is held. What changes is what they do with the count: the reading loop awaits "below the bound" before it asks for more, in place of the check that ends the stream (`crates/tx-plugin/src/perform.rs:360` on the desktop, `crates/tx-plugin/src/browser.rs:319` on the web). That wait is raced against the close exactly as a read is, so a paused stream closes as promptly as a waiting one.

On the desktop, once the host reads nothing, the operating system's buffers fill and the protocol's own flow control holds the server back; the host needs no signal of its own to the server. On the web the host stops asking the response's reader. What the browser then buffers, and when it slows the server, is the browser's, so there the bound is on what `tx` holds.

### Decisions

- **Slow the sender rather than raise the bound.** A larger bound moves the failure to a larger body and costs every plugin memory; no bound fits a body of unknown size.
- **The host pauses, not the plugin.** A `pause` and `resume` on the stream would ask every plugin to watch a count it cannot see. Taking the next chunk already says everything the host needs.
- **Failing is not kept as a safeguard.** What is held stays bounded, so a plugin that never reads costs the host 4 MiB, the last read and one connection, which end with the plugin.

### Non-Goals

- Streaming a request's body.
- Letting a plugin choose the bound.
- Any change to pacing by drawing, under [UI: Screens](../specs/ui/index.md#screens).

## Tasks

- [x] Desktop: pause and resume reading in the engine, remove the failure and its message, tests against a local server; the row in the manual's bounds and its account of streamed responses
- [x] Web: the same in the page's reader, with worker and browser tests. Until this lands the web keeps failing past the bound, and the manual says so

## References

- Spec: [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- Related changes: [0065-stream-fetch-responses](./0065-stream-fetch-responses.md)
