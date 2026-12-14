# 0066: Let Plugins Sleep

## Summary

Add `tx.sleep(ms)`: a promise that resolves no sooner than `ms` milliseconds later, and no sooner than a shortest sleep of 16 milliseconds, so a loop of sleeps cannot become a busy loop. It needs no capability, is delivered as any other asynchronous result — a resolved sleep on a shown screen is followed by a new description — does not count against the bound on a synchronous run, and ends with its plugin. Implements [Plugin System: Waiting](../specs/plugin-system/index.md#waiting) and the shortest sleep in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0048, 0050

## Motivation

- A plugin cannot wait. It cannot poll a service every few seconds, retry after a pause, debounce what the user types, give up on a request that takes too long, or show a clock, because the isolate has no timer and `tx` offered none.
- [Plugin System](../specs/plugin-system/) left open whether plugins should have timers and with what budget. The decision is one member of `tx` with a floor, under the delivery every other result already uses.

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

[Plugin System: Waiting](../specs/plugin-system/index.md#waiting), the `sleep` member of [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), the exception for waiting in [Plugin System: Isolation](../specs/plugin-system/index.md#isolation), and the shortest sleep in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Pending sleeps MUST be kept by the host in one queue per plugin, ordered by deadline and then by the order they were made, and resolved through the same completions every other asynchronous result uses, so a resolved sleep reaches the screen as any result does. The host MUST NOT start a thread, or keep a timer of its own, per sleep.
- The queue MUST take its time from a clock tests can set, so the floor, ordering and resolution are tested without waiting on real time. Where the desktop engine has no such clock yet, this change adds one.
- The queue MUST be dropped when the plugin fails, is reloaded or exits, and when the command it belongs to ends, so nothing pending resolves afterwards.
- On the web, the timer globals stay removed from plugin code by the worker's lockdown; the host side of the web engine keeps the queue and wakes for its earliest deadline.
- `tx.sleep` is not a capability. In place of refusal tests it MUST be tested working for a plugin that declares nothing, in a screen and in a provider on both targets, and in a command on the desktop, the only target with commands; and the existing probe for ambient timer globals MUST still find none on both targets.
- `plugins/api/tx.d.ts` MUST gain `sleep`, in the same pull request as the host.
- The demonstration marketplace MUST use `tx.sleep` on a screen that changes on its own — a clock or a countdown — with a key that starts and stops it.
- `docs/manual/plugins.md` MUST describe `tx.sleep` and its floor, and MUST drop every statement that a plugin has no timer, replacing it with one that the timer globals are absent and `tx.sleep` is how to wait.

## Design

### Approach

The runtime adds `tx.sleep`, which checks that `ms` is a finite number and sends a sleep request carrying it. The host computes the deadline from its clock and the floor, and inserts it into the plugin's queue. Whenever the host waits for work, it also waits for the queue's earliest deadline; a deadline that has passed completes its request as any capability completes one, and the session then asks for a description as after any result. Ending the plugin drops its queue.

### Decisions

- **Decision**: One member, `tx.sleep(ms): Promise<void>`, rather than `setTimeout`, `setInterval` or a cancellable timer.
  - **Why**: It is the whole of what waiting needs in an async function, behaves the same on every engine and target, and its result arrives through the delivery every other result uses. A loop with `tx.sleep` is an interval; racing a sleep against a request is a timeout.
  - **Alternatives considered**: Restoring the engines' timer globals, which differ between the desktop engine and the browser worker and would bypass the host's delivery; a timer handle with `cancel`, which no planned use needs.
- **Decision**: The shortest sleep is 16 milliseconds.
  - **Why**: About one frame at 60 Hz, so a loop of sleeps wakes a plugin, and asks for a description, no more often than a display draws, while a plugin that animates by itself can still keep up with one.
  - **Alternatives considered**: No floor, which lets `await tx.sleep(0)` in a loop run a plugin without pause; 100 milliseconds, which makes a plugin's own animation visibly stutter.
- **Decision**: Sleeping needs no capability.
  - **Why**: A promise that resolves later reaches nothing outside the plugin, so there is nothing for the user to approve, as [Plugin System: Why Waiting Needs No Capability](../specs/plugin-system/index.md#why-waiting-needs-no-capability) records.
  - **Alternatives considered**: A `timers` capability, which would add a declaration and an approval line that tell the user nothing.
- **Decision**: An `ms` that is not a finite number rejects; one below the floor sleeps the floor.
  - **Why**: `NaN` or `Infinity` is a mistake worth reporting, while `0` and small values are the ordinary way to yield, and clamping them is what makes the floor work.
  - **Alternatives considered**: Rejecting values below the floor, which turns a common idiom into an error.

### Verification Gates

- The host side of the web engine is expected to be able to wake at a deadline while it waits on its worker. The implementer MUST confirm in the browser test harness, under WebGPU and under WebGL 2, that a sleep resolves no sooner than asked, that a loop of zero sleeps turns no faster than the floor allows, and that a reload drops a pending sleep, before relying on it.

### Non-Goals

- Timer globals in plugin code, intervals, and cancelling a sleep.
- Running a plugin that nothing has asked for: a sleep keeps a running plugin's promise pending, and loads nothing.
- Animating a description without running the plugin, which [0067](./0067-draw-a-spinner.md) adds for a spinner.

## Tasks

- [x] Sleeping on both targets
  - [x] The per-plugin queue with a settable clock in `tx-plugin`: the floor, `ms` that is not finite, ordering by deadline and then by call, dropping on failure, reload and exit, and on the desktop at the end of a command; unit tests for each with the clock set
  - [x] The sleep request in the desktop engine and the web worker, and waking for the earliest deadline in both hosts
  - [x] `tx.sleep` in the plugin runtime
  - [x] Tests that a sleep does not count against the bound on one synchronous run, and that the code after it does
  - [x] Tests that a plugin declaring nothing can sleep in a screen and a provider on both targets and in a command on the desktop, and that the probe for ambient timer globals still finds none on both targets
- [x] The screen
  - [x] A `tx-ui` session test that a resolved sleep is followed by a description while the screen is shown, and by none while it is not
  - [x] Browser scenarios under WebGPU and WebGL 2: a screen that ticks, the floor, a reload dropping a pending sleep, and every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `sleep`
  - [x] A demonstration screen that changes on its own with `tx.sleep`, with a key that starts and stops it
  - [x] Describe `tx.sleep` in `docs/manual/plugins.md`, and replace its statements that a plugin has no timer
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## Shared Sections

This change and [0065](./0065-stream-fetch-responses.md) each change the `tx` object in [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), add rows to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) — as [0064](./0064-move-plugin-storage-out-of-the-document.md) also does — and change the plugin API declarations and the manual. 0065 depends on this change, which lands first, because 0065's tests and manual use `tx.sleep`; 0064 depends on neither. [0068](./0068-paste-into-screens.md) also adds a row to Initial Limits and changes the plugin API declarations and the manual, and depends on none of these, nor they on it. Whichever of the others lands later merges its rows and members beside the earlier's.

## References

- Spec: [Plugin System](../specs/plugin-system/), [UI: Screens](../specs/ui/index.md#screens)
- Related changes: [0048-run-plugins-in-an-isolate](./0048-run-plugins-in-an-isolate.md), [0050-add-the-web-target](./0050-add-the-web-target.md)
