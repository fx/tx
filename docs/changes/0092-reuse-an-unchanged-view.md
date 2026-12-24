# 0092: Reuse an Unchanged View

## Summary

When a plugin's `view` returns the very object it returned last time, and that object is frozen throughout, `tx` keeps the description it already has instead of copying, serializing, parsing and validating the object again. While the space, the shape of a cell and the pictures also stay the same, it keeps the frame too, and a result that changed nothing on screen draws nothing. Implements the reuse of a description in [UI: Screens](../specs/ui/index.md#screens).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0091

## Motivation

- `tx` asks for a description after every asynchronous result, because it cannot know whether the result changed anything the plugin shows.
- A redraw with nothing new costs the same as one with news. The whole tree is copied, turned into text, parsed, validated and laid out, and the frame is sent and drawn, even when it is identical to the one on screen.
- A plugin that waits for something by asking for it repeatedly therefore pays for its largest screen on every answer, whatever the answer says.
- A plugin that already keeps its tree between two calls of `view` has no way to say that the tree is the same.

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

- Whether an object is the same and frozen throughout MUST be decided inside the plugin's isolate, in the code both isolates share, so nothing crosses to the host for an unchanged description.
- An object that is not frozen MUST cost no more to read than one check of its root.
- The reuse of the description and of the frame MUST be decided in `tx-ui`, in the code that the window, the web page and the application driven without a window share.
- Tests MUST cover, in both isolates, an unchanged object, one that is not frozen, one frozen only at its root, one with an accessor, one with a hole, a proxy that throws when asked whether it is frozen, a frozen proxy revoked between two calls, one changed and then frozen between two calls, and an equal object that is not the same.
- Tests MUST cover, for an unchanged description, a resize, a spinner, a picture that arrives, a changed cell shape while the screen is shown and while it is hidden, pointer events, a dialog that opens, moves and closes, interactive nodes, a key that changes nothing, a paced stream, a reload, and switching to another plugin and back.
- The web target MUST be tested through the built bundle: a plugin that polls while idle draws no frame, and still answers a key and a resize.
- `docs/manual/plugins.md` MUST say what a plugin can rely on.

## Design

### Approach

The walk that copies what `view` returned also notes whether everything it visits is frozen. It looks at an object before it reads the object's members, so a change made while reading cannot be missed, and it stops looking at the first object that is not frozen. A proxy that throws when asked counts as not frozen, so asking never fails a view that could be read. If the whole tree is frozen, the isolate remembers that one object through a weak reference. When the next call of `view` returns the same object, the isolate answers "unchanged" in place of a description.

On that answer the session keeps the description it holds, so nothing is validated and the interactive nodes keep their state. It keeps the frame as well when the frame could not come out differently: the description holds no interactive node and no spinner, no dialog is open or has closed since the frame was laid out, and neither the space, the shape of a cell nor the size of a picture has changed since it was laid out. Otherwise the kept description is laid out again, which is still cheaper than reading it.

The loop that asks for a description after a result compares the frame with the one it sent last. If it is the same and nothing else is waiting to be handed over, such as an address to open, text to copy or a mark that paces a stream, it sends nothing, so nothing is drawn. A wake-up that delivers nothing, a result or a sleep of a plugin that is not on screen, or a wait that ends before anything is due, sends nothing either when the frame is unchanged and nothing waits to be handed over with it. Every other update is sent as before, and an input is always answered.

This is one pull request. The rule lives in code that every target shares, and each target only passes one more answer on from its isolate.

### Decisions

- **Decision**: A description is reused only when `view` returns the same object and that object was frozen throughout when it was read.
  - **Why**: The language itself then guarantees that nothing in the object can have changed. No screen can go stale, no plugin that works today changes its behavior, and a plugin opts in with what the language already has.
  - **Alternatives considered**:
    - Reusing the description for the same object, frozen or not. A plugin may keep its tree, change it in place and return it again. That is valid, and its screen would silently stop changing.
    - A flag or a new member of `tx` that says nothing changed. It is explicit, but it is a promise the host cannot check, and it adds to the API.
    - Asking only for a frozen root. It is less work for the author, but a frozen root over an array that still changes goes stale silently.
    - Freezing what `view` returned. It breaks a plugin that changes its tree in place.
    - Comparing the serialized text with the last one. It needs nothing from the plugin, but it keeps the cost of copying and serializing, which is most of the cost, on every redraw.
- **Decision**: An accessor, or a hole in an array, makes an object count as not frozen.
  - **Why**: A frozen object can still have a getter that returns something else each time, and reading a hole finds whatever the prototype holds. Only values the object itself holds are fixed by freezing it.
  - **Alternatives considered**: Documenting the exception, which leaves a way for a screen to go stale silently.
- **Decision**: The object is remembered through a `WeakRef`.
  - **Why**: A plugin that builds a new frozen tree for each view would otherwise have two of them in its memory at once, the last one held only by `tx`. An object the plugin has let go of can never be returned again, so nothing is lost with it.
  - **Alternatives considered**: Holding the object itself, which counts up to a whole screen more towards the plugin's memory bound.
- **Decision**: `view` is still called every time.
  - **Why**: Only the plugin knows whether its state changed. Returning a kept object costs it almost nothing.
  - **Alternatives considered**: Asking the plugin for a version first, which is a new member that says less than the object itself.
- **Decision**: The declarations of the nodes stay as they are, and the guide gives a small helper, `frozen`, that freezes a value throughout and keeps its type.
  - **Why**: `Object.freeze` on an array gives a `readonly` array, which `children: Node[]` does not accept. Declaring `children` as `readonly` would stop a plugin that builds its children in place from type-checking.
  - **Alternatives considered**: Declaring `children` as `readonly`; adding the helper to `tx`, which is a new member for a few lines any plugin can hold.
- **Decision**: The frame is identified by a mark taken each time one is laid out, not by comparing cells.
  - **Why**: A comparison costs time in proportion to the screen on every update. A mark costs nothing and errs only towards sending a frame that looks the same.
  - **Alternatives considered**: Using the mark that says when a description was last asked for, which does not move when a spinner turns or a dialog takes a key.
- **Decision**: Only a description that a result asked for can end without an update.
  - **Why**: It is the case that repeats while nothing happens. Everything else, such as an input or a resize, happens once and may have someone waiting for its frame.
  - **Alternatives considered**: Leaving out every update whose frame is the same, which would also have to prove that nothing waits for one.

### Non-Goals

- Recognizing a description that is equal to the last one but is not the same object.
- Reusing parts of a description, such as a frozen subtree in a new tree.
- Calling `view` less often.
- Changing how streamed responses are paced.
- A new member of the `tx` API.

## Tasks

- [x] Reuse the description and the frame when `view` returns the same frozen object
  - [x] Judge what `view` returned in both isolates; tests for objects that are frozen, partly frozen, changed, equal, and returned through a promise
  - [x] Keep the description and the frame in the session, and send no update when a result changed nothing; tests for everything the host itself draws or answers
  - [x] Demonstration plugin `idle`, which polls while idle and switches between returning a kept description and building a new one
  - [x] Browser scenario under WebGPU and WebGL 2: polling draws no frame, a key shows new content, and a resize lays the screen out again
  - [x] The UI spec and `docs/manual/plugins.md`

## Open Questions

None.

## References

- Spec: [UI: Screens](../specs/ui/index.md#screens)
- Related changes: [0091-deliver-waiting-results-before-asking-again](./0091-deliver-waiting-results-before-asking-again.md), [0065-stream-fetch-responses](./0065-stream-fetch-responses.md)
