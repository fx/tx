# 0057: Add Grid Nodes and Printing

## Summary

Implement the grid: table and flow layout as a node in a description, row selection with actions on top of the select dialog, and printing laid-out lines from a headless command. Implements the [Grid](../specs/grid/) spec.

**Spec:** [Grid](../specs/grid/)
**Status:** complete
**Depends On:** 0052, 0055, 0056

## Motivation

- Tabular output is how commands report and how screens show lists. The same rows must look the same drawn in a screen and printed for a script.
- One geometry must serve both.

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

The [Grid](../specs/grid/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Geometry MUST be pure functions in `tx-ui` shared by the node and by printing, so the two can never disagree.
- Printing MUST go through the headless output path from [0052](./0052-add-the-launch-surface.md) and the colour decision from [0055](./0055-theme-the-application.md).
- Row selection MUST be built on the dialog state machine from [0056](./0056-add-select-and-input-nodes.md), not beside it.
- Character width MUST use the one measure [0049](./0049-render-the-ui-tree.md) is required to decide and record, so printed and drawn columns align the same way.
- The demonstration plugin MUST gain grid scenarios, the printing ones as its command.

## Design

### Approach

`tx-ui` gains cell normalisation, table and flow geometry, and a mapping from a selecting grid to a select request. The grid node lays out through the geometry; `tx.grid.print` formats the same lines and writes them through the headless runner; the selecting node and promise form delegate to the dialog machine.

### Decisions

- **Decision**: Share one geometry between drawing and printing.
  - **Why**: It is the reason both live in one spec.
  - **Alternatives considered**: Laying out drawn grids with the description layout, which would diverge from printed output.

### Non-Goals

- Sorting, grouping, pagination, borders, and the other items the spec lists as out of scope.
- Running a program after a selection; a plugin uses `exec` for that.
- JSON or CSV output.

## Tasks

- [x] Cells and geometry
  - [x] Cell normalisation, sanitising, placeholder, and padding
  - [x] Table and flow geometry, empty and summary rules
- [x] Grid node
  - [x] Draw a grid in a description within the width it is given
- [x] Printing in headless commands
  - [x] `tx.grid.print` with width from the terminal or the default
  - [x] Colour decision, exact lines, and refusal outside a command
- [x] Selecting rows
  - [x] Rows and row actions over the select machine, node and promise forms
  - [x] Results that report row and action
- [x] Demonstration scenarios
  - [x] Add the grid scenarios to the demonstration plugin

## Open Questions

None.

## References

- Spec: [Grid](../specs/grid/)
- Related changes: [0052-add-the-launch-surface](./0052-add-the-launch-surface.md), [0055-theme-the-application](./0055-theme-the-application.md), [0056-add-select-and-input-nodes](./0056-add-select-and-input-nodes.md)
