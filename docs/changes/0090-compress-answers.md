# 0090: Compress Answers

## Summary

Add `gzip` to the answer a plugin gives an HTTP request: the host compresses the body for a client that accepts it. Implements the compression rules of [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0085

## Motivation

- Text and code shrink to a fraction of their size, which matters to a page opened over a slow network.
- Compressing in plugin code counts against the bound on one run and needs a library in every marketplace.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. `tx.listen` exists only on the desktop, and so do these.
- Compression MUST be tested asked for and not, with a client that accepts gzip and one that does not, with a `content-encoding` already named, for `HEAD`, 204, 205 and 304, for the headers it changes and the ones it leaves, with a chunk far over the unsent bound that does not compress and a client that stops reading, the bound held, and for a streamed chunk the client decodes before the next is made.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `gzip` MUST behave as [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests) states.

## Design

The host compresses on the listener's own threads. It takes a chunk a piece at a time and takes the next piece only while the bound on unsent bytes, which counts what compressing produced, leaves room for what it may become; the rest stays in the plugin's memory. It flushes the compressor after each piece, and so at the end of each chunk, which leaves nothing taken and uncounted inside it.

### Decisions

- **The plugin asks.** Compressing by content type without being asked was rejected: validators, digests and ranges the plugin computed for the plain body would then need rules of their own.
- **gzip only.** Browsers offer brotli only over secure connections and gzip on every one, and a listener has no TLS.

### Non-Goals

- Other encodings, compression levels, and decompressing a request's body.

## Tasks

- [x] Desktop: `gzip`, with its declaration, its tests and the manual's account of it

## Open Questions

None.

## References

- Spec: [Plugin System: Accepting Requests](../specs/plugin-system/index.md#accepting-requests)
- Related change: [0085-let-plugins-accept-http-requests](./0085-let-plugins-accept-http-requests.md)
