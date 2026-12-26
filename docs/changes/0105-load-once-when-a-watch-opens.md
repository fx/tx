# 0105: Load Once When a Watch Opens

## Summary

Give `useLive` the option `watchFirst`, with which the first load waits until the watch has opened or failed, for at most 2 seconds. A page that opens or is shown again then loads once and misses no change, if the watch opens at its first try within that time. If not, it loads when the try fails or the time is over, and again when a watch opens later. Implements the amended [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0099, 0103

## Motivation

- With a `watch`, `useLive` runs `load` twice when a component appears and when a hidden page is shown again: once at the start, and once when the watch has opened, for what changed in between.
- A `load` that makes several requests makes all of them twice.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, run in a browser against `tx web` as those of [0099](./0099-keep-open-pages-current.md) are. Coverage does not count TypeScript, so this list names what MUST be tested.
- The wait: mounting, then a watch that opens; the page hidden and shown again; an item after each; a watch that rejects and one that throws, a second failure and a later opening; the moment before and at the 2 seconds, then a late opening and a late failure; `reload` during the wait, then an opening and a failure; `reload` from a layout effect, when mounted and when `deps` change.
- The end of the wait with no timer left and no load: the page hidden, an Activity hidden, the component gone, other `deps`; a component mounted while the page is hidden; a load that removes its component when the watch fails; a closed watch that hides and shows the page.
- A Suspense that hides the component while the watch opens, fails or stays silent; `watchFirst` without a `watch`; `events` with status 429 and with 200.
- `watch` cleared or replaced on the same source while an Activity hides the component, with and without `watchFirst`: the watch it began with is opened again.
- The existing tests of `useLive` MUST pass with what they assert unchanged.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `useLive` with `watchFirst` MUST behave as [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere) states.
- A face that does not set `watchFirst` MUST load as often and at the same moments as before.

## Design

The wait is one timer beside the state `useLive` keeps for its `deps`. It is set before `watch` is called, and whatever asks for a load clears it: the watch that opens, `reload`, or the timer itself. A watch that fails asks for a load only while the timer is set. Hiding, unmounting and other `deps` clear it without a load.

### Decisions

- **An option, not the default.** Waiting delays the first content by the time the stream takes to open, and faces written before keep their moments of loading.
- **The wait is bounded.** A server that sends no headers before its first event looks silent though it is healthy, and an empty page is worse than a second load. Rejected: waiting for as long as the watch takes.
- **The bound is 2 seconds, fixed.** A stream usually opens well within that, and it is short enough to look at an empty page. Rejected: a configurable bound, which each face would have to choose with nothing to go by.
- **A load follows an opening that comes after the wait.** What changed between the load at 2 seconds, or at a failure, and the opening would be missed otherwise.
- **The wait does not begin while the page is hidden.** A component mounted there begins it when the page is shown, since no watch is open before and a load made earlier would be repeated.
- **The first load goes, not the second.** Rejected: dropping the load that follows the opening, which would miss what changed while the stream was opening.

### Non-Goals

- Sharing a stream between components or tabs.
- Changing the example `notes`, whose `load` makes one request.

## Tasks

- [x] `watchFirst` in `useLive` with its declaration; its browser tests; the spec, and the manual's account of it with the example that makes two requests

## Open Questions

None.

## References

- Spec: [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere)
- Related changes: [0099-keep-open-pages-current](./0099-keep-open-pages-current.md), [0103-say-why-live-updates-are-off](./0103-say-why-live-updates-are-off.md)
