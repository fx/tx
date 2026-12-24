# 0083: Deliver the Mouse Wheel

## Summary

Let a plugin hear the mouse wheel through the nodes that ask for it: `wheel` makes a node a region over which turning the wheel, or scrolling a trackpad, reaches the screen's `event` as a whole number of rows. The host turns lines and pixels into rows, keeps the part of a row left over, and combines the turns that wait while the plugin is still answering. Implements the wheel in [UI: Pointer Input](../specs/ui/index.md#pointer-input).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0062

## Motivation

- A screen that shows more than fits draws a window of its own content, because there is no scrolling container. It can move that window by keys, but it cannot follow the wheel, which is how most people scroll with a hand on the mouse or the trackpad.
- [0062](./0062-deliver-pointer-events.md) delivers clicks and hovering and leaves the wheel out, and [UI](../specs/ui/) left open whether it is delivered.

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

[UI: Pointer Input](../specs/ui/index.md#pointer-input), and the `wheel` member and event of [UI: Description](../specs/ui/index.md#description) and [UI: Screens](../specs/ui/index.md#screens), own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Finding the topmost wheel region, keeping and dropping the part of a row left over, deciding when delivery is held, and combining waiting events MUST be done in `tx-ui`, with no dependency on the UI framework. `tx-render` MUST only turn the framework's scroll event into a cell and a number of rows.
- Wheel events MUST pass through the same ordered delivery as keys and other pointer events.
- `tx.clipboard.write`, `tx.plugins.open` and `tx.browse` MUST be tested refused while a plugin answers `wheel`, in both engines.
- `plugins/api/tx.d.ts` MUST gain `wheel` on the styled nodes and the `wheel` member of `NodeEvent`, in the same pull request as the host.
- The demonstration plugin MUST gain a wheel region whose effect a key also has, and `docs/manual/plugins.md` MUST describe `wheel`.

## Design

### Approach

`tx-ui` validates `wheel` and records each wheel region's id and visible area in paint order, in a list of its own beside the click targets and the hover regions. The pointer state machine is given the cell, the frame and a number of rows that may be a fraction; once a whole row has accumulated it returns an aim holding the screen, the cell, the region's id and the rows, which waits in the same queue as keys. Dispatching a wheel aim checks it against the frame now drawn and takes the wheel aims that may join it out of the queue. `tx-render` handles the framework's scroll event for the whole window, ignoring what comes from touch.

### Decisions

- **Decision**: The host owns the part of a row left over, and drops it when the wheel turns over another region or none, reverses direction, another screen is shown, or delivery is held.
  - **Why**: The host knows the cell's height and sees every report. What is left over belongs to one movement over one region, so carrying it further would move content the user did not mean to move.
  - **Alternatives considered**: Delivering fractions, which every plugin would have to accumulate for itself; dropping it after a pause, which needs a clock and an interval for less than one row.
- **Decision**: A wheel event is resolved as it is delivered, like a click, and is dropped if its region is no longer the topmost at its cell. Nothing is caught up after a hold.
  - **Why**: The user aimed at what was drawn. A list that has gone must not hear a wheel meant for it, and content that jumps as a dialog closes is content the user did not scroll then.
  - **Alternatives considered**: Delivering to whatever region is there by then; adding up what was turned during the hold.
- **Decision**: Waiting wheel events are combined as the first of them is dispatched, not as they are queued.
  - **Why**: Only then is the frame known against which each event's region, and each movement between them, can be judged.
  - **Alternatives considered**: Adding a new event to the last one in the queue, which any pointer movement between two turns would defeat, and which would join events whose regions have since moved apart.
- **Decision**: Combining passes over a movement that would deliver nothing under the current frame and leaves it queued. It stops at everything else, a waiting wheel event that is itself dropped included.
  - **Why**: A hand on the wheel jitters the pointer, and stopping there would leave the backlog combining exists to prevent. The movement stays because the plugin's answer may move another region under it.
  - **Alternatives considered**: Dropping such movements, which can lose an `enter`; stopping at every movement.
- **Decision**: A sum of zero delivers nothing.
  - **Why**: `rows` is never zero, and turning down and back up by as much asks for no change, even though a plugin that clamps at an end of its content could have ended elsewhere one turn at a time.
  - **Alternatives considered**: Delivering zero, which asks for a description that shows nothing new.
- **Decision**: A node drawn over a wheel region hides it only by setting `wheel` itself.
  - **Why**: A list whose rows are click targets is the usual case, and would otherwise scroll only between its rows.
  - **Alternatives considered**: One order for clicks, hovering and the wheel, which would make every row repeat its list's `wheel`.
- **Decision**: The wheel leaves the selection alone, is delivered while a selection is dragged, and means the same with a modifier held.
  - **Why**: The selection marks cells, not content, and stays put when a new description is drawn; a wheel is no different from any other cause of one. A modifier has no meaning every plugin would agree on.
  - **Alternatives considered**: Clearing the selection as a key does; reporting modifiers in the event, which can be added later without breaking a plugin.

### Non-Goals

- A select, a grid-select or a dialog following the wheel, and any viewport the host would scroll.
- Horizontal scrolling, modifiers in the event, touch, and other pointer input.
- The same number of rows for one notch on both targets: the desktop reports lines and a browser usually reports pixels, each as the platform is set. A browser that reports whole pages is read by the UI framework as reporting pixels, so there a page turns less than a row.

## Tasks

- [x] Deliver the wheel to the nodes that ask for it
  - [x] Validate `wheel` as a non-empty string; record wheel regions in paint order with their visible areas; find the topmost under a cell
  - [x] Turn rows into aims with the part left over; resolve them at delivery; combine those waiting for one region; deliver them through `event`, with refusal tests for the capabilities that need a key in both engines
  - [x] `tx-render`: convert lines and pixels into rows and hand the framework's scroll event to the pointer
  - [x] Browser scenarios under WebGPU and WebGL 2: down, up, parts of a row, through a click target, nothing under a dialog or on the approval screen, and no key press for the clipboard or for opening a plugin
  - [x] `plugins/api/tx.d.ts`, the demonstration plugin's wheel region, and `docs/manual/plugins.md`

## Open Questions

None. Whether the wheel should move the viewport of a select, a grid-select or a dialog is open in [UI: Open Questions](../specs/ui/index.md#open-questions), and this change does not depend on the answer.

## References

- Spec: [UI](../specs/ui/)
- Related changes: [0056-add-select-and-input-nodes](./0056-add-select-and-input-nodes.md), [0062-deliver-pointer-events](./0062-deliver-pointer-events.md), [0063-select-and-copy-text](./0063-select-and-copy-text.md)
