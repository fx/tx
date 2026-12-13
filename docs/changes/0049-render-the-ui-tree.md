# 0049: Render the UI Tree

## Summary

Turn a plugin's description into a drawn screen on the desktop: validation, cell layout, drawing, the cycle that asks for a new description, keys and focus routing, images, reload, and the failure screen. Implements the [UI](../specs/ui/) spec.

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0047, 0048

## Motivation

- The prototype drew text, rows, columns, boxes and images and delivered keys, in one file with layout delegated to the UI framework. Layout must be the host's own and identical on every target, and it must be testable without a window.
- The screen size, arguments, events, and focus routing in the spec were not prototyped.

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

The [UI](../specs/ui/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Description types, whole-description validation, and layout MUST live in `tx-ui` with no dependency on the UI framework, and layout MUST be a pure function from a description and a size to positioned cells, so it is tested to the coverage bar and reused unchanged on the web.
- The renderer MUST draw from the laid-out result, not lay out again by its own rules.
- Focus routing MUST be built here against a test-only interactive node, since the real ones arrive in [0056](./0056-add-select-and-input-nodes.md) and [0057](./0057-add-grid-nodes-and-printing.md).
- Key names MUST be normalised from the UI framework's names in one table that [0050](./0050-add-the-web-target.md) reuses.
- Vector images SHOULD be rasterised at the size they occupy on screen times the display scale; the prototype rasterised at the size the markup stated.
- The prototype's demonstration plugin MUST be ported to the `tx` API and kept type-checked, growing with each later change.
- How many cells a character that is not one cell wide occupies MUST be decided here and recorded in [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout), as one measure for drawn and printed text, because [0057](./0057-add-grid-nodes-and-printing.md) aligns columns with it.

## Design

### Approach

`tx-ui` gains the node types, a validator that reports the path to the first offending node, and the layout pass. `tx-render` gains a view that asks the plugin runtime for a description after each key, event, delivered result, resize, and image arrival; hands it to `tx-ui`; and draws the result. Images are keyed by content or path, loaded off the drawing path, and cached until the description stops naming them. The failure screen is a host-built description drawn through the same path.

### Decisions

- **Decision**: Own layout instead of using the UI framework's.
  - **Why**: It is the only way to guarantee identical layout on every target and to test it without a window.
  - **Alternatives considered**: Mapping nodes to framework layout elements as the prototype did, which ties layout to the framework and to a display.
- **Decision**: Build the failure screen as a description.
  - **Why**: One drawing path, and it exercises the same code plugins do.
  - **Alternatives considered**: A separate hand-drawn error view.
- **Decision**: Measure text in grapheme clusters, each as wide as Unicode Standard Annex #11 and the emoji sequence rules make it outside an East Asian context, capped at two cells; controls and zero-width clusters occupy nothing. Recorded in [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout).
  - **Why**: It is what common terminals and `wcwidth` do, so text drawn by `tx` and text a command prints line up the same way, and a cluster never splits across cells.
  - **Alternatives considered**: One cell per character, which misaligns every column after a wide character or an accent; and measuring with the font's own advances, which is not the same on every target and does not apply to printed text.

### Non-Goals

- Interactive and tabular nodes ([0056](./0056-add-select-and-input-nodes.md), [0057](./0057-add-grid-nodes-and-printing.md)).
- Resolving theme variables beyond passing them through ([0055](./0055-theme-the-application.md)).
- Pointer and touch input, scrolling, and text wrapping, which the spec leaves open.
- The web target ([0050](./0050-add-the-web-target.md)).

## Tasks

- [x] Description, validation, and layout
  - [x] Node types and whole-description validation with path reporting
  - [x] Cell layout for text, rows, columns, boxes, fixed sizes, `grow`, `gap`, and clipping
- [x] Drawing and the description cycle
  - [x] Draw from the laid-out result
  - [x] Ask for a new description after keys, events, delivered results, resizes, and image arrivals
  - [x] Pass the available size to `view` and arguments to `open`
- [x] Keys, focus routing, and reload
  - [x] Normalise key names in one table and filter reserved keys
  - [x] Route keys to a focused node first and deliver its events with its `id`
  - [x] Reload the plugin on screen without restarting
- [x] Images
  - [x] Inline vector markup with external references disabled
  - [x] Assets by plugin-relative path, contained in the marketplace, with the supported formats and the size bound
  - [x] Empty while loading, placeholder on failure
- [x] Failure screen
  - [x] Show name, message, file and position, and the reload and home keys
  - [x] Keep host paths and environment values out of it
- [x] Demonstration plugin
  - [x] Port the prototype's plugin to the `tx` API, exercising every node in this change
- [x] Character width
  - [x] Decide the cell width of wide, combining and emoji characters and record it in the UI spec
  - [x] One measuring function, with reference cases

## Open Questions

None.

## References

- Spec: [UI](../specs/ui/)
- Related changes: [0047-bootstrap-the-v3-host](./0047-bootstrap-the-v3-host.md), [0048-run-plugins-in-an-isolate](./0048-run-plugins-in-an-isolate.md)
