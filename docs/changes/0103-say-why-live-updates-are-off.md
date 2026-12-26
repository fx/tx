# 0103: Say Why Live Updates Are Off

## Summary

Give a face the reason why the watch of `useLive` is off while its loads still succeed, and give it `events`, which turns an event stream into whole events and leaves out those that do not matter. Implements the amended [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0099

## Motivation

- When `watch` fails, or its stream breaks, `useLive` drops the reason. A service that refuses the stream, with status 429 for instance, and still answers `load` leaves a page that looks current and is not, and the face cannot say so.
- `useLive` takes every piece of the body as "load again". An event stream also carries comments that keep the connection open, and events that do not matter to the face, and each of them loads everything again. A face cannot tell them apart by a piece, since one event may come in several pieces and one piece may hold several events.
- Each call of `useLive` with a `watch` opens a stream of its own, and a browser opens at most six connections to one plain-HTTP server.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, run in a browser against `tx web` as those of [0099](./0099-keep-open-pages-current.md) are. Coverage does not count TypeScript, so this list names what MUST be tested.
- `watchError`: a watch that rejects, rejects with nothing, throws, breaks and ends, while `load` still succeeds; the reason kept through each try, while the page is hidden and while an Activity hides the component, replaced by a later one, and gone once a watch opens; an open watch that `useLive` closes because the page or an Activity hides the component, the component goes or `deps` change, which gives no reason and no further try of it; other `deps`, from the first render on, with an earlier watch that fails or opens late; a reason, and its end, that come while a Suspense hides the component; a failed load and a failed watch together; no render for a watch that opens when none had failed.
- `events`: each line end, also when it is cut in two; the mark at the start; several `data` lines, and empty ones; a field with no colon and an unknown one; the type, and its default; an unfinished event; a stream cut at every place and into single characters; an event given before the next piece arrives; `wanted` that chooses and that throws; status 429, and a later try that opens; a stream closed, or left by its reader, between two events of one piece, while it is silent, before anything is read, and after its end, each with the clean-up of a `body` that wraps another if its reading has begun; a stream whose `close` throws, while a read waits and with status 429; and a silent stream when the page is hidden, the component goes or `deps` change.
- The existing tests of `useLive` MUST pass with what they assert unchanged.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `useLive` and `events` MUST behave as [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere) states.
- A face that uses `useLive` as before MUST load as often and at the same moments as before.

## Design

The state `useLive` keeps for its `deps` gains the reason beside the value and the error. A result of a load that arrives while the component is hidden by a Suspense is dropped and loaded again later. A reason cannot be asked for again, so it is kept at once and shown when the component is.

`events` reads the text of the pieces, which never splits a character, and holds only the unfinished line and event between two of them. It does no more than the hook needs: the last event's `id` and the server's `retry` have no use here, since each new stream is followed by a load of everything and `useLive` has waits of its own.

A face that ignores `watchError` is rendered at most once more each time a watch fails, and at most once more when one opens after that.

### Decisions

- **`useLive` takes an end as a failure.** Until the next watch opens, nothing arrives and the page may be behind. While the page is shown, `useLive` calls `watch` again after 1 to 30 seconds, but that one may take long to open, or fail too. The `EventSource` of a browser fires `error` for an end too. Rejected: taking an end as ordinary, which would hide a service that keeps ending its stream.
- **A separate `watchError`.** `load` may still succeed while the watch is off, so the value is worth showing, and faces that show `error` stay as they are. Rejected: putting the reason in `error`, where the next successful load would clear it although the watch is still off.
- **A function that gives whole events.** Rejected: an option of `useLive` that is asked about each item, since it would see raw pieces and every face would join split events itself; and parsing inside the hook, since a watch may be any stream.
- **`events` takes any status but 200 as a failure.** It closes the stream and throws, and `EventSource` does not accept such an answer either. `useLive` knows nothing of a status, and takes whatever `watch` gives as a watch that has opened. So a face that gives a response without `events` looks at its status in `watch`, as the manual shows.
- **One stream for several components is the face's to arrange.** It calls `useLive` once and passes the result down in a context, which needs nothing new. Rejected: sharing a stream inside the hook, which needs a key that says which watches are the same, tries shared by all of them, and a filter for each component.

### Non-Goals

- Sharing a stream inside the hook, or between tabs.
- Resuming a stream where it broke, with `id`, `Last-Event-ID` and `retry`.
- Changing the example `notes`, which looks for the failure of its watch itself.

## Tasks

- [x] Reasons, one pull request: `watchError` in `useLive` with its declaration; its browser tests; the spec, and the manual's account of it and of what the end of a stream means
- [x] Events, one pull request: `events` in `tx:web` with its declarations; its browser tests; the spec, and the manual's account of it, with an example of one stream shared by several components

## Open Questions

None.

## References

- Spec: [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere), [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses)
- Related changes: [0098-relay-requests-of-web-faces](./0098-relay-requests-of-web-faces.md), [0099-keep-open-pages-current](./0099-keep-open-pages-current.md)
- [Server-sent events](https://html.spec.whatwg.org/multipage/server-sent-events.html)
