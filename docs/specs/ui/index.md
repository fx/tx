# UI

## Overview

A plugin does not draw. It returns a description of its whole screen — a tree of nodes measured in character cells — and the host draws that description, on every target, in a monospace grid. The host asks for a new description whenever something the plugin could have reacted to has happened, and delivers keys to the plugin as plain data.

This spec owns the screen contract, the description vocabulary common to every plugin, layout, keys, images, and what the user sees when a plugin fails. The interactive nodes are owned by [Dialogs](../dialogs/), the tabular nodes by [Grid](../grid/), and what a named appearance looks like by [Theming](../theming/).

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0049](../../changes/0049-render-the-ui-tree.md) plans the work; [Change 0061](../../changes/0061-draw-shapes-and-layers.md) plans rules, layers, rounding, outlines, padding, drawn frames and the cross-axis stretch. The prototype described in [Architecture: Background](../architecture/index.md#background) exercised text, rows, columns, boxes, images, keys, and the failure screen on Linux and in Chromium; the screen size, arguments, events, and focus routing below were not prototyped.

## Background

A plugin that could reach the renderer would be bound to its API and its version, and the renderer could never change or differ between platforms.

A description is plain data. It crosses the boundary between a plugin's isolate and the host as a value, so it works identically whether the plugin runs in an embedded engine or in a browser worker, and the renderer behind it can change without any plugin noticing. Because the vocabulary is small and regular, a description is also easy for a program to write, which is what makes it practical to create or change a screen while the application is running.

Measuring in cells rather than pixels keeps the terminal character of the interface: everything aligns to one grid, and a plugin never needs to know the font size, the display density, or the platform.

## Requirements

### Screens

```ts
type Screen = {
  /** Describe the whole screen for the space available. */
  view(size: Size): Node;
  /** A key the user pressed that no focused node consumed. */
  key?(key: Key): void;
  /** Something a node reported, such as a submitted selection. */
  event?(event: NodeEvent): void;
  /** Arguments this screen was opened with. Called before the first view. */
  open?(args: readonly string[]): void;
};

type Size = { readonly columns: number; readonly rows: number };

/** What an interactive node reports. The node's own spec owns `result`. */
type NodeEvent =
  | { readonly id: string; readonly type: "submit"; readonly result: unknown }
  | { readonly id: string; readonly type: "cancel" };
```

- A plugin offers a screen by calling `tx.mount` with an object of this shape, once, while its entry module is evaluating, per [Plugin System: Plugin Model](../plugin-system/index.md#plugin-model).
- `view` MUST return the description of the entire screen. The host MUST NOT keep any part of a previous description: what is on screen is exactly the latest description.
- `view` MUST be given the space available to the plugin, in cells.
- The host MUST ask for a new description after each of the following, and MUST NOT require the plugin to request one: the screen being opened; a key or event being delivered; an asynchronous result the plugin was waiting on being delivered; a call from another plugin being delivered to it, under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities); the available space changing; an image the description names becoming available.
- The host MAY ask for a description at any other time, and MAY ask more than once for the same state. `view` MUST therefore be free of side effects the user could observe; a plugin that changes its state in `view` has undefined presentation.
- When a screen is opened with arguments — from the command line or by its own command — `open` MUST be called with them before the first `view`. A screen with no `open` ignores arguments.
- A plugin whose screen is not being shown MUST NOT be asked for a description.

#### Scenario: The screen follows the plugin's state

- **GIVEN** a plugin showing a counter that its key handler increments
- **WHEN** the user presses a key
- **THEN** the handler runs, the host asks for a new description, and the screen shows the incremented value without the plugin having asked for a redraw

#### Scenario: An asynchronous result reaches the screen

- **GIVEN** a plugin that starts a network request from a key handler and stores the response when it arrives
- **WHEN** the response arrives with no further key pressed
- **THEN** the screen shows the response

#### Scenario: Resizing

- **GIVEN** a plugin that draws a line as wide as the space it is given
- **WHEN** the window is resized
- **THEN** `view` is called with the new size and the line spans the new width

### Description

```ts
type Node = TextNode | RowNode | ColNode | BoxNode | LayerNode | RuleNode | ImageNode
          | SelectNode | InputNode      // owned by Dialogs
          | GridNode | GridSelectNode;  // owned by Grid

/** A colour, written "#rrggbb". */
type Color = string;

type Style = {
  /** A named appearance. Owned by Theming. */
  variable?: ThemeVariable;
  /** Explicit colours, as #rrggbb. */
  fg?: Color;
  bg?: Color;
  bold?: boolean;
  /** Round the corners of what the node draws around itself. */
  round?: boolean;
  /** A line along the node's edge that takes no space: true, or its colour. */
  outline?: boolean | Color;
};

type Sizing = {
  /** Take the space left over along the parent's direction. */
  grow?: boolean;
  /** Fixed size, in cells: a whole number, zero or more. */
  width?: number;
  height?: number;
};

/** Space between a container's edge and its children, in cells. */
type Padding = {
  pad?: number;
  padX?: number;
  padY?: number;
};

type TextNode = Style & Sizing & { type: "text"; text: string };
type RowNode = Style & Sizing & Padding & { type: "row"; gap?: number; children: Node[] };
type ColNode = Style & Sizing & Padding & { type: "col"; gap?: number; children: Node[] };
type BoxNode = Style & Sizing & Padding & { type: "box"; title?: string; children: Node[] };
type LayerNode = Style & Sizing & Padding & { type: "layer"; children: Node[] };
type RuleNode = Style & Sizing & { type: "rule"; vertical?: boolean };
type ImageNode = Sizing & { type: "image"; width: number; height: number }
               & ({ svg: string } | { src: string });
```

- A description MUST be plain data: objects, arrays, strings, numbers and booleans. Functions, class instances, and cyclic structures are not descriptions.
- A description MUST be validated as a whole before any of it is drawn. A node of an unknown `type`, a missing required member, a member of the wrong type, a `width`, `height`, `gap`, `pad`, `padX` or `padY` that is not a whole number of cells, zero or more, or a colour that is not `#rrggbb` — in `fg`, `bg` or `outline` — MUST be a plugin failure under [Plugin System: Isolation](../plugin-system/index.md#isolation), reported with the path to the offending node. A partly valid description MUST NOT be partly drawn.
- A member the host does not define MUST be ignored, so a description written for a later `tx` degrades rather than fails where it can. A member is defined only on the node types whose type above includes it: `pad` on a text node is ignored, not validated.
- `text` draws its string in cells, left to right. A line break in the string starts a new line. Text MUST NOT be wrapped by the host, and MUST be cut off at the edge of the space it has.
- `row` places its children left to right and `col` places them top to bottom, separated by `gap` cells, zero when absent.
- `box` draws a frame one cell thick around its children, placed top to bottom, with `title` set into the top edge when present; the frame's line MUST NOT run behind the title. The frame is drawn in the `chrome` appearance unless the box sets its own, and on the box's own background when the box has one, so a box with a background is filled to its outer edge.
- `layer` places every child at its own top-left corner, one over another in order: a later child is drawn over an earlier one wherever it draws, and the earlier one shows wherever the later draws nothing. A child that stretches under [Cells and Layout](#cells-and-layout), or that sets `grow`, MUST be given the layer's whole space, less its padding; any other child takes the size of its content unless it sets its own. A layer's content size is the widest and the tallest of its children's.
- `rule` draws a straight line through the middle of its space: across it, one cell tall, or down it, one cell wide, when `vertical` is `true`. Its content size is one cell across the line and none along it, so its length is what its parent gives it: a rule in a column spans the column's width, and a vertical rule in a row spans the row's height. It is drawn in the `chrome` appearance unless it sets its own, as a box's frame is.
- `round` rounds the corners of what the node draws around itself: a box's frame, together with the box's background; the background of any other node, which is a pill when it is one row tall; and the node's outline.
- `outline` draws a line along the edges of the part of the node visible on screen. It takes no space, occupies no cell and changes no glyph: layout and the cells are as if it were absent. `true` draws it in the colour of the `chrome` appearance; a colour draws it in that colour.
- `pad` insets a row's, column's, box's or layer's children from its edges by that many cells on every side. `padX` sets the left and right inset and `padY` the top and bottom, each taking precedence over `pad` on its own axis. A box's padding is inside its frame. Padding MUST add twice its inset to the node's content size along each axis; a node with a fixed `width` or `height` keeps it, and its children are given what is left inside the padding.
- Explicit `fg`, `bg` and `bold` on a node MUST take precedence over its `variable`. A container's style is the default for its children; `round`, `outline` and the padding members apply only to the node that sets them.
- The vocabulary MAY grow. Removing a node type or a member, or changing what one means, is a breaking change to the plugin API.

#### Scenario: An invalid description is refused whole

- **GIVEN** a plugin whose description is valid except for one nested node of type `"tabel"`
- **WHEN** the host receives it
- **THEN** nothing of it is drawn, and the failure screen names the path to that node and its type

#### Scenario: Padding grows a container

- **GIVEN** a column whose first child is a row holding a box with `pad: 1` around a text node of 5 cells
- **WHEN** it is laid out
- **THEN** the box is 9 cells wide and 5 rows tall — the frame, one cell of padding on each side, and the text — and the text starts two cells right of and two rows below the box's top-left corner

#### Scenario: A layer draws one child over another

- **GIVEN** a layer holding a column with a background, then a text node `"badge"`
- **WHEN** it is laid out in a 20 by 3 space
- **THEN** the column fills all 20 by 3 cells, and `badge` is drawn over it in the top-left corner on the column's background

#### Scenario: An outline takes no space

- **GIVEN** two descriptions that differ only in that one gives a text node `outline: true`
- **WHEN** both are laid out in the same space
- **THEN** every cell is the same in both, and only the first draws a line around the text

### Drawing

- The host MUST draw a box's frame and a rule as continuous lines that run unbroken from cell to cell and meet at a frame's corners, and MUST draw a node's background as one continuous area over the cells it covers. Neither is drawn with characters of the font, so neither depends on the font's box-drawing glyphs or leaves a seam between cells.
- What is drawn MUST still be laid out in cells. Each cell a frame or a rule passes through MUST hold a line glyph: the box-drawing character for that part of the line — `─`, `│`, a corner, or a rounded corner (`╭`, `╮`, `╰`, `╯`) where the box sets `round`. A title set into a frame holds its own characters, not line glyphs. Tests, the same-layout requirement of [Cells and Layout](#cells-and-layout), and anything else that reads the screen as cells read these glyphs.
- The lines, areas and rounding drawn for a description MUST follow from its layout alone, so they are the same on every target for the same description and size.
- This section covers the frames of `box` nodes and rules. The frames of dialogs and the presentation of grids are drawn as [Dialogs: Presentation](../dialogs/index.md#presentation) and [Grid](../grid/) fix them.

#### Scenario: A rounded frame

- **GIVEN** a box with `round: true` and the title `logs`, 12 cells wide and 4 rows tall
- **WHEN** it is drawn
- **THEN** its corner cells hold `╭`, `╮`, `╰` and `╯`, its other edge cells hold `─` and `│` except where `logs` is set, the frame is drawn as one line with rounded corners, and that line does not run behind `logs`

#### Scenario: A rule spans its column

- **GIVEN** a column, laid out in a 30 by 5 space, holding a text node, a rule, and another text node
- **WHEN** it is drawn
- **THEN** the rule's row holds `─` in all 30 cells, and one unbroken line is drawn across them

### Cells and Layout

- Every size and position in a description MUST be in cells. One cell is the box of one character of the bundled monospace font; a plugin MUST NOT be able to learn or depend on its size in pixels.
- A node with a `width` or `height` MUST be given exactly that size along that direction, cut off if its parent has less.
- Along its parent's direction, a node with no size of its own takes the size of its content. Across its parent's direction, a row, column, box, layer, rule or grid node with no size of its own MUST be given the whole of the space its parent has across, so its frame, background or line reaches the parent's edge; any other node takes the size of its content. A box places its children top to bottom, so they stretch to its inner width; a layer places its children as [Description](#description) states. A node whose content size depends on the width it is given — a [Grid](../grid/) flow, for instance — is given the width its parent has left, and its own spec states how it uses it.
- Among the children of a row or column, those with `grow` MUST share equally the space left after the others are measured. Cells that do not divide evenly MUST go one each to the growing children in order, first to last.
- Content that does not fit the space it is given MUST be cut off at the edge of that space. It MUST NOT be drawn outside it, wrap, or push other nodes.
- The root node is given the whole available space.
- Layout MUST be the same on every target for the same description and size.
- Text MUST be measured by one function, the same for drawn text and for text a command prints, so columns line up wherever it appears:
  - Text is divided into extended grapheme clusters, as [Unicode Standard Annex #29](https://www.unicode.org/reports/tr29/) defines them, and each cluster occupies a whole number of cells, never part of one.
  - A cluster occupies the width [Unicode Standard Annex #11](https://www.unicode.org/reports/tr11/) gives it outside an East Asian context, together with the emoji sequence rules of [Unicode Technical Standard #51](https://www.unicode.org/reports/tr51/), and never more than two cells. A cluster of East Asian Wide or Fullwidth characters, an emoji presented as emoji, an emoji modifier sequence, a well-formed emoji ZWJ sequence, and a pair of regional indicators each occupy two cells. An East Asian Ambiguous character, and an emoji in text presentation, occupy one.
  - A combining mark, a zero-width joiner, a variation selector, and any other character of zero width occupy no cell of their own: they belong to the cluster before them. A cluster that measures zero cells, such as a combining mark at the start of a line, is not drawn.
  - A cluster that begins with a control character occupies no cell and is not drawn. A line break in `text` starts a new line instead; a tab is a control character like any other.
  - A two-cell cluster that does not fit whole before the edge of the space it is drawn in MUST NOT be drawn, not even in part.

#### Scenario: The same layout on both targets

- **GIVEN** one description of rows, columns and boxes and an available space of 80 by 24 cells
- **WHEN** it is drawn on the desktop and on the web
- **THEN** every node occupies the same cells on both

#### Scenario: Containers stretch across their parent

- **GIVEN** a column, laid out in a 40 by 10 space, holding a text node of 10 cells and a box holding a text node of 5 cells
- **WHEN** it is laid out
- **THEN** the text node is 10 cells wide, and the box's frame spans all 40 columns

### Keys

```ts
type Key = {
  /** The key's name: "a", "enter", "escape", "up", "space", "f1", ... */
  key: string;
  /** The character the key would type, when it types one. */
  char?: string;
  ctrl: boolean; alt: boolean; shift: boolean; meta: boolean;
};
```

- Every key the user presses while a plugin's screen is shown MUST be delivered to that plugin, except the keys [Architecture: Application Shell](../architecture/index.md#application-shell) reserves, which MUST NOT be.
- Key names and modifier reporting MUST be the same on every target for the same physical key press, so a plugin handles keys once.
- A description MAY mark one interactive node — a node type whose spec says it answers keys — with `focus: true`. A key MUST be offered first to that node. A key the node consumes MUST NOT also reach the screen's `key` handler; a key it does not consume MUST.
- More than one focused node in a description MUST be a plugin failure.
- With no focused node, every delivered key reaches `key`.
- Which keys an interactive node consumes, and what it reports through `event`, are owned by that node's spec. Every event MUST carry the `id` the plugin gave the node, so a screen with several can tell them apart.
- An interactive node's `id` MUST be a non-empty string, and no two interactive nodes in one description MAY share one. A description violating either is invalid.
- While a dialog a plugin asked for through `tx.select`, `tx.input` or `tx.grid.select` is open, it takes the keys, per [Dialogs: Dialog Forms](../dialogs/index.md#dialog-forms); a focused node in the description beneath it receives none.
- Keys MUST be delivered in the order pressed, and each MUST be answered — its handler run and the next description drawn — before the next is delivered.

#### Scenario: A focused node takes its keys first

- **GIVEN** a screen with a focused select node and a `key` handler
- **WHEN** the user presses Down and then a key the select does not use
- **THEN** the select moves its cursor and `key` is not called for Down, and `key` is called for the second key

### Images

- An image node MUST occupy exactly the `width` by `height` cells it declares, and MUST draw its picture scaled to fit inside that space with its proportions kept.
- `svg` supplies vector markup inline. It MUST be drawn without access to anything outside the markup itself: an external reference inside it MUST NOT be fetched.
- `src` names a file by a path relative to the plugin's entry. It MUST resolve inside the plugin's marketplace after symbolic links are resolved; an absolute path, a path with a scheme, or a path that leaves the marketplace MUST be refused, and MUST NOT be read or requested.
- PNG, JPEG, WebP, GIF and SVG files MUST be supported.
- Reading an asset needs no capability: a plugin may show the files that ship with it.
- An image that is still loading MUST leave its space empty, and MUST be drawn when it arrives. An image that cannot be loaded or decoded, or that exceeds the size bound, MUST show a placeholder in its space and MUST NOT be a plugin failure.
- Vector images SHOULD be drawn sharp at the size they occupy on screen.

#### Scenario: An asset outside the marketplace

- **GIVEN** a description with an image whose `src` is `../../secrets.png`
- **WHEN** it is drawn
- **THEN** nothing outside the marketplace is read, and the image's space shows the placeholder

### Failure Screen

- When a plugin fails, the host MUST replace that plugin's screen with a diagnostic that shows the plugin's name, the failure's message, and the source file and position when known.
- The diagnostic MUST be drawn by the host and MUST NOT depend on the failed plugin.
- The diagnostic MUST show how to reload the plugin and how to return to the home screen.
- A diagnostic MUST NOT include anything the plugin could not already see: no host paths outside the plugin's marketplace, and no environment values.

#### Scenario: An exception in view

- **GIVEN** a plugin whose `view` throws
- **WHEN** it is opened
- **THEN** the diagnostic shows the plugin's name, the exception's message, and the file and line it was thrown from, and the reload key retries

## Design

### Why the Host Asks, Rather Than the Plugin Pushing

The plugin holds state; the host decides when to look at it. A plugin never has to remember to redraw, cannot flood the host with frames, and cannot draw at a moment the host is not ready. The host knows every moment a plugin's state could have changed, because every such moment is a call the host made into the plugin or a result the host delivered.

### Why Whole Descriptions

Returning the whole screen each time means there is no stale state to reconcile and nothing for a plugin author — or a program writing a plugin — to keep in sync. Descriptions are small, and the host is free to draw only what changed.

### Why Host-Owned Interactive Nodes

A list with a filter, a cursor, a scrolling window and key hints is a lot of behavior to get right. Describing it as one node that the host animates and answers keys for gives every plugin the same behavior for free, keeps key latency out of the plugin's isolate, and leaves the plugin with only what it must decide: what to offer and what to do with the answer.

### Why Text Is Measured the Way Terminals Measure It

Plugins written for `tx` print through terminals as well as drawing on its own canvas, and [Grid](../grid/) aligns columns in both. The measure above is the one modern terminals and the `wcwidth` family of functions converge on — East Asian Width for wide characters, the emoji sequence rules for emoji, zero for combining marks — applied to whole grapheme clusters, so a character with its accents, or a family emoji, never splits across cells or puts the cursor between its parts. Capping a cluster at two cells keeps every glyph inside the box a terminal would give it. Ambiguous characters take one cell because `tx` draws outside an East Asian context and the bundled font draws them narrow. Controls draw nothing because a plugin cannot move the cursor; a tab has no tab stops to move to.

### Why Frames Are Drawn as Lines but Laid Out as Glyphs

A frame built from the font's box-drawing characters is only as good as the font: the characters leave gaps between cells at some sizes, their corners cannot be rounded, and a background drawn behind each run of text cannot be rounded either. Drawing frames, rules and backgrounds as shapes removes all three and lets a plugin draw an interface that does not look like text art. Keeping a line glyph in every cell a line passes through keeps the screen readable as cells: a test asserts a frame exactly as it asserts text, the two targets are compared cell for cell, and a selection can tell a frame from the text inside it.

### Why Containers Stretch Across Their Parent

A frame, a background or a rule that stops at its content's width rarely means anything; it is almost always meant to reach its parent's edge, and without the stretch every plugin computes that width itself from the size `view` was given. Text, images and interactive nodes keep their content size, because a highlighted word should stay word-sized and the interactive nodes' own specs fix how they fit their content. A node that sets its size across its parent keeps it, so the stretch is a default and never a constraint.

### Font

The prototype bundled DejaVu Sans Mono in regular and bold. Which font ships is a design choice; the requirement is that one does, and that a cell is the same shape everywhere.

## Constraints

- There is no scrolling container, no text wrapping, and no absolute positioning in 3.0.0. A plugin that shows more than fits must window its own content or use a node that has a viewport of its own.
- Pointer and touch input are not delivered to plugins, and text on screen cannot be selected with a pointer. Copying is by the `clipboard` capability.
- The interface is drawn on a GPU surface and exposes no accessibility tree. This is a known gap.
- Animation is not expressible: a description is static until the next one.
- Text entry is by key events; input methods that compose characters are not specified.

## Open Questions

- How are pointer and touch input delivered? At minimum, activating a row of an interactive node and pressing a described button; whether plugins receive pointer events at all is undecided. This gates any phone target.
- Should there be a scrolling container, and wrapped text?
- Should text on screen be selectable with a pointer, on the desktop and on the web?
- How is the interface made accessible to screen readers, given that it is drawn rather than composed of platform elements?
- Should a description be able to request animation, such as a spinner, without the plugin running a timer?
- Should vector images be drawn at the display's density rather than at the size their own markup states? The prototype needed markup about twice the on-screen size to stay sharp.
- Should a plugin be able to draw over the whole window, including where the host would show its own hints?

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [Dialogs](../dialogs/)
- [Grid](../grid/)
- [Theming](../theming/)
- [Change 0049: Render the UI Tree](../../changes/0049-render-the-ui-tree.md)
- [Change 0061: Draw Shapes and Layers](../../changes/0061-draw-shapes-and-layers.md)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0049-render-the-ui-tree](../../changes/0049-render-the-ui-tree.md) |
| 2026-12-12 | Decide how many cells a character occupies | [0049-render-the-ui-tree](../../changes/0049-render-the-ui-tree.md) |
| 2026-12-13 | Add `rule`, `layer`, `round`, `outline` and padding; draw frames, rules and backgrounds as shapes over line glyphs; stretch containers across their parent | [0061-draw-shapes-and-layers](../../changes/0061-draw-shapes-and-layers.md) |
