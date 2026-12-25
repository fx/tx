# 0093: Bound the Chunks a Stream Holds

## Summary

Stop reading a streamed response while 256 of its chunks wait for the plugin, as the host already does at 4 MiB, and read on once the plugin has taken some. A server that sends tiny chunks is then slowed as any other is. Implements the holding rule in [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0084, 0085

## Motivation

- Only the bytes of a stream are bounded while they wait, and each chunk costs far more than a byte. On the desktop a server that sends one-byte chunks is never slowed: a million of them, under 1 MiB of body, take over 1 GiB of memory, about 1.25 KiB each, and with the default 64 MiB of plugin memory the plugin fails on its memory bound.
- On the web the browser merges tiny chunks that arrive quickly, but reads those that arrive apart one by one: over 60,000 are held with no pause.
- The body of a request to a listener is already bounded both ways, by its bytes and by its chunks.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, on both targets: the desktop's against a local server (`crates/tx-plugin/tests/stream.rs`), the web's in the browser harness (`crates/tx-browser/src/scenarios.rs`).
- On each target a body of more than 256 one-byte chunks MUST be tested with a plugin that takes nothing at first: the host is seen to stop at exactly 256 chunks, and the plugin then reads the whole body, each byte in its place.
- The browser test MUST send each byte only once the one before has been read, so that the browser cannot merge two.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses) owns when reading pauses and resumes, and [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) the bounds. This change adds the bound on chunks to both targets; the bound on bytes stays as [0084](./0084-slow-a-stream-to-its-reader.md) set it.

## Design

The reading loop on each target already waits until what is held is below a bound before it reads again, and the runtime already tells the host of each chunk the plugin takes. On the desktop that wait also checks a count of chunks, which so far only the body of a request to a listener adds to; a streamed response now adds to it too. On the web the same count is added to the wait.

A chunk is counted before it is delivered, so that a plugin that takes it at once cannot be counted first.

### Decisions

- **The same 256 as a request's body.** One number serves both, and the memory it stands for is small: at about 1.25 KiB a chunk, a full count costs well under 1 MiB beyond the bytes themselves.
- **Count chunks rather than charge each one a minimum size.** A charge would make the bound on bytes mean something other than the bytes held, and would need a figure for what a chunk costs in each engine.
- **Do not merge small chunks.** Merging would need chunks already on their way to the plugin to change, and a plugin that shows text as it arrives wants each one at once.

### Non-Goals

- Merging small chunks.
- Any change to how the body of a request to a listener is held, or to any other bound.
- Any change to the plugin API.

## Tasks

- [x] Count the chunks held for a streamed response and pause reading at 256, on the desktop and on the web, with a test on each; the bound in the manual

## References

- Spec: [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- Related changes: [0084-slow-a-stream-to-its-reader](./0084-slow-a-stream-to-its-reader.md), [0085-let-plugins-accept-http-requests](./0085-let-plugins-accept-http-requests.md)
