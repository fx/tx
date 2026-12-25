# 0102: Bound a Run by What It Computes

## Summary

On the desktop, count the processor time one synchronous run of a plugin uses instead of the time that passes, so that a machine short of CPU no longer ends a healthy plugin while an endless loop is still stopped. The web keeps counting elapsed time. Implements the amended [Plugin System: Isolation](../specs/plugin-system/index.md#isolation).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0048

## Motivation

- The bound of 1 second on one synchronous run compares moments in time, so it also counts the time in which the run waits for a processor, for the disk, or for whoever reads a command's output.
- A command that sleeps 20 milliseconds and then computes for about 6, over and over, was stopped in 4 of 4 runs on one core at low priority beside four busy loops. Alone, its longest run took 14 milliseconds.
- The diagnostic then says that the plugin ran too long, and its author has nothing to fix.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine. The web's behavior does not change, and its tests of the bound stay as they are.
- A run that waits for longer than the bound inside a call to the host and then computes for less than it MUST be tested to go on, with enough work after the wait that the engine is certain to check the bound.
- The same wait followed by an endless loop MUST be tested to end the plugin on the time bound, and an endless loop MUST be tested to have used at least the bound of processor time when it is stopped, and not many times it. No test may depend on how busy the machine is.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The bound on one synchronous run MUST count what [Plugin System: Isolation](../specs/plugin-system/index.md#isolation) states on each target.
- The bound's value, its message, and how a stop ends a run MUST stay as they are.

## Design

The engine asks the host during a run whether to go on: it does so on the thread that runs the code, once every 10,000 loop steps or calls. An isolate never leaves its thread within a run. When a run is armed the host therefore reads that thread's processor time and adds the bound, and each time the engine asks it compares the thread's processor time with that sum. A stop is still asked about first, and still counts elapsed time.

This is one pull request: the web's behavior and code do not change.

### Effects

- A run that waits inside a call to the host, such as a storage write to a slow disk or output to a slow reader, no longer uses up its bound by waiting. The processor time the host uses on the plugin's thread still counts.
- On a busy machine an endless loop takes longer to be stopped, by as much as the machine is short of CPU. The same holds for a loop that never ends and mostly waits in calls to the host. F8, F10 and a signal still end either by elapsed time, except that a run waiting inside a call to the host can end only after that call returns, as before.

### Decisions

[Plugin System: Why a Run Is Bounded by What It Computes](../specs/plugin-system/index.md#why-a-run-is-bounded-by-what-it-computes) gives the reasons, and the options not chosen: a larger elapsed bound, an elapsed bound beside the new one, restarting the plugin or letting an overlong run pass, and on the web counting only the time in which the page ran.

### Non-Goals

- What the web counts, and any change to its code.
- The bound's value of 1 second, the 2 seconds of a stop, and every other limit.

## Tasks

- [x] Count processor time on the desktop
  - [x] Compare the thread's processor time with the bound, with a test for each case above
  - [x] Amend the Plugin System spec, and say in `docs/manual/plugins.md` what the bound counts on each target

## Open Questions

None.

## References

- Spec: [Plugin System: Isolation](../specs/plugin-system/index.md#isolation), [Plugin System: Stopping](../specs/plugin-system/index.md#stopping), [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- Related changes: [0048-run-plugins-in-an-isolate](./0048-run-plugins-in-an-isolate.md), [0050-add-the-web-target](./0050-add-the-web-target.md), [0074-give-plugins-a-stop-notice](./0074-give-plugins-a-stop-notice.md)
