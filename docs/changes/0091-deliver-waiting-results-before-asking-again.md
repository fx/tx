# 0091: Deliver Waiting Results Before Asking Again

## Summary

Ask a plugin for one description after all the asynchronous results that are already waiting, not after each of them, and handle a key, paste or pointer event found waiting before a description that only a result asked for. A steady stream of results still shows its progress: a description is asked for no later than 16 milliseconds after the first result not yet shown, plus the round of delivery under way and at most another 16 milliseconds of looking through what is waiting, unless input is found waiting, which goes first. Implements the ordering of results, input and descriptions in [UI: Screens](../specs/ui/index.md#screens).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0065, 0075

## Motivation

- [0075](./0075-drive-tx-without-a-window.md) answers a run of wake-ups queued directly behind one another with one round of delivery. Any other message between two wake-ups, such as a frame's acknowledgement, ends the run, and a result that arrives during a round starts another. Each round is followed by a description, even when more results are already waiting.
- [0065](./0065-stream-fetch-responses.md) paces the chunks of a stream by drawing. Other results, such as those of storage, a finished `fetch` or another plugin's function, are not paced.
- A plugin that starts many small calls, or a chain in which each result starts the next call, therefore spends most of its time describing screens that are replaced before anyone could see them. A key waits behind each of those descriptions.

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

[UI: Screens](../specs/ui/index.md#screens) owns the behavior this change implements. Its requirements and scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The ordering MUST be decided in `tx-ui`, in the one loop that the window, the web page and the application driven without a window share.
- The bound MUST be measured on the host's clock, so tests can set the time.
- Tests MUST cover a burst of results split by other messages, a steady stream just below and exactly at the bound, and a key and a pointer event that arrive during a burst, before and after the bound.
- The web target MUST be tested through the built bundle with several chains of results, each result asked for by the one before it, and a key pressed while they run.
- `docs/manual/plugins.md` MUST say what a plugin can rely on.

## Design

### Approach

Delivering results no longer calls `view`. The session is marked outdated instead, with the time just before the first delivery not yet described. The loop looks at what is waiting before it asks an outdated session for a description. It moves waiting messages, in order, into a queue of its own, until nothing is waiting or it finds a key, a paste, a pointer event or the end of the loop. This takes at most another 16 milliseconds, so messages that keep arriving meanwhile cannot hold the description back. If it found input, or if anything is waiting and the bound has not passed, it handles the next message first. Otherwise it asks for the description and sends the frame.

Any call of `view` clears the mark, whatever asked for it. Input that a dialog or a focused node takes, or that changes nothing, asks for no description of its own, so an outdated session is described before such input is answered. An answer is never held back: a result delivered after the plugin answered a key is described after that answer has been sent. In the same way, a description that anything other than a result asked for, such as a resize, is sent before a due sleep is delivered and before the next input is handled, so input is never judged against a description that was not sent.

Time is handled in the same place as everything else, where the loop decides what comes next, and not after each message. The order is: a stop that was asked for; an answer or a description not yet sent; unless a result already delivered still has to be described, what the screen itself has to do by then, such as a caret, a spinner or a dialog that settles; the sleeps that have ended, unless the bound has passed for a result already delivered; and the description a result asked for, or the input found waiting. The screen's own time comes before the sleeps, so results that never pause cannot keep a dialog from settling. Sleeps are delivered, and the screen's own time handled, at most once for each message, so a plugin whose `view` takes longer than its sleeps cannot hold back the messages behind it. The one delivery before the first frame is sent is that of results already there when the first screen opens, so a plugin that opens another one at once does not flash.

### Decisions

- **Decision**: The bound is 16 milliseconds from the first result not yet described, plus the round of delivery under way and the time spent looking through what is waiting, unless input is found waiting, which goes first.
  - **Why**: It is about one frame at 60 Hz. A description replaced sooner could not have been seen, so waiting costs nothing visible, and a longer bound would show the first result later.
  - **Alternatives considered**: A number of results, which says nothing about time because results differ greatly in cost; no bound, with which a steady stream would show nothing until it ended.
- **Decision**: Only what is already waiting postpones a description, whatever kind of message it is.
  - **Why**: The loop cannot know whether handling a message will deliver more results, as a frame's acknowledgement does when it releases held chunks. A result with nothing waiting behind it is shown as soon as before, and no timer is needed.
  - **Alternatives considered**: Waiting a moment for more results, which delays every result to save work on some.
- **Decision**: Looking through what is waiting ends after another 16 milliseconds.
  - **Why**: Messages that keep arriving could otherwise hold a description back for ever. A key behind more messages than can be looked through in that time waits for one description, which is preferable.
  - **Alternatives considered**: Counting what is queued before looking, which not every queue can report.
- **Decision**: Input found waiting goes before the description even after the bound has passed.
  - **Why**: The answer to the input shows the results too, so the description before it would only delay the answer.
  - **Alternatives considered**: Keeping the bound for input as well, which puts one description before a key exactly when the plugin is slow.
- **Decision**: No message changes its place.
  - **Why**: A plugin may depend on the order of its results and keys. Only the description moves.
  - **Alternatives considered**: Moving a key ahead of results that arrived before it.
- **Decision**: Chunks of a stream are paced from whichever description follows their delivery.
  - **Why**: A key may ask for the description that shows a chunk, and the next chunks must still wait for that frame to be drawn.
  - **Alternatives considered**: Pacing at delivery, which would wait for a frame that has not been described yet.

### Non-Goals

- Reusing the last frame when a description has not changed.
- Delaying or pacing results that are not already waiting.
- Combining the arrivals of pictures.
- Interrupting a handler, a description or a round of delivery that is already running when a key is pressed.

## Tasks

- [x] Deliver waiting results before asking for a description, and handle waiting input before a description only a result asked for
  - [x] Mark a session outdated on delivery, describe it from the shared loop within the bound, and pace streamed chunks from the description that follows them; tests for bursts, steady streams, input, sleeps, pacing, failures, stopping, reloading and opening another plugin
  - [x] Browser scenario under WebGPU and WebGL 2: several chains of results, each result asked for by the one before it, show their progress, answer a key pressed midway, show their last result and are described fewer times than they have results
  - [x] The UI spec and `docs/manual/plugins.md`

## Open Questions

None.

## References

- Spec: [UI: Screens](../specs/ui/index.md#screens)
- Related changes: [0065-stream-fetch-responses](./0065-stream-fetch-responses.md), [0066-let-plugins-sleep](./0066-let-plugins-sleep.md), [0075-drive-tx-without-a-window](./0075-drive-tx-without-a-window.md)
