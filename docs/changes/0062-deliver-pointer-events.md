# 0062: Deliver Pointer Events

## Summary

Let a plugin hear the pointer through the nodes that ask for it: `click` makes a node a click target whose clicks reach the screen's `event` with a count, and `hover` makes it a region that reports entering and leaving. The host shows a pointing cursor and the theme's hover highlight over click targets, holds pointer events while a dialog or the approval screen takes input, and never lets a pointer event stand in for a key press. Implements [UI: Pointer Input](../specs/ui/index.md#pointer-input) and [Theming: Highlights](../specs/theming/index.md#highlights) for the hover highlight.

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0053, 0056, 0061

## Motivation

- Menus, tabs and list rows are quicker to click than to reach by keys, and a menu that opens while the pointer is over it needs to hear the pointer arrive and leave. No node can hear the pointer today.
- [UI](../specs/ui/) left open whether plugins receive pointer events at all. The decision is that they do, through nodes that ask, in addition to the keyboard.
- The prototype that drew [0061](./0061-draw-shapes-and-layers.md)'s vocabulary also delivered clicks and hovering on the desktop. It sent hovering events while a dialog was open and dropped them, so a plugin could see `enter` without `leave`; it handed every `event` call the context of a key press, so a click or a mere hover could write to the clipboard; it named its highlight colour in the renderer; and it never ran on the web.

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

[UI: Pointer Input](../specs/ui/index.md#pointer-input), the `click` and `hover` members and `NodeEvent` members of [UI: Description](../specs/ui/index.md#description) and [UI: Screens](../specs/ui/index.md#screens), and the hover highlight of [Theming: Highlights](../specs/theming/index.md#highlights) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Finding targets and regions and their visible areas, choosing the topmost, telling a click from a moved press, tracking the hovered region with its hold and catch-up, and deciding when delivery is held MUST be done in `tx-ui`, with no dependency on the UI framework, so they meet the coverage bar and behave the same on both targets. `tx-render` MUST only turn the framework's pointer input into cell positions, a button, modifiers and a click count, set the cursor it is told to, and draw the highlight it is told to.
- Pointer events MUST pass through the same ordered delivery as keys, including the pacing that holds a key until the previous answer is drawn, so a click never overtakes a key that is waiting.
- The plugin runtime MUST stop treating every `event` call as answering a key. A `click`, `enter` or `leave` MUST NOT give the plugin the context in which `tx.clipboard.write` and `tx.plugins.open` are honoured, in the desktop engine and in the web worker alike; a `submit` or `cancel` keeps the context it has today. Each of the two capabilities MUST be tested refused while answering each of the three pointer events, on both targets, beside the existing tests of their grant.
- The hover highlight MUST be drawn from the theme's `hover` highlight; the renderer MUST NOT name its colour or opacity. The default value is the one [Theming: Default Theme Colours](../specs/theming/index.md#default-theme-colours) records.
- `plugins/api/tx.d.ts` MUST gain `click` and `hover` on the styled nodes and the `click`, `enter` and `leave` members of `NodeEvent`, in the same pull request as the host.
- The wider `NodeEvent` stops `plugins/demo/dialogs.ts` and `plugins/demo/grid.ts` from type-checking, because they read `result` after ruling out only `cancel`. They MUST narrow on `submit` instead, and treat every other event as not answered.
- The demonstration plugin MUST gain click targets — one that acts on a double click, one that sets `round`, and one nested inside another — and a hover region whose `enter` and `leave` change what is drawn, each with a key that does the same thing.
- `docs/manual/plugins.md` MUST describe `click`, `hover` and the three events, the advice to keep a key for every click target, and that a pointer event does not count as a key press for the clipboard or for opening a plugin.

## Design

### Approach

`tx-ui` gains the two members in validation and records, while painting, each target's and each region's visible area, its id, and whether it is rounded, in paint order. A pointer state machine fed with cell positions, presses, releases, movements and the pointer leaving the window decides clicks and moved presses, keeps the region last delivered, and asks the session to deliver a `NodeEvent` through the screen's `event` — or, while a dialog or the approval screen holds input, delivers nothing and keeps the region as it was. The shell sends what the framework reports to that machine through the same channel as keys and draws what it is told: a pointing cursor and the highlight over one area.

### Decisions

- **Decision**: A click is a press and release of the primary button in one cell. Other buttons and the wheel do nothing.
  - **Why**: Leaving the cell is how a selection drag begins in [0063](./0063-select-and-copy-text.md), so the two never compete, and the primary button is the one every platform agrees on.
  - **Alternatives considered**: A distance threshold in pixels, which is not a cell and differs between the targets.
- **Decision**: Only the topmost target under the pointer receives a click.
  - **Why**: One click is one event. A plugin that puts a button in a clickable row hears the button.
  - **Alternatives considered**: Delivering to every target under the pointer, innermost first, which every plugin with nested targets would have to undo.
- **Decision**: `count` is the platform's own click count: the desktop's double-click setting, and on the web the count the framework's web backend keeps.
  - **Why**: A double click then feels as it does everywhere else on that platform.
  - **Alternatives considered**: A fixed interval in `tx`, which would disagree with the user's setting on the desktop.
- **Decision**: Hover regions are told apart by id, and only the topmost counts.
  - **Why**: A region drawn as several nodes — the cells of one menu — is one region to the plugin, and a nested region is a different place to be.
  - **Alternatives considered**: Every region under the pointer entered at once, as the DOM's enter and leave events work, which needs a plugin to keep a set rather than one value.
- **Decision**: While delivery is held, the hovered region stays as it was delivered, and the first movement after delivery resumes catches up.
  - **Why**: It keeps `enter` and `leave` alternating, which [UI: Pointer Input](../specs/ui/index.md#pointer-input) requires. The prototype sent the events anyway and they were dropped.
  - **Alternatives considered**: Re-checking the region after every description, which loops without end on a plugin whose `enter` moves its region away from a still pointer.
- **Decision**: A pointer event never stands in for a key press for the capabilities that require one.
  - **Why**: It is the narrower authority. Hovering is never deliberate, so `enter` and `leave` must not count; whether a click should is left open in [UI: Open Questions](../specs/ui/index.md#open-questions), and none of the planned uses needs it.
  - **Alternatives considered**: Letting a click count and hovering not, which a launcher would want and which widens what a plugin can do without a key press.
- **Decision**: `click` and `hover` ids need not be unique.
  - **Why**: A row drawn as several cells, each a target, is common, and the event's `type` already tells a click from a node's `submit` under the same id.
  - **Alternatives considered**: The uniqueness rule interactive ids have, which exists because a focused node and its state are found by id; nothing is found by a click id.
- **Decision**: The hover highlight is shown only over click targets; a hover region reports events and draws nothing.
  - **Why**: The highlight tells the user what will answer a click. A region that only reveals something draws that itself.
  - **Alternatives considered**: Highlighting regions too, which would mark as clickable a node that is not.

### Verification Gates

- The framework's web backend appears to deliver pointer presses, releases, movement and the pointer leaving the page, to keep a click count, and to set the page's cursor. The implementer MUST confirm each in the browser test harness, under WebGPU and under WebGL 2, with pointer input dispatched to the built bundle: a click, a double click with its count, overlapping targets, entering and leaving, the pointing cursor, and nothing delivered while a promise-form dialog is open or the approval screen is shown. If the backend fails to deliver any of these, stop and report to the maintainer before working around it outside the framework.

### Non-Goals

- Activating a row of a select or grid-select, opening a column, or dismissing a dialog with the pointer.
- Touch input, the scroll wheel, buttons other than the primary one, dragging nodes, and tooltips.
- The pointer's position, the button or the modifiers in a `NodeEvent`.
- Letting a click count as a key press for the clipboard or for opening a plugin.
- Selecting and copying, which [0063](./0063-select-and-copy-text.md) adds.
- The `console`, `chat` and `fxchat` demonstration plugins.

## Tasks

- [x] Targets, regions and delivery in `tx-ui`
  - [x] Validate `click` and `hover` as non-empty strings; record targets and regions with their visible areas and rounding in paint order; find the topmost under a cell
  - [x] The pointer state machine: clicks with their count, moved presses that are not clicks, the hovered region with `leave` before `enter`, the pointer leaving the window, the hold under a dialog, the approval screen, a failed plugin or a screen not shown, and the catch-up on the next movement
  - [x] Deliver pointer events through `event` in order with keys and their pacing
  - [x] Withhold the key-press context from `click`, `enter` and `leave` in both engines, with refusal tests for `tx.clipboard.write` and `tx.plugins.open` on both targets
- [x] The shell on both targets
  - [x] `tx-render`: pointer input to cells, button, modifiers and count; the pointing cursor over click targets; the hover highlight from the theme, rounded where the target is and laid over every layer beneath it, images included, as [UI: Drawing](../specs/ui/index.md#drawing) orders them; neither while delivery is held or a moved press is held
  - [x] The theme's `hover` highlight with its default value in `tx-ui`
  - [x] Browser scenarios under WebGPU and WebGL 2 for every behavior the verification gate names
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `click`, `hover`, and the three `NodeEvent` members
  - [x] Narrow on `submit` in `plugins/demo/dialogs.ts` and `plugins/demo/grid.ts`
  - [x] Add the click targets, the hover region and their keys to the demonstration plugin
  - [x] Describe pointer input in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None. Whether a click should count as a key press is open in [UI: Open Questions](../specs/ui/index.md#open-questions), and this change does not depend on the answer.

## References

- Spec: [UI](../specs/ui/), [Theming](../specs/theming/)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0056-add-select-and-input-nodes](./0056-add-select-and-input-nodes.md), [0061-draw-shapes-and-layers](./0061-draw-shapes-and-layers.md)
