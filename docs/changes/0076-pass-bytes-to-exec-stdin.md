# 0076: Pass Bytes to Exec Stdin

## Summary

Let `tx.exec` take `stdin` as a `Uint8Array` as well as text, and give the program its standard input exactly as given: text as UTF-8, as today, and bytes unchanged. Implements the `exec` bullet and the `ExecRequest` type of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0053

## Motivation

- `stdin` is text only, written to the program as UTF-8. A plugin that feeds a program binary input — an image to a converter, an archive to an unpacker, a raw sample stream to an encoder — cannot express bytes that are not valid UTF-8, such as `0xFF`, so they never reach the program as sent.
- `tx.fetch` already accepts a request body as text or a `Uint8Array`. The same choice for `exec` input keeps the two capabilities alike.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Bytes given as `stdin` MUST be tested reaching a program unchanged, including `0x00` and bytes that are not valid UTF-8, and text `stdin` MUST be tested behaving as before; a request with bytes MUST still be refused for an undeclared program, together with `attach`, and on the web.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `tx.exec` MUST accept `stdin` as a string or a `Uint8Array`, and MUST reject any other value with a `TypeError` naming both.
- Bytes MUST reach the program's standard input unchanged, and text MUST reach it as UTF-8, as before.
- Every refusal of `exec` MUST hold for bytes as for text: an undeclared or unapproved program, `attach` together with `stdin`, and the web.
- `plugins/api/tx.d.ts`, [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and `docs/manual/plugins.md` MUST declare `stdin?: string | Uint8Array` and say how each is given to the program.

## Design

Bytes cross from the isolate to the host beside the request, as a `fetch` body does, rather than inside its JSON. The host reads `stdin` from the JSON when it is text and from the bytes otherwise, and writes it to the program's standard input as it is.

### Non-Goals

- A running process the plugin writes to, closes or stops while it runs.
- `stdout` and `stderr` as bytes; they stay decoded as UTF-8.
- `exec` on the web, which stays refused.
- A bound on the size of `stdin` beyond what holds today.
- Any change to `tx.fetch`.

## Tasks

- [x] Accept a `Uint8Array` as `stdin` in `tx.exec`, carry it to the host beside the request, and write it to the program unchanged; tests for bytes with `0x00` and invalid UTF-8, empty and large input, text unchanged, the validation message, and the refusals on the desktop and the web
- [x] Declare `stdin?: string | Uint8Array` in `plugins/api/tx.d.ts`, the Plugin System spec and `docs/manual/plugins.md`

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0065-stream-fetch-responses](./0065-stream-fetch-responses.md)
