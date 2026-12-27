# 0113: Let a Background Hide Images

## Summary

A node with a background hides the images drawn before it in the cells it fills, as it already hides text, lines and outlines. The rest of a cut image stays where it is, and an image drawn after the background still shows. Implements the amended [UI: Drawing](../specs/ui/index.md#drawing) and [UI: Images](../specs/ui/index.md#images).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0061, 0072

## Motivation

- In a `layer`, a later child with a background covers earlier text, lines and outlines, but earlier images still show through it, because every image is drawn over the cells. A palette, a menu or a dialog a plugin draws itself cannot cover a picture.
- The plugin guide says that a later child hides an earlier one wherever it draws. Images are an exception it does not name there.
- The host cuts images away under its own dialogs by a separate rule, so the same overlay behaves differently depending on who draws it.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; the web target MUST be tested through the built bundle in a real browser engine.
- An image under a later background MUST be tested covered entirely, covered partly, and drawn after the background; and with text that has no background, in a container that has one, under a run of cells that has one, and under a dialog.
- That a cut picture has no gap, overlap or shift MUST be tested at several columns, widths and display scales, and in the pixels of a real browser.
- That covering a remote picture changes nothing about its request, its pixels or its share of the drawing budget MUST be tested.
- That a picture narrower than its cells is drawn whole, with what lies beneath it showing beside it, MUST be tested in the pixels of a real browser.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Drawing](../specs/ui/index.md#drawing) and [UI: Images](../specs/ui/index.md#images) own the behavior this change implements. What implementing them requires of this change:

- An image nothing covers MUST look as it did, except that its picture is now always fitted whole inside its cells: where they span a device pixel less than the area it was fitted into before, that area is a pixel narrower or shorter and the picture shrinks in proportion to fit it, and a picture narrower than its cells is no longer drawn at their full width with its bottom cut off.
- Which cells an image is shown in MUST be decided in `tx-ui`, so it is the same on the desktop and on the web.
- A dialog MUST hide images by the same rule as a background, and the separate cut MUST go.
- `docs/manual/plugins.md` MUST say what hides an image and what does not.

## Design

Each cell records when its background was last painted, which already decides where an outline shows. An image now records its place in the same order, and is shown in the cells of its visible area whose background is not newer. Those cells are kept as rectangles beside the visible area, which keeps its meaning and still decides loading, links and the drawing budget.

The renderer draws the whole picture once for each rectangle, always at the same position and size, through a clip that shows only that rectangle. Of a placeholder it draws only the rows and columns of the pattern in and next to the rectangle, so the work follows the cells shown. A cell is rarely a whole number of device pixels wide, so every cell edge is rounded once and every width is the difference of two edges. Two rectangles that share an edge, and a background that ends at it, then meet on the same pixel. Backgrounds and outlines therefore end at the rounded edge of their last cell, and the line of a frame, which runs through the middle of its cells, is placed from the same edges; each can end a device pixel from where it ended before. A picture is made for the rounded size of its cells, which can be a device pixel more than they span where they lie. There the area it is fitted into is a pixel narrower or shorter, and the picture shrinks in proportion, so all of it is inside its cells. Everywhere else it is drawn at the size it was made for. An image with no cell left to show adds nothing to draw.

### Decisions

- **Only a background hides an image.** Text covers no more than the strokes of its characters. Rejected: hiding the image under every cell a later node writes to, which would punch holes into a picture that has a caption over it.
- **Whole cells.** At a rounded corner of a later background the image is cut from the corner's whole cell. Rejected: cutting along the curve, which the clip of the UI framework cannot do.
- **A hidden image still counts as visible.** Covering it changes nothing about its request, its picture or its share of the drawing budget. Rejected: releasing them, after which closing a panel could start the request or the drawing again.
- **One rule for dialogs too.** A dialog paints a background into each of its cells, so the same test hides the images beneath it.
- **A spinner in a panel turns.** A spinner beneath an image does not ask for redraws. One in a cell the image is not shown in does.

### Non-Goals

- Giving pictures in a panel their share of the drawing budget before the pictures beneath it.
- Changing which click target or link takes a click.
- A new member of the plugin API.

## Tasks

- [x] The cells an image is shown in, for later backgrounds and dialogs, with tests in `tx-ui`
- [x] Cell edges rounded once, and cut pictures and placeholders drawn in place, with tests in `tx-render` and in the browser
- [x] The spec and the plugin guide

## Open Questions

None.

## References

- Specs: [UI: Drawing](../specs/ui/index.md#drawing), [UI: Images](../specs/ui/index.md#images)
- Related changes: [0061-draw-shapes-and-layers](./0061-draw-shapes-and-layers.md), [0072-show-remote-images](./0072-show-remote-images.md)
