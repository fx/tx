# 0077: Spawn Running Programs

## Summary

Add `tx.spawn`, which starts a declared program under the `exec` capability and resolves with a handle while it runs: `write` gives it more of its standard input, as text or bytes, `close` ends that input, `kill` ends the program, and `wait` resolves with its exit status and collected output once it has ended. A program ends with the plugin that started it. Implements the `tx.spawn` rules, the `SpawnRequest` and `Spawned` types, and the bound on input not yet written of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0053, 0076

## Motivation

- `tx.exec` takes all of a program's standard input at once and resolves only when the program has ended. A plugin that produces input over time — samples for an encoder, lines for a long-running filter, frames for a converter — has to hold everything until it is done, and cannot stop the program part-way.
- Feeding a program in pieces needs a program that keeps running between calls, and so needs a rule for when it ends. Without one, a plugin that is reloaded, fails or exits would leave its programs behind.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Writes MUST be tested reaching a program in order, as text and as bytes, including `0x00`, bytes that are not valid UTF-8, a character split across two writes, empty writes, writes not awaited and writes larger than a pipe holds. `wait` MUST be tested after `close`, before it, twice, with a non-zero status and in a given `cwd`. `kill` MUST be tested part-way through, with a later write rejecting and a second `kill` or `close` doing nothing. A write after `close`, after the program has ended, past the bound on input not yet written, after a write that found the program no longer reading while it still runs, after `wait()` has settled, and output past the bound on collected output MUST be tested rejecting, as MUST a program that cannot be found or started and every malformed request or write.
- `spawn` MUST be tested refused without the `exec` capability, for an undeclared program and on the web, and a program MUST be tested ending when its plugin is unloaded, fails, ends the command it was started in, is handed from a command to its screen, and is stopped by a quit, a stop handler feeding a program and awaiting it included.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `tx.spawn` MUST be refused exactly where `tx.exec` is — an undeclared or unapproved program, and the web — with the errors `tx.exec` gives, naming `tx.spawn` in place of `tx.exec`. It MUST add no manifest member and no approval wording.
- `tx.spawn` MUST accept `program`, `args` and `cwd` as `tx.exec` does, MUST reject `stdin` and `attach` with a `TypeError`, MUST resolve with a frozen handle once the program has started, and MUST reject when it could not be found or started.
- `write` MUST accept a string or a `Uint8Array` and reject anything else with a `TypeError`; MUST give the program text as UTF-8 and bytes unchanged, in order; MUST resolve once written to the program's standard input; and MUST reject after `close`, once the program no longer reads its standard input, and when the writes not yet fully written would pass the bound, each counting whole until it completes, leaving it running. Once a write finds the program no longer reading, every later write MUST reject too. An empty write writes nothing and MUST resolve unless input was already closed, the program was killed or has ended, an earlier write failed because it stopped reading, or the bound on input not yet written is reached.
- `close` MUST close standard input after what was written before it; `kill` MUST end the program's process group at once; both MUST do nothing when repeated or once the program has ended.
- `wait` MUST resolve once the program has ended, with its status (`null` when a signal ended it) and collected output as `tx.exec` resolves, MUST return the same promise on every call, and MUST reject when output passed the bound on collected output, which ends the program. The host MUST hold an ended program's output only until `wait()` has settled or the plugin ends.
- A program MUST end with its process group when its plugin fails, is reloaded or exits, or the command it was started in ends — when its returned value settles or it hands over to its screen — and for a plugin given the stop notice when the stop ends. A handle kept past that MUST still answer: `write()` rejects and `wait()` resolves as for a killed program unless the program had already ended.
- `plugins/api/tx.d.ts`, [Plugin System](../specs/plugin-system/) and `docs/manual/plugins.md` MUST declare `tx.spawn`, `SpawnRequest` and `Spawned`.

## Design

### Approach

The request and the program's refusals are those of `exec`: the gate checks the target, the grant and the program for both members, under each member's name. A spawned program runs in its own process group with its three standard streams piped. On the desktop each program has a writer thread that owns its standard input and takes writes in the order they were asked, two threads that collect its output exactly as `exec` collects it, and a supervisor that waits for the program to exit, ends the rest of its process group, joins the collectors and reaps the program. The plugin's thread never blocks on a pipe.

The handle is keyed by the id of the `spawn` request. `write` and `wait` are requests the host answers when the data is written and when the program has ended; `close` and `kill` are notices that need no answer. Once `wait` has settled the runtime tells the host to release the program, and answers later writes itself; a write that fails marks the program's input as no longer read. Bytes cross beside the request, as for a `fetch` body and `exec` input.

The host keeps the plugin's running programs with the rest of its requests. Whatever ends those — the plugin failing, being reloaded or unloaded, the command ending, or a stop ending — kills every program not yet reaped, by process group, and keeps its record, so a handle that outlives a command handed to its screen can still be awaited. A program is killed only until it has been reaped, so a process id the system has reused is never signalled.

### Decisions

- **Under `exec`, not a capability of its own.** Approving `exec` of a program already approves whatever the program can do; feeding it in pieces adds no reach, so a new manifest member or approval line would ask the user the same question twice.
- **Output only through `wait`.** Collected output keeps `exec`'s bound and decoding, and a plugin reads it once the program has ended. Streaming output while the program runs is a separate change.
- **A bound on input not yet written.** Writes are queued for the writer, so a plugin that writes faster than the program reads would otherwise hold any amount in the host. A write counts from when it is asked until it is fully written, whole, and as at least one byte so that empty writes are bounded too; past 4 MiB a write rejects and the program keeps running. Awaiting each write paces the plugin to the program.
- **Ended with the plugin.** A command ends when its returned value settles, and its programs are killed then; a command that needs a program's output awaits `wait()` first. A stop handler may still feed a program and await it, since programs end when the stop ends, as a pending sleep or an open stream does.

### Non-Goals

- Output streamed to the plugin while the program runs.
- `attach` for a spawned program.
- `spawn` on the web, which stays refused as `exec` is.
- A terminal for the program, or control over its environment.
- Ending programs when `tx` itself is killed or crashes.
- Any change to `tx.exec` or `tx.fetch`.
- A bound on the number of programs one plugin runs.

## Tasks

- [x] Add `tx.spawn` with `write`, `close`, `kill` and `wait`, refused as `exec` is, with programs ended when their plugin or command ends; tests for writes in pieces, `wait`, `kill`, every rejection, the refusals on the desktop and the web, and programs ended on unload, failure, command end and quit
- [x] Declare `tx.spawn`, `SpawnRequest` and `Spawned` in `plugins/api/tx.d.ts`, the Plugin System spec and `docs/manual/plugins.md`

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0076-pass-bytes-to-exec-stdin](./0076-pass-bytes-to-exec-stdin.md), [0065-stream-fetch-responses](./0065-stream-fetch-responses.md)
