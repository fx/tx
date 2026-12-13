# 0056: Add Select and Input Nodes

## Summary

Implement the select and input dialogs as host-owned interactive nodes and promise forms, with their keys, filter, viewport, sub-dialog columns, multi-select and Norton Commander presentation. Implements the [Dialogs](../specs/dialogs/) spec.

**Spec:** [Dialogs](../specs/dialogs/)
**Status:** complete
**Depends On:** 0049, 0055

## Motivation

- Most plugins are built from a list to choose from and a line to type into. Host-owned dialogs give every plugin the same behavior and keep key handling out of the plugin's isolate.
- The Dialogs spec is the largest behavioral contract in `tx`. It needs an implementation that can be tested without a window.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

The [Dialogs](../specs/dialogs/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The interaction — request validation, movement, filtering, the viewport, ticks, columns, field collection — MUST be a state machine in `tx-ui` with no dependency on the UI framework, producing cells, so it meets the coverage bar and runs identically on both targets.
- The reference renderings in the spec MUST be reproduced by tests that compare laid-out cells.
- Animations MUST be driven by the host and MUST NOT run plugin code.
- The demonstration plugin MUST gain a scenario for every dialog behavior this change implements.

## Design

### Approach

`tx-ui` gains a dialog state machine keyed by node `id`, fed keys by the focus routing from [0049](./0049-render-the-ui-tree.md), and rendered to cells through theme variables from [0055](./0055-theme-the-application.md). The shell keeps a node's state for as long as the spec says it survives. The promise forms are the same machine shown over the plugin's screen, settling a pending call in the plugin instead of emitting an event.

### Decisions

- **Decision**: One state machine behind both the node and the promise form.
  - **Why**: The spec describes one dialog with two ways to place it.
  - **Alternatives considered**: Separate implementations, which drift.
- **Decision**: Test presentation as cell comparisons.
  - **Why**: The spec fixes glyphs, hint wording and windowing in cells, so a test can assert exactly that.
  - **Alternatives considered**: Screenshot tests, which are slow and tied to a font and a GPU.
- **Decision**: Correct the spec's multiple-column reference rendering from a 40-cell frame to the 18-cell frame its content gives.
  - **Why**: Its four labels and its title `Which hosts?` need 18 cells, and Presentation requires that "a frame MUST fit its content", so no request can produce the 40-cell frame the illustration showed; the normative rule wins over the illustration. The select reference rendering needs no correction: its 40-cell frame is what a filtered list holding a 36-cell option hidden above the window gives, because fields are measured over every visible option rather than over the rows in the window.
  - **Alternatives considered**: Padding frames to a minimum width, which the fit-content rule forbids.
- **Decision**: The host marks a plugin's screen as being shown, through `Isolate::show`, and the promise forms are refused whenever it is not marked: during evaluation, in a plugin that offers no screen, and in any command call and its continuations.
  - **Why**: Dialog Forms makes a promise form available "only while that screen is the one being shown", and only the host knows when that is. A single host-set state, kept where plugin code cannot reach it, is also the one switch that the provided-capability calls of [0060](./0060-let-plugins-provide-capabilities.md) and the switching between plugins of [0052](./0052-add-the-launch-surface.md) need to clear.
  - **Alternatives considered**: Inferring it inside the plugin from which call is running, which misses evaluation and continuations and which every later context would have to extend.
- **Decision**: An option whose `value` is `undefined` comes back as `undefined` in `value` and at its place in `selected`. The host lists those places under the reserved result member `tx:undefined` — a member name, or a member name and an index into `selected` — and the plugin side removes the member and restores `undefined` at each place listed, before the promise resolves or the `submit` event reaches the screen.
  - **Why**: A result crosses back as JSON, which has no `undefined`: the member would vanish and its place in `selected` would read `null`, while Select Request requires result values equal to the supplied ones and Multi-Select requires `selected` to hold every ticked option's value. Grid selections use the same member for an undefined row or action value.
  - **Alternatives considered**: Putting `null` in `selected`, which hands back a value the plugin never supplied.

### Non-Goals

- A confirm dialog and further field types.
- Pointer and touch activation.
- Match highlighting and the other items the spec lists as out of scope or open.

## Tasks

- [x] Select: validation, movement, filter, viewport
  - [x] Request validation and plain-data checks
  - [x] Movement, taking, cancelling, filter terms, and the bounded viewport with hidden counts
- [x] Fields and text input
  - [x] Text input and paste
  - [x] Field collection and user-provided options
- [x] Columns and multi-select
  - [x] Sub-dialog columns, the `expand` bindings, back-navigation, and result merging
  - [x] Per-column ticks, pre-ticks, and the `selected` list
- [x] Presentation
  - [x] Frames, titles, cursor bar, edge-set filter and counts, hint line, glyphs, truncation, column dropping
  - [x] Caret blink, confirmation flash, overflow pulse
- [x] Node and promise forms
  - [x] Nodes with `id`, `focus`, `keyHints`, events, and state retention
  - [x] Promise forms over the plugin's screen; refusal in headless commands
- [x] Demonstration scenarios
  - [x] Add the dialog scenarios to the demonstration plugin

## Open Questions

None.

## References

- Spec: [Dialogs](../specs/dialogs/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md), [0055-theme-the-application](./0055-theme-the-application.md)
