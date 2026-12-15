# 0071: Size Images by Their Proportions

## Summary

Make an image's `width` and `height` optional. Given one, the host derives the other from the picture's proportions and the shape of a cell, which only the host knows; given neither, the image takes its picture's own size in cells, narrowed to the width its parent has. Until a picture's proportions are known, and when they never will be, the image counts as a square one cell's height on a side, and the host asks for a new description when they arrive. Proportions are remembered for the plugin's run and never told to the plugin. This applies to `svg`, to a local `src`, and to the remote images [0072](./0072-show-remote-images.md) adds. Implements the sizing rules of [UI: Images](../specs/ui/index.md#images), the optional members of `ImageNode` in [UI: Description](../specs/ui/index.md#description), and the proportions row of [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0049

## Motivation

- A plugin that shows a picture it did not make — a screenshot a program wrote, an avatar, a picture a message links to — must today give both `width` and `height`. Choosing the height to match the picture means reading the file's header in plugin code, and then converting pixels to cells, which needs the cell's size in pixels that a plugin cannot learn.
- Getting it wrong leaves the picture small in the middle of empty cells, because the host fits it inside the declared space with its proportions kept.
- The remote images of [0072](./0072-show-remote-images.md) are mostly pictures whose proportions the plugin cannot know before the host has fetched them.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Images](../specs/ui/index.md#images) and its scenarios, `ImageNode` in [UI: Description](../specs/ui/index.md#description), the request for a new description in [UI: Screens](../specs/ui/index.md#screens), and the proportions bound in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Validation in `tx-ui` MUST stop requiring `width` and `height` on an image node, and MUST still refuse either when it is not a whole number of cells, zero or more.
- Every sizing decision — the derived axis, the picture's own size in cells, narrowing to the parent's width, rounding, the square before proportions are known, ignoring `grow`, the stretch and a layer's filling, and remembering proportions within the bound — MUST be made in `tx-ui`'s layout, with no dependency on the UI framework, so it meets the coverage bar and is the same on both targets.
- The shell MUST give `tx-ui` the size of a cell in device-independent pixels, as it measures it from the bundled font, on both targets, and MUST report each picture's size in pixels — a raster picture's size as its file states it, a vector picture's size resolved as [UI: Images](../specs/ui/index.md#images) states — with its arrival. `tx-ui` MUST keep the proportions it is given per source, and tests MUST be able to give it any cell size and any picture size without a window.
- A vector picture's size MUST be resolved from its markup before it is rasterised, with the vector library the host already uses, whose resolution of an absent or percentage `width` or `height` — from the `viewBox`, or from the extent of what it draws when there is none — is the rule UI: Images states; tests MUST pin each case of that rule, so that a library upgrade that changes it fails them. The picture is then rasterised once at the size layout gives it, rather than once to learn its size and again to draw it.
- Every size the host derives or takes from a picture MUST be limited as UI: Images states before it is turned into cells, so that no picture's stated size or proportions can make a layout overflow.
- `plugins/api/tx.d.ts` MUST make `width` and `height` optional on `ImageNode`, in the same pull request as the host.
- The demonstration marketplace MUST show an image given only a width, one given only a height, one given neither, and one whose file is missing, beside each other.
- `docs/manual/plugins.md` MUST describe the three ways an image is sized, that a picture's own size is measured in device-independent pixels, the square before a picture loads and when it cannot, that `grow` and stretching do not size an image, that proportions are remembered, and that the plugin is not told a picture's size.

## Design

### Approach

The shell already loads each picture an image names and tells the session when it arrives, and the session already asks the plugin for a new description then. This change adds the picture's size in pixels to that arrival, keeps it in `tx-ui` as proportions per source, and lets layout consult them when it measures an image. The shell also gives `tx-ui` the cell's size in device-independent pixels once it has measured the font, so layout can turn a picture's proportions into cells. A source with no proportions yet measures as a square one cell's height on a side. Pictures are still loaded only for images with a visible part, so an image's first layout uses the square, and the arrival lays it out again.

### Decisions

- **Decision**: Given one axis, the other is derived from the picture's proportions and the cell's, to the nearest whole cell, a half rounding up, and at least one cell unless the given axis is zero.
  - **Why**: Only the host knows a cell's shape, so only the host can turn proportions into cells. Rounding to the nearest cell keeps the picture's empty margin under half a cell, which fitting it inside the cells with its proportions kept then centres. A picture never collapses to nothing while the plugin asked for a size along the other axis.
  - **Alternatives considered**: Rounding up, which always leaves a margin, up to a whole cell; rounding down, which can give a wide picture no rows; a separate ratio member the plugin sets, which needs the plugin to know the proportions this change exists so it need not know.
- **Decision**: A vector picture's size is resolved as the vector library the host renders with resolves it today: with a `viewBox`, its size when neither dimension is given, one given dimension — a length, or a percentage taken as a share of the `viewBox` on its axis — deriving the other from the `viewBox`'s proportions, and two given dimensions each a length or such a share; with no `viewBox`, the two lengths when both are lengths, and otherwise the extent of what the markup draws, on both axes, replacing even a length that was given, falling back to a provisional size — a percentage of 100 pixels, an absent dimension as 100 pixels — when what it draws does not reach beyond its origin both to the right and downward; a dimension that is not a length or a percentage counting as absent, a `viewBox` of zero or less as no `viewBox`, and a size of zero or less, provisional or resolved, showing the placeholder.
  - **Why**: Markup that gives only a `viewBox`, or a percentage, or no size at all is valid and common, and was drawn before this change because both axes were given; it must keep a size and proportions now that it may set them. Taking the rule the renderer already applies keeps what is drawn and what layout assumes the same picture, and changes nothing for an image that gives both axes. The `viewBox` is the markup's own statement of its proportions, which is what a browser uses for an SVG image with no size.
  - **Alternatives considered**: Refusing markup that states no length, which breaks valid images that worked; a fixed 100 by 100 for any markup without lengths, which ignores the `viewBox` proportions the author stated; the browser's 300 by 150 default for replaced elements, which no vector library here applies and would make layout and drawing disagree.
- **Decision**: A size the host derives or takes from a picture is no more than 8,192 device-independent pixels along either axis, measured in cells.
  - **Why**: A raster picture is bounded before it is decoded, but a vector picture's stated size and proportions are not: markup one pixel wide and a hundred million tall is valid. Without a limit, a derived axis could overflow layout's arithmetic or produce a node no screen could hold. 8,192 is the side the decoded bound already sets, so no picture's own size or derived axis exceeds what a raster picture may state; the picture is fitted inside, as always. A size the plugin gives itself is not limited, as before.
  - **Alternatives considered**: Refusing a vector picture whose stated size exceeds the bound, which breaks markup that states a large size but is drawn small; leaving the arithmetic to saturate, which bounds nothing that a test can state.
- **Decision**: Given neither axis, the image takes its picture's own size, one pixel of the picture counting as one device-independent pixel of the host's cells, to the nearest whole cell and at least one along each axis, narrowed to the width its parent has with the rows derived from that width.
  - **Why**: A browser shows an image it is given no size for at its own size, and a plugin author expects the same. Counting device-independent pixels makes the size the same on every display and on both targets, as layout must be. Narrowing to the parent's width stops a photograph from running off the screen, which is the one way the own size is commonly wrong; a tall picture is still cut off at the bottom, as any content that does not fit is.
  - **Alternatives considered**: Refusing an image with neither axis, which forces a guess on exactly the plugins that cannot make one; filling the parent's width, which blows a small icon up to the screen's width; a fixed default such as 16 cells wide, which is right for nothing in particular; counting device pixels, which gives a different layout on every display.
- **Decision**: Until a picture's proportions are known, and when they never will be, the image counts as a square whose side is one cell's height.
  - **Why**: Some size is needed for the first layout, and a picture that fails needs a space for its placeholder. A square is the least wrong guess for a picture nothing is known of; one cell's height on a side gives an image with neither axis a small but visible space, one row tall, rather than none. The layout settles once, when the proportions arrive.
  - **Alternatives considered**: Zero along the derived axis, which leaves a loading or failed picture with no space and its placeholder invisible; the full width of the parent, which makes every loading picture a large empty block; delaying the whole screen until every picture's size is known, which holds the screen on the slowest picture.
- **Decision**: The picture's size is not reported to the plugin.
  - **Why**: The maintainer preferred layout alone unless a plugin need is shown, and the need named — choosing a height without parsing the header — is met by layout. Reporting it would add an event every plugin must handle, a second description before the screen settles, and a way to work out the cell's size in pixels, which [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout) keeps from plugins.
  - **Alternatives considered**: An event carrying the picture's size, as `click` carries a count; a `tx.images.size(src)` call that resolves with it; both of which can be added later without breaking a plugin if a need appears.
- **Decision**: `grow`, the cross-axis stretch and a layer's filling do not size an image.
  - **Why**: An image's size comes from its picture. Stretched to a size its proportions do not fill, the picture would sit centred in empty cells, which is the problem this change removes. Until now both axes were always given, so neither rule ever applied to an image, and nothing that worked stops working.
  - **Alternatives considered**: Letting `grow` set the given axis and deriving the other from it, which gives an image in a row a height that depends on its siblings and can exceed the screen.
- **Decision**: Proportions are kept per source for the plugin's run, up to 4,096 sources, the least recently shown forgotten first.
  - **Why**: The picture itself is dropped once no image names it, and a screen that windows a long list brings images back into view constantly; without remembered proportions each would show as a square and jump. Proportions are two numbers per source, so thousands cost little, and a bound keeps a plugin that names endless sources from growing the table without end.
  - **Alternatives considered**: Keeping proportions only while the picture is kept, which makes windowed screens jump; keeping them without a bound.

### Non-Goals

- Telling the plugin a picture's size.
- Cropping a picture to fill its cells, or any fit other than inside the cells with the proportions kept.
- Remote images, which [0072](./0072-show-remote-images.md) adds.
- Drawing vector pictures at the display's density, which [UI: Open Questions](../specs/ui/index.md#open-questions) keeps open.

## Tasks

- [x] Sizing in `tx-ui`
  - [x] Make `width` and `height` optional on an image node, still refusing either when it is not a whole number of cells, zero or more; validation tests
  - [x] Take the cell's size in device-independent pixels from the shell, and each picture's size in pixels with its arrival; keep proportions per source within the bound, least recently shown forgotten first
  - [x] Measure an image with one axis, with both and with neither, narrowing to the parent's width, rounding to the nearest cell with halves up and at least one cell, the limit of 8,192 pixels on a derived or own size, the square before proportions are known and for a picture that fails, and no size from `grow`, the stretch or a layer's filling; layout tests for every UI: Images scenario with injected cell and picture sizes, including an image given zero cells, a picture wider than its parent, and the bound of remembered proportions
  - [x] Session tests that an arrival asks for one new description, that the plugin is called with nothing naming the picture, and that a remembered source is laid out at once when it comes back
- [x] The shell on both targets
  - [x] `tx-render`: give `tx-ui` the cell's size in device-independent pixels once the font is measured, on both targets; report a raster picture's stated size and a vector picture's resolved size with its arrival; resolve a vector picture's size from its markup before rasterising it at the size layout gives, with tests pinning each case of the rule and every row of the UI: Images table: both lengths; a `viewBox` alone; one length with a `viewBox`; one percentage with a `viewBox`; two percentages with a `viewBox`; one length and one percentage with a `viewBox`; a dimension that is neither, counting as absent; no size and no `viewBox`; one length and no `viewBox`, where what is drawn replaces the length; a `viewBox` of zero, counting as absent; markup that draws nothing, with no size and with one percentage; and a size of zero, and one below zero
  - [x] Browser scenarios under WebGPU and WebGL 2: an image with one axis, the other, and neither, before and after its picture loads, and a missing picture showing its placeholder over a square; the cells each occupies read through the page's probe
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `width` and `height` optional on `ImageNode`
  - [x] A demonstration screen showing an image with only a width, only a height, neither, and a missing file
  - [x] Describe image sizing in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None. Whether vector pictures are drawn at the display's density stays open in [UI: Open Questions](../specs/ui/index.md#open-questions), and this change does not depend on the answer.

## Shared Sections

This change rewrites the sizing bullets of [UI: Images](../specs/ui/index.md#images), changes `ImageNode` in [UI: Description](../specs/ui/index.md#description), adds a row to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), and adds rows to the changelogs of [UI](../specs/ui/) and [Plugin System](../specs/plugin-system/). [0069](./0069-open-links-on-nodes.md) adds `href` and `focus` to the same `ImageNode`, and [0072](./0072-show-remote-images.md) adds remote images to the same section; whichever lands later merges beside the earlier.

## References

- Spec: [UI: Images](../specs/ui/index.md#images), [UI: Cells and Layout](../specs/ui/index.md#cells-and-layout)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md), [0069-open-links-on-nodes](./0069-open-links-on-nodes.md), [0072-show-remote-images](./0072-show-remote-images.md)
