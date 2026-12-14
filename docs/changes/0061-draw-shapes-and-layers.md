# 0061: Draw Shapes and Layers

## Summary

Grow the description vocabulary so a plugin can draw an interface rather than text art: the `rule` and `layer` nodes, the `round` and `outline` style members, padding on containers, box frames, rules and backgrounds drawn as continuous shapes while the cells keep a line glyph, a box's frame drawn on its own background, and containers that stretch across their parent. Implements [UI: Description](../specs/ui/index.md#description), [UI: Drawing](../specs/ui/index.md#drawing) and [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout) as they stand after this change.

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0049, 0050, 0055

## Motivation

- A plugin that draws a dashboard, a console or a transcript needs separators, padding, one node over another, and frames that read as lines. Today it pads with spaces, builds a rule from `─` text that stops at its content's width, and cannot overlay anything.
- Frames drawn with the font's box-drawing characters leave seams between cells and cannot be rounded, and a background drawn behind each run of text cannot be rounded either.
- A container takes only its content's width, so a frame or background stops short of its parent's edge unless the plugin computes the width itself from the size `view` was given.
- A prototype drew all of this on the desktop. It never ran on the web, its unit tests do not compile, it fails the validation task, and its renderer names colours. This change takes its behaviour, not its code.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Description](../specs/ui/index.md#description) — the `rule` and `layer` nodes, `round`, `outline`, the padding members and the box frame — [UI: Drawing](../specs/ui/index.md#drawing) and the cross-axis rule of [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Validation, measurement, placement, the line glyphs, and the list of shapes to draw — frame lines, background areas, rules and outlines, each with its rounding, its resolved colour and its layer — MUST be computed in `tx-ui` with no dependency on the UI framework, so they meet the coverage bar and are the same on both targets. `tx-render` MUST only paint the shapes and cells it is given.
- Every colour a shape is drawn in MUST come from the node's resolved style or from the theme. The renderer MUST NOT name a colour.
- The cross-axis stretch changes the size of existing layouts. Every existing layout test it changes MUST be updated to the new rule in this change. A reference rendering in [Dialogs](../specs/dialogs/) or [Grid](../specs/grid/) MUST NOT change: dialog frames and grids are outside [UI: Drawing](../specs/ui/index.md#drawing), and a change there means the implementation is wrong.
- A cell MUST record whether it holds a line glyph the host drew for a frame or a rule, apart from the character it shows, so a `─` or `│` that a text node supplies stays text. [0063](./0063-select-and-copy-text.md) relies on the record to copy host-drawn lines as spaces and plugin text as written.
- The screen MUST be composed in the layers [UI: Drawing](../specs/ui/index.md#drawing) lists, on both targets: backgrounds, then lines and characters, then images, then outlines, then a dialog over the screen, then the hover and selection highlights. Images stay drawn over the cells and paint none, as the renderer draws them today, and stay cut away beneath a dialog, as `tx-ui` already cuts them.
- Painting over either cell of a two-cell character MUST clear the whole character, leaving its other cell blank on its own background. The current painter replaces one cell and leaves the other half behind — a covered cell with nothing drawn, or a wide character spilling into the next cell — which is a defect this change fixes for every node, dialogs included.
- `outline: false` and `round: false` MUST be accepted and draw nothing, exactly as the absent member does; `vertical: false` draws a rule across, as an absent `vertical` does.
- An explicit `width` or `height` MUST win on its axis over `grow`, over the cross-axis stretch and over a layer's filling, as [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout) states; each MUST be tested with a child that sets both.
- `pad`, `padX` and `padY` MUST be validated only on the node types that define them; on any other node they are ignored as an undefined member.
- Which cells each line is still shown through, after later nodes have painted, and along which cells each outline is hidden, MUST be computed in `tx-ui` with the shapes, as [UI: Drawing](../specs/ui/index.md#drawing) states. A renderer MUST NOT paint every shape beneath every run of text, which lets an earlier frame or rule show through a later layer child's text.
- A run of text drawn as one piece MUST NOT mix one-cell and two-cell characters, so a narrow character after a wide one stays in its own cell on both targets. The prototype found this while drawing tables beside wide characters.
- The browser test harness MUST compare, for one description that uses every new node and member, the web's laid-out cells and shapes with the desktop's, as it compares cells today.
- `plugins/api/tx.d.ts` MUST gain `RuleNode`, `LayerNode`, `round` and `outline` on the styled nodes, and `pad`, `padX` and `padY` on the row, column, box and layer node types only, in the same pull request as the host.
- The demonstration plugin MUST draw, on its own screen, a horizontal and a vertical rule, a layer with a child over another, a rounded box, a rounded background one row tall, an outline in each form, padding in each form, and a box that stretches across its parent.
- `docs/manual/plugins.md` MUST describe the new nodes and members under "The description".

## Design

### Approach

`tx-ui` gains the two node types and the new members in validation; measurement adds padding and the rule's and layer's content sizes; placement applies padding, places a layer's children, and stretches containers across their parent. Painting a frame or a rule writes a line glyph into each cell it passes through and records a shape; painting a background records an area over the node's visible area; painting over either half of a two-cell character clears it whole. The title is painted as text over the frame's glyphs, so the frame's line stops at its edges with no gap of its own. The frame carries the box's background. Once the description and any dialog over it are painted, each line is given the cells whose content is still its line glyph and each outline the cells along which a later background hides it, so occlusion is decided in `tx-ui` and not in a renderer. The shapes travel with the cells in the frame the shell already receives, on both targets, and `tx-render` draws the layers in order: background areas in paint order, then each line clipped to its cells with the characters, then images, then outlines, then the dialog's cells, then the highlights.

### Decisions

- **Decision**: Frames and rules are shapes in what is drawn and line glyphs in the cells.
  - **Why**: Lines then join across cells and round regardless of the font, while tests, the comparison between targets and selection still see the frame as cells.
  - **Alternatives considered**: Keeping the font's glyphs, which leave seams and cannot be rounded. Shapes alone, which leave the cells blank where a frame is and break every cell comparison.
- **Decision**: A frame's line runs through the middle of its cells and an outline along the outer edge of its node's cells. A background fills whole cells. A rounded corner has a radius of about 0.4 of a cell's height, and an area one row tall is rounded at both ends into a pill. These are the renderer's choices, not contract, and may be tuned.
  - **Why**: The middle of the cell is where `─` and `│` sit, so a drawn frame reads as the box-drawing frame it replaces, and an outline at the outer edge marks a node without crossing its content. The radius is what the prototype settled on.
  - **Alternatives considered**: Frames at the cell edge, which then cannot meet a title set into the top row.
- **Decision**: `round` on a box rounds its background with its frame.
  - **Why**: A square background behind a rounded frame shows its corners outside the frame. The prototype left the background square; this change does not copy that.
  - **Alternatives considered**: Rounding only the frame, as the prototype did.
- **Decision**: Padding is defined only on rows, columns, boxes and layers.
  - **Why**: Nothing else has children to inset, and the declarations then make `pad` on a text node a type error rather than a silent no-op.
  - **Alternatives considered**: Validating it on every node, as the prototype did, which accepts a member that means nothing.
- **Decision**: Rows, columns, boxes, layers, rules and grids stretch across their parent; text, images and the interactive nodes do not.
  - **Why**: The first group draws frames, backgrounds and lines that should reach the edge. A highlighted word should stay word-sized, and [Dialogs: Presentation](../specs/dialogs/index.md#presentation) requires a dialog's frame to fit its content.
  - **Alternatives considered**: An opt-in member such as `stretch`, which every plugin would set on nearly every container.
- **Decision**: A layer has no alignment or offset members: a child that does not stretch sits at the top-left.
  - **Why**: It is the smallest addition that allows overlays. A plugin aligns a child inside a layer with a row or column and `grow`, which already exist.
  - **Alternatives considered**: Offsets, which are the absolute positioning [UI: Constraints](../specs/ui/index.md#constraints) leaves out.
- **Decision**: Rules and a default outline are drawn in the `chrome` appearance.
  - **Why**: [Theming: Theme Variables](../specs/theming/index.md#theme-variables) names `chrome` for frame edges and dividers; a rule is a divider and an outline is a frame that takes no space.
  - **Alternatives considered**: A new variable, which would have no role the existing one lacks.

### Verification Gates

- The prototype never ran on the web. The web renderer is expected to draw rounded areas and thin lines as the desktop does, since both go through the same UI framework. The implementer MUST confirm it in the browser test harness, under WebGPU and under WebGL 2, by drawing the description above without error. If either backend cannot draw a rounded area or a line one pixel wide, stop and report to the maintainer instead of drawing differently on the web.

### Non-Goals

- The `console`, `chat` and `fxchat` demonstration plugins and the vendored chat bundle the prototype carried.
- Pointer input, which [0062](./0062-deliver-pointer-events.md) adds, and selection, which [0063](./0063-select-and-copy-text.md) adds.
- Text wrapping, scrolling containers, and alignment or offsets inside a layer.
- Dashed, double or thick lines, and a colour per edge of a frame.
- Drawing dialog frames or grids as shapes.

## Tasks

- [x] Vocabulary and layout in `tx-ui`
  - [x] Validate `rule`, `layer`, `round`, `outline` (a boolean or `#rrggbb`), and `pad`, `padX` and `padY` on the four container types, with a test that `outline: false`, `round: false` and `vertical: false` are accepted and draw what the absent member draws, and a test for each failure: wrong type, negative or fractional padding, a malformed outline colour
  - [x] Measure and place: padding added to the content size and inset from the edges and inside a box's frame; the rule's content size; a layer's placement of stretching, growing and content-sized children; the cross-axis stretch, with the existing layout tests updated; an explicit `width` or `height` winning over `grow`, the stretch and a layer's filling on its own axis, tested in a row, a column, a box and a layer
  - [x] Line glyphs in the cells of frames, square and rounded, and of rules, recorded as host-drawn apart from the character, with a test that a text node's `─` and `│` are not line glyphs; the frame on the box's background; the title painted as text over the frame, with the line stopping at its edges
  - [x] Clear a two-cell character whole when either half is painted over, by text, a line glyph, a background or a dialog, with tests covering its left half and its right half
  - [x] Shapes for frame lines, backgrounds, rules and outlines, with rounding at the corners of the whole area, square where a container's edge cuts them, outlines along a cut edge as well as the node's own, and resolved colours, asserted by tests for every node and member
  - [x] The cells each line is still shown through and each outline is hidden along, with tests of a layer whose later child draws text over an earlier box's frame and over a rule, a later background over an earlier one and over a line, a later background over an outline, a later text and image that leave an outline shown, an image in a layer before and after a box and a text node, which stays drawn over both while the cells beneath it keep their content, and a dialog over an image and an outline
- [x] Drawing in `tx-render`
  - [x] Draw the layers in the order [UI: Drawing](../specs/ui/index.md#drawing) lists, each line clipped to its cells, with no colour named in the renderer
  - [x] Keep one-cell and two-cell characters in separate runs, with a test
- [x] Both targets
  - [x] A browser scenario that draws a description using every new node and member, a layer whose later child hides an earlier frame and rule, a layer with an image before a box and a text node, and half a two-cell character painted over, under WebGPU and WebGL 2, and compares its cells and shapes with the desktop's
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `RuleNode`, `LayerNode`, `round`, `outline`, and the padding members on the container types
  - [x] Add the drawing region to the demonstration plugin's screen
  - [x] Describe the new nodes and members in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## References

- Spec: [UI](../specs/ui/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md), [0050-add-the-web-target](./0050-add-the-web-target.md), [0055-theme-the-application](./0055-theme-the-application.md)
