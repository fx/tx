# 0055: Theme the Application

## Summary

Give named appearances their meaning in the application: the default greyscale theme with its canvas colours, resolution of `variable` on nodes, and the colour decision for text that headless commands print. Implements the [Theming](../specs/theming/) spec.

**Spec:** [Theming](../specs/theming/)
**Status:** complete
**Depends On:** 0049

## Motivation

- `tx` owns its canvas, so a theme must say what the background and foreground are as well as how each role looks.
- Dialogs and Grid name variables for everything they draw; they cannot be built until variables resolve.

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

The [Theming](../specs/theming/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The concrete colours of the default theme — canvas background, default foreground, what `dim` resolves to, and each named hue — MUST be chosen here and recorded in the Theming spec's Design section.
- Variable resolution MUST live in `tx-ui` so it is testable without a window and identical on both targets.
- The colour decision for headless output MUST be a pure function of the environment and the stream facts, covering the whole precedence table, and MUST be the only place those variables are read.

## Design

### Approach

`tx-ui` gains the variable set, the default theme, and a resolution step between validation and layout output that turns a node's `variable` and explicit style into concrete colours and weight. The headless colour decision is a small pure function used by [0057](./0057-add-grid-nodes-and-printing.md).

### Decisions

- **Decision**: Resolve variables before drawing rather than in the renderer.
  - **Why**: The renderer then only draws concrete colours, and resolution is covered by ordinary tests.
  - **Alternatives considered**: Passing variable names to the renderer.
- **Decision**: Keep the default greyscale.
  - **Why**: It is the recorded product decision; whether state variables gain hues is an open question in the spec.
  - **Alternatives considered**: Introducing a coloured default theme in the same change.

### Non-Goals

- User-selectable themes.
- Plugin overrides, which `tx` 3.0.0 removes.
- Reduced-motion and high-contrast preferences.

## Tasks

- [x] Variables and the default theme
  - [x] The variable set and the default theme's concrete colours
  - [x] Record the colours in the Theming spec
- [x] Resolution in descriptions
  - [x] Resolve `variable` with explicit style taking precedence and container defaults
  - [x] Frame of a box drawn in `chrome` unless set
- [x] Colour for headless output
  - [x] The precedence function and its table-driven tests

## Open Questions

None.

## References

- Spec: [Theming](../specs/theming/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md)
