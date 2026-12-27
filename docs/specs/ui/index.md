# UI

## Overview

A plugin does not draw. It returns a description of its whole screen — a tree of nodes measured in character cells — and the host draws that description, on every target, in a monospace grid. The host asks for a new description whenever something the plugin could have reacted to has happened, and delivers keys, text the user pastes, and what the pointer does to the nodes that ask, to the plugin as plain data. A node can be a link, which the host opens in the user's browser, or for a mail address in their mail client, without running the plugin. The user can select and copy whatever is on screen.

This spec owns the screen contract, the description vocabulary common to every plugin, layout, animation, keys, paste, pointer input, links, selection and copying, images, and what the user sees when a plugin fails. The interactive nodes are owned by [Dialogs](../dialogs/), the tabular nodes by [Grid](../grid/), and what a named appearance looks like by [Theming](../theming/).

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0049](../../changes/0049-render-the-ui-tree.md) plans the work; [Change 0061](../../changes/0061-draw-shapes-and-layers.md) plans rules, layers, rounding, outlines, padding, drawn frames and the cross-axis stretch; [Change 0062](../../changes/0062-deliver-pointer-events.md) plans pointer input; [Change 0063](../../changes/0063-select-and-copy-text.md) plans selection and copying; [Change 0065](../../changes/0065-stream-fetch-responses.md) plans pacing a streamed response by drawing; [Change 0067](../../changes/0067-draw-a-spinner.md) plans the spinner; [Change 0068](../../changes/0068-paste-into-screens.md) plans pasting into a screen; [Change 0069](../../changes/0069-open-links-on-nodes.md) plans links; [Change 0071](../../changes/0071-size-images-by-their-proportions.md) plans sizing an image by its picture's proportions; [Change 0072](../../changes/0072-show-remote-images.md) plans remote images; [Change 0074](../../changes/0074-give-plugins-a-stop-notice.md) plans asking a plugin being stopped for no description; [Change 0083](../../changes/0083-deliver-the-mouse-wheel.md) plans the mouse wheel; [Change 0091](../../changes/0091-deliver-waiting-results-before-asking-again.md) plans delivering waiting results before asking for a description; [Change 0092](../../changes/0092-reuse-an-unchanged-view.md) plans reusing an unchanged description; [Change 0112](../../changes/0112-turn-off-the-hover-highlight.md) lets a click target turn its hover highlight off; and [Change 0113](../../changes/0113-let-a-background-hide-images.md) lets a later background hide the images beneath it. The prototype described in [Architecture: Background](../architecture/index.md#background) exercised text, rows, columns, boxes, images, keys, and the failure screen on Linux and in Chromium; the screen size, arguments, events, and focus routing below were not prototyped.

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
  /** Text the user pasted that no open dialog or focused node consumed. Owned by Paste below. */
  paste?(text: string): void;
  /** Arguments this screen was opened with. Called before the first view. */
  open?(args: readonly string[]): void;
};

type Size = { readonly columns: number; readonly rows: number };

/** What an interactive node reports, or what the pointer did to a node
    that asked. The node's own spec owns `result`; Pointer Input owns the rest. */
type NodeEvent =
  | { readonly id: string; readonly type: "submit"; readonly result: unknown }
  | { readonly id: string; readonly type: "cancel" }
  | { readonly id: string; readonly type: "click"; readonly count: number }
  | { readonly id: string; readonly type: "enter" }
  | { readonly id: string; readonly type: "leave" }
  /** `rows` is a whole number, never zero: positive towards the end of the content. */
  | { readonly id: string; readonly type: "wheel"; readonly rows: number };
```

- A plugin offers a screen by calling `tx.mount` with an object of this shape, once, while its entry module is evaluating, per [Plugin System: Plugin Model](../plugin-system/index.md#plugin-model).
- `view` MUST return the description of the entire screen. What is on screen is exactly the latest description. The host MUST NOT keep any part of a previous description, except a whole one that cannot have changed, under the next requirement.
- When `view` returns the very object that gave the previous description, and that object was frozen throughout when the host read it, the host MUST take the previous description as the latest one without reading the object's members again. An object is frozen throughout when it and every object and array in it are frozen, and every member and element the host reads from them is a value they hold themselves, neither an accessor nor a hole in an array. A proxy is what it reports itself to be, because the language holds it to that, so one that reports itself frozen counts as frozen, revoking it afterwards does not end the reuse, and one that throws when asked does not count as frozen. A promise that has already settled with such an object counts as the object. The host MUST read any other object in full, whether it is the same object without being frozen throughout, or a different one that is equal. The host MUST NOT freeze what `view` returned, nor keep it from being collected. This holds on every target.
- Reusing a description MUST NOT be visible. The host MUST still call `view` whenever it asks for a description, and MUST still give `view` the current space. A spinner, an interactive node, a dialog, a picture that arrives, a change of the available space and a change of the cell's shape MUST reach the screen as they would had the object been read again. When only an asynchronous result asked for a description that is reused, the description holds no spinner and no interactive node, no dialog is open or has closed since the last frame, and nothing else waits to be handed over with a frame, such as an address to open, text to copy or a chunk of a paced stream, the host MUST NOT draw a frame for it. Nor MUST it draw one for a wake-up that delivers nothing, or for a wait that ends before anything is due, when the frame on screen is unchanged and nothing waits to be handed over with one. A key, a paste or a pointer event MUST be answered even when nothing changed.
- `view` MUST be given the space available to the plugin, in cells.
- The host MUST ask for a new description after each of the following, and MUST NOT require the plugin to request one: the screen being opened; a key, a paste or an event being delivered; an asynchronous result the plugin was waiting on being delivered; a call from another plugin being delivered to it, under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities); the available space changing; an image the description names becoming available. After an asynchronous result, the host MAY first handle what is already waiting, under the two requirements that follow.
- Asynchronous results that are already waiting when the host is about to ask for a description only because of a result MUST be delivered first, and followed by one description. Other messages waiting among them MUST NOT end this, and MUST keep their order. The host MUST NOT wait for results that are not yet there. It MUST ask for the description as soon as nothing is waiting, and otherwise, unless input is found waiting, which goes first, once 16 milliseconds have passed since just before the first delivery not yet described, plus the round of delivery or the message being handled then and at most another 16 milliseconds of looking through what is waiting, so a steady stream of results still shows its progress. No result is dropped, and results MUST NOT change their order.
- A key, a paste or a pointer event that the host finds already waiting when it is about to ask for a description only because of a result MUST be handled before that description, even after those 16 milliseconds, with the messages queued ahead of it keeping their place. It is judged against the description still on screen, except that a dialog a delivered result has asked for is open at once and takes the input, and the frame that answers it MUST show the results delivered before it. A handler, a `view` or a round of delivery already running when the input arrives is finished first. A result delivered after the plugin has answered an input MUST NOT hold that answer back: it is described after the answer has been sent. Nor MUST a later result, or a dialog that settles meanwhile, hold back a description that anything other than a result asked for, such as a resize: that description MUST be sent before the next input is handled, so input is judged against a description that has been sent. Results already there when the first screen opens MAY be delivered before its first frame.
- Chunks of a streamed response, under [Plugin System: Streamed Responses](../plugin-system/index.md#streamed-responses), that arrive for a plugin while the description that followed its previous delivery has not yet been drawn MUST be held, and then delivered together and followed by one description, so a stream asks for at most one description per frame drawn. Chunks delivered before the description that is to show them has been asked for are results like any other, and more chunks already waiting MAY be delivered after them: holding starts with that description. Holding chunks MUST NOT hold back a key, a paste or a pointer event.
- The host learns that an asynchronous result is ready for delivery through a wake-up, one for each. A run of wake-ups queued directly behind one another while the host is busy MUST be answered as one: one round of delivering every result ready by then, and at most one frame, not one frame for each. That frame follows the requirements above on what is already waiting. Combining them MUST NOT move, drop or combine any other message the host has queued — a key, a paste, a pointer event, a change of the available space, a frame's acknowledgement or a picture's arrival — and MUST NOT combine wake-ups on either side of one. This holds on every target.
- The host MAY ask for a description at any other time, and MAY ask more than once for the same state. `view` MUST therefore be free of side effects the user could observe; a plugin that changes its state in `view` has undefined presentation.
- When a screen is opened with arguments — from the command line, by its own command, or by a web address under [Architecture: Web Target](../architecture/index.md#web-target) — `open` MUST be called with them before the first `view`. A screen with no `open` ignores arguments.
- A plugin whose screen is not being shown MUST NOT be asked for a description.
- A plugin being stopped, under [Plugin System: Stopping](../plugin-system/index.md#stopping), MUST NOT be asked for a description either, whatever is delivered to it meanwhile; its screen keeps the last description drawn until the stop has finished, under Plugin System: Stopping. Because nothing is drawn for it, the chunks of a streamed response that arrive for it MUST NOT be held for a description to be drawn: they are delivered as they arrive, as for a plugin whose screen is not shown.

#### Scenario: The screen follows the plugin's state

- **GIVEN** a plugin showing a counter that its key handler increments
- **WHEN** the user presses a key
- **THEN** the handler runs, the host asks for a new description, and the screen shows the incremented value without the plugin having asked for a redraw

#### Scenario: An asynchronous result reaches the screen

- **GIVEN** a plugin that starts a network request from a key handler and stores the response when it arrives
- **WHEN** the response arrives with no further key pressed
- **THEN** the screen shows the response

#### Scenario: A fast stream asks for one description per frame

- **GIVEN** a plugin showing a streamed body, fifty chunks of which arrive while one of its descriptions is being drawn
- **WHEN** that description has been drawn
- **THEN** the plugin receives all fifty chunks, and one description follows them

#### Scenario: A run of wake-ups is one round of delivery

- **GIVEN** a plugin for which forty results become ready while it answers a key, each queuing a wake-up, and a second key pressed after them
- **WHEN** the first key's description has been drawn
- **THEN** the forty results are delivered in one round, the second key is delivered next, and one frame shows the results and answers the key

#### Scenario: A burst of results costs one description

- **GIVEN** a plugin for which several results are waiting, with a frame's acknowledgement queued between them, and which takes less than 16 milliseconds to receive them all
- **WHEN** the host delivers the first of them
- **THEN** the others are delivered too, and one description follows them all

#### Scenario: A steady stream of results shows its progress

- **GIVEN** a plugin that takes 4 milliseconds for each result, and for which another result is waiting after every delivery
- **GIVEN** no input is waiting, and looking through what is waiting takes no time
- **WHEN** results keep arriving
- **THEN** a description is asked for after every four results, 16 milliseconds after the first of them began to be delivered

#### Scenario: A key pressed during a burst goes first

- **GIVEN** a plugin for which results are waiting, and a key pressed behind them
- **WHEN** the host has delivered the results ahead of the key
- **THEN** the key is delivered before any description is asked for, and one frame shows the results and answers the key

#### Scenario: Polling with nothing new

- **GIVEN** a plugin that sleeps in a loop, and whose `view` returns the object it returned before, frozen throughout
- **WHEN** a sleep ends
- **THEN** `view` is called, the object's members are not read again, and no frame is drawn

#### Scenario: A kept object that can still change

- **GIVEN** a plugin that keeps one tree, freezes only its root, and adds a line to its `children` for each key
- **WHEN** the user presses a key
- **THEN** the object is read again and the screen shows the new line

#### Scenario: Resizing an unchanged screen

- **GIVEN** a plugin whose `view` returns the same object, frozen throughout, whatever space it is given
- **WHEN** the window is resized
- **THEN** `view` is called with the new size, and the description is laid out in the new space

#### Scenario: Resizing

- **GIVEN** a plugin that draws a line as wide as the space it is given
- **WHEN** the window is resized
- **THEN** `view` is called with the new size and the line spans the new width

### Description

```ts
type Node = TextNode | RowNode | ColNode | BoxNode | LayerNode | RuleNode | SpinnerNode | ImageNode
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
  /** Round the corners of what the node draws around itself, when true. */
  round?: boolean;
  /** A line along the node's edge that takes no space: true, or its colour; false for none. */
  outline?: boolean | Color;
  /** Report a click on the node as an event with this id. */
  click?: string;
  /** When false, no hover highlight is drawn while this is the topmost click target under the pointer. */
  highlight?: boolean;
  /** Report the pointer entering and leaving the node as events with this id. */
  hover?: string;
  /** Report the mouse wheel turning over the node as events with this id. */
  wheel?: string;
  /** Make the node a link to this address, which the host opens. Owned by Links below. */
  href?: string;
  /** Take keys first, as the focused link. Only with href; owned by Links below. */
  focus?: boolean;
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
type SpinnerNode = Style & Sizing & { type: "spinner" };
type ImageNode = Sizing & {
  type: "image";
  /** When false, no hover highlight is drawn while the image is a link and the topmost click target under the pointer. */
  highlight?: boolean;
  /** Make the image a link to this address, as on Style. Owned by Links below. */
  href?: string;
  /** Take keys first, as the focused link. Only with href; owned by Links below. */
  focus?: boolean;
} & ({ svg: string } | { src: string });
```

- A description MUST be plain data: objects, arrays, strings, numbers and booleans. Functions, class instances, and cyclic structures are not descriptions.
- A description MUST be validated as a whole before any of it is drawn. A node of an unknown `type`, a missing required member, a member of the wrong type, a `width`, `height`, `gap`, `pad`, `padX` or `padY` that is not a whole number of cells, zero or more, a colour in `fg` or `bg` that is not `#rrggbb`, an `outline` that is neither a boolean nor a `#rrggbb` colour, a `click`, `hover` or `wheel` that is not a non-empty string, an `href` that is not an address the host accepts under [Links](#links), or, on a node whose type takes `Style` and on an image node, a `highlight` that is not a boolean, or a `focus` that is not a boolean or that is `true` without an `href`, MUST be a plugin failure under [Plugin System: Isolation](../plugin-system/index.md#isolation), reported with the path to the offending node. A partly valid description MUST NOT be partly drawn.
- A member the host does not define MUST be ignored, so a description written for a later `tx` degrades rather than fails where it can. A member is defined only on the node types whose type above includes it: `pad` on a text node is ignored, not validated.
- `text` draws its string in cells, left to right. A line break in the string starts a new line. Text MUST NOT be wrapped by the host, and MUST be cut off at the edge of the space it has.
- `row` places its children left to right and `col` places them top to bottom, separated by `gap` cells, zero when absent.
- `box` draws a frame one cell thick around its children, placed top to bottom, with `title` set into the top edge when present; the frame's line MUST NOT run behind the title. The frame is drawn in the `chrome` appearance unless the box sets its own, and on the box's own background when the box has one, so a box with a background is filled to its outer edge.
- `layer` places every child at its own top-left corner, one over another in order: a later child is drawn over an earlier one wherever it paints, and the earlier one shows wherever the later paints nothing, as [Drawing](#drawing) states. Images and outlines are drawn in layers above the cells, under the same section; a later child hides them in the cells where it paints a background, and text without one leaves them shown. A child that stretches under [Cells and Layout](#cells-and-layout), or that sets `grow`, MUST be given the layer's whole space, less its padding, along every axis on which it sets no `width` or `height`; along an axis on which it sets one, that size wins. Any other child takes the size of its content on every axis it does not size itself. A layer's content size is the widest and the tallest of its children's.
- `rule` draws a straight line through the middle of its space: across it, one cell tall, when `vertical` is absent or `false`, or down it, one cell wide, when `vertical` is `true`. Its content size is one cell across the line and none along it, so its length is what its parent gives it: a rule in a column spans the column's width, and a vertical rule in a row spans the row's height. It is drawn in the `chrome` appearance unless it sets its own, as a box's frame is.
- `spinner` shows the activity indicator in one cell, which the host turns without running the plugin, as [Animation](#animation) states. Its content size is one cell by one, and its glyph is drawn in the appearance its style gives it, as text is.
- `round: true` rounds the corners of what the node draws around itself; `false`, like an absent `round`, rounds nothing. It rounds a box's frame, together with the box's background; the background of any other node, which is a pill when it is one row tall; the node's outline; and, for a click target, the hover highlight drawn over it under [Pointer Input](#pointer-input).
- `outline` draws a line along the edges of the part of the node visible on screen. It takes no space, occupies no cell and changes no glyph: layout and the cells are as if it were absent. `true` draws it in the colour of the `chrome` appearance; a colour draws it in that colour; `false`, like an absent `outline`, draws none.
- `pad` insets a row's, column's, box's or layer's children from its edges by that many cells on every side. `padX` sets the left and right inset and `padY` the top and bottom, each taking precedence over `pad` on its own axis. A box's padding is inside its frame. Padding MUST add twice its inset to the node's content size along each axis; a node with a fixed `width` or `height` keeps it, and its children are given what is left inside the padding.
- Explicit `fg`, `bg` and `bold` on a node MUST take precedence over its `variable`. A container's style is the default for its children; `round`, `outline`, `click`, `highlight`, `hover`, `wheel`, `href`, `focus` and the padding members apply only to the node that sets them.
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

- In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), nothing is drawn: no line, background, picture, placeholder, outline or highlight. The cells are still composed as this section and [Cells and Layout](#cells-and-layout) state, and they are what the driver reads, so every rule here about what a cell holds applies, and every rule about what is drawn over the cells does not.
- The host MUST draw a box's frame and a rule as continuous lines that run unbroken from cell to cell and meet at a frame's corners, and MUST draw a node's background as one continuous area over the cells it covers. Neither is drawn with characters of the font, so neither depends on the font's box-drawing glyphs or leaves a seam between cells.
- What is drawn MUST still be laid out in cells. Each cell a frame or a rule passes through MUST hold a line glyph: the box-drawing character for that part of the line — `─`, `│`, a corner, or a rounded corner (`╭`, `╮`, `╰`, `╯`) where the box sets `round`. A title set into a frame holds its own characters, not line glyphs. A cell MUST record whether it holds a line glyph the host drew or a character a text node supplied: a `─` or `│` in a plugin's text is text, never a line glyph, though it is the same character. Tests, the same-layout requirement of [Cells and Layout](#cells-and-layout), and anything else that reads the screen as cells read these glyphs.
- Nodes MUST be painted into the cells in the order of the description: a container before its children, and children in order. Each cell holds a background and at most one content — a character of text, one of the two cells of a two-cell character, a line glyph, or a spinner's glyph — and keeps whatever was painted into it last:
  - A node with a background of its own paints that background into every cell of its visible area and clears their content.
  - Text paints its characters into their cells and leaves their backgrounds. A frame's title is text.
  - A frame or a rule paints its line glyphs into their cells and leaves their backgrounds.
  - A spinner paints its glyph into its cell and leaves its background.
  - Painting a cell's content, or clearing it with a background, MUST clear a two-cell character whole when the cell held either half of it: the other cell becomes blank and keeps its background. A two-cell character is never shown in part.
  - Nothing is painted outside a node's visible area, which ends at the edges of its containers and of the screen. A two-cell character that does not fit whole is not painted, as [Cells and Layout](#cells-and-layout) states.
- A dialog drawn over a plugin's screen under [Dialogs: Dialog Forms](../dialogs/index.md#dialog-forms) MUST be painted into the cells after the whole description, and every cell it draws in takes the dialog's background and character.
- The screen MUST be composed in these layers, each drawn over the ones before it, the same on every target:
  1. The canvas: the theme's background.
  2. Backgrounds, in paint order, each as one area over its node's visible area, so a later background covers an earlier one. Outside a rounded corner, what lay beneath the node shows.
  3. Lines and characters: each line the host drew, shown only through the cells whose content is still its line glyph, each character in its cell or cells, and each spinner's glyph in its cell as it stands at that moment. A later node therefore hides an earlier line wherever it paints a character, a line glyph or a background of its own, and the line stops at the edges of a title set into its frame.
  4. Images, in paint order, each over the visible part of its area, except the cells into which a node painted after it painted a background of its own: its picture, fitted inside its area as [Images](#images) states, or its placeholder, is clipped to the other cells and drawn over every background, line and character in them. Those show where the picture is transparent, and in the margins it leaves where it is narrower or shorter than its area. A character or a line without a background of its own does not hide an image, whatever its place in the description. A cell is left out whole, also where the later background is rounded at a corner. What is left of a cut picture or placeholder MUST stay at the place and size it has when nothing cuts it, with no gap where it is cut. While an image is still loading, nothing is drawn for it, as [Images](#images) states. An image paints no cell: the cells beneath it keep what was painted into them, and that is what tests and copying read.
  5. Outlines, in paint order, each along the edges of its node's visible area — along an edge a container cuts as well as along the node's own — except along cells into which a node painted after the outline's node painted a background of its own. Characters, lines and images do not hide an outline.
  6. A dialog drawn over the screen: its cells, as painted, over everything of the screen beneath them. It paints a background into each of its cells after the whole description, so images and outlines are not drawn there.
  7. The hover highlight, where [Pointer Input](#pointer-input) has one drawn, and then the selection highlight, under [Selection and Copying](#selection-and-copying). Each is laid over everything beneath it, characters and images included, as [Theming: Highlights](../theming/index.md#highlights) states, and only over visible cells: the hover highlight over its target's visible area, the selection over the selected cells.
  8. The address lines, under [Links](#links): their characters on the theme's background, over everything beneath them, the highlights included. They paint no cell and take no pointer input.
- Whatever `round` rounds — a frame, a background, an outline or a hover highlight — MUST be rounded at the corners of its node's whole area. A corner that a container's edge cuts off is not drawn, so where a container cuts a rounded node, the cut edge meets the node's own edges square.
- The approval screen and every diagnostic are whole screens of their own, composed the same way.
- The lines, areas, rounding, layers and what hides them MUST follow from the description's layout alone, so they are the same on every target for the same description and size.
- This section covers the frames of `box` nodes and rules. The frames of dialogs and the presentation of grids are drawn as [Dialogs: Presentation](../dialogs/index.md#presentation) and [Grid](../grid/) fix them.

#### Scenario: A rounded frame

- **GIVEN** a box with `round: true` and the title `logs`, 12 cells wide and 4 rows tall
- **WHEN** it is drawn
- **THEN** its corner cells hold `╭`, `╮`, `╰` and `╯`, its other edge cells hold `─` and `│` except where `logs` is set, the frame is drawn as one line with rounded corners, and that line does not run behind `logs`

#### Scenario: A rule spans its column

- **GIVEN** a column, laid out in a 30 by 5 space, holding a text node, a rule, and another text node
- **WHEN** it is drawn
- **THEN** the rule's row holds `─` in all 30 cells, and one unbroken line is drawn across them

#### Scenario: An image stays on top

- **GIVEN** a layer, laid out in a 20 by 4 space, holding a box, an image of 6 by 2 cells, and then a text node `over`
- **WHEN** it is drawn after the image has loaded
- **THEN** the image is drawn over its 6 by 2 cells — over the box's frame, and over `over` though `over` comes later — and the frame shows outside them; the cells beneath the image hold `over` in the first four cells of the top row, `─` in the next two, `│` in the first cell of the second row, and blanks in the rest

#### Scenario: A later background hides an image

- **GIVEN** a layer, laid out in a 20 by 6 space, holding an image of 6 by 3 cells, and then a column with a background that fills the layer and holds an image of 3 by 2 cells
- **WHEN** it is drawn after both images have loaded
- **THEN** nothing of the first image is drawn, and the second is drawn over the column's background

#### Scenario: A later background cuts an image

- **GIVEN** a layer, laid out in a 20 by 6 space, holding an image of 6 by 4 cells, and then a column of 2 by 2 cells with a background
- **WHEN** it is drawn after the image has loaded, and again once the plugin's next description no longer holds the column
- **THEN** the first time, the picture, fitted inside the image's 6 by 4 cells, is clipped to all of them but the four in the top-left corner, which show the column's background; the second time, the whole picture is drawn, at the same place and size

#### Scenario: Half a wide character is never shown

- **GIVEN** two layers, each laid out in a 10 by 1 space and holding a text node `中文` and then something over its left half or its right half: in the first, a text node `x`; in the second, a row with `padX: 1` holding a text node `y`
- **WHEN** both are drawn, and the user selects the first two cells of each and copies them
- **THEN** the first shows `x`, a blank, and `文` whole; the second shows a blank, `y`, and `文` whole; `中` is drawn in neither; and the copies hold `x` and ` y`

#### Scenario: A later child hides an earlier line

- **GIVEN** a layer, laid out in a 20 by 3 space, holding a box with no background, then a column holding a text node `note` and a rule
- **WHEN** it is drawn
- **THEN** the first four cells of the top row hold `note` and the box's frame is not drawn through them; the middle row holds `─` in all 20 cells, where the box's sides were too, and only the rule's line is drawn there; and the box's frame shows in the rest of the top row and in the bottom row

### Animation

A description is static until the next one, with one exception: the spinner, which the host animates.

- A spinner MUST show, in its cell, one of the glyphs `◐`, `◓`, `◑` and `◒`, advancing to the next every 125 milliseconds, in that order and then from the first again.
- Every spinner on screen MUST show the same glyph at the same moment, chosen by the host's clock and not by when its description was drawn, so a spinner keeps turning however often the description that holds it is replaced. Which glyph is shown MUST follow from the clock alone, so a test that sets the clock reads a known glyph, the same on both targets.
- Turning a spinner MUST NOT run the plugin and MUST NOT ask for a description. Nothing changes on screen but the spinner's glyph.
- While no spinner is on screen — none in the description, or every one cut off entirely by its containers or the edge of the screen — nothing MUST be redrawn on a timer on a spinner's account.
- A spinner MUST NOT delay input: a key or pointer event is answered, and its description drawn, in the very next frame, whatever the spinner's phase.
- A spinner's cell MUST record that the host drew its glyph, as a cell does for a line glyph under [Drawing](#drawing): a `◐` in a plugin's text is text.
- A spinner is drawn only while its plugin's screen is drawn, and stops with it; on the approval screen and in a diagnostic there is none.

#### Scenario: A spinner turns while the plugin waits

- **GIVEN** a plugin awaiting a network response, whose screen shows a spinner beside the text `loading`
- **WHEN** 500 milliseconds pass on the host's clock with nothing delivered
- **THEN** the spinner's cell has held each of `◐`, `◓`, `◑` and `◒`, one after another in that cyclic order, `loading` is unchanged, and the plugin was not run and asked for no description

#### Scenario: A spinner keeps its phase across descriptions

- **GIVEN** a screen holding a spinner, whose plugin answers every key with a new description
- **WHEN** the user presses a key every 50 milliseconds while 250 milliseconds pass on the host's clock
- **THEN** the spinner has advanced two glyphs, exactly as one on a screen whose description never changed

#### Scenario: No spinner, no timer

- **GIVEN** a screen whose description held a spinner and is replaced by one that holds none
- **WHEN** no input arrives for one second
- **THEN** nothing is redrawn and the plugin is not run

### Cells and Layout

- Every size and position in a description MUST be in cells. One cell is the box of one character of the bundled monospace font; a plugin MUST NOT be able to learn or depend on its size in pixels.
- A node with a `width` or `height` MUST be given exactly that size along that direction, cut off if its parent has less. An explicit size wins on its own axis over everything else that would size the node there: over `grow`, over the cross-axis stretch below, and over a layer's filling. Those apply only on an axis the node does not size itself.
- Along its parent's direction, a node that sets no size on that axis and does not grow takes the size of its content. Across its parent's direction, a row, column, box, layer, rule or grid node that sets no size on that axis — no `height` in a row, no `width` in a column or a box — MUST be given the whole of the space its parent has across, so its frame, background or line reaches the parent's edge; any other node takes the size of its content. A box places its children top to bottom, so they stretch to its inner width; a layer places its children as [Description](#description) states. A node whose content size depends on the width it is given — a [Grid](../grid/) flow, for instance — is given the width its parent has left, and its own spec states how it uses it.
- Among the children of a row or column, those with `grow` and no fixed size along the parent's direction MUST share equally the space left after the others are measured. Cells that do not divide evenly MUST go one each to the growing children in order, first to last.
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

- Every key the user presses while a plugin's screen is shown MUST be delivered to that plugin, except the keys [Architecture: Application Shell](../architecture/index.md#application-shell) reserves, which MUST NOT be, and the paste shortcuts, which are pastes under [Paste](#paste) and are not delivered as keys.
- Key names and modifier reporting MUST be the same on every target for the same physical key press, so a plugin handles keys once.
- A description MAY mark one interactive node — a node type whose spec says it answers keys — or one link under [Links](#links) with `focus: true`. A key MUST be offered first to that node. A key the node consumes MUST NOT also reach the screen's `key` handler; a key it does not consume MUST.
- More than one focused node in a description MUST be a plugin failure.
- With no focused node, every delivered key reaches `key`.
- Which keys an interactive node consumes, and what it reports through `event`, are owned by that node's spec. Every event MUST carry the `id` the plugin gave the node, so a screen with several can tell them apart.
- An interactive node's `id` MUST be a non-empty string, and no two interactive nodes in one description MAY share one. A description violating either is invalid.
- While a dialog a plugin asked for through `tx.select`, `tx.input` or `tx.grid.select` is open, it takes the keys, per [Dialogs: Dialog Forms](../dialogs/index.md#dialog-forms); a focused node in the description beneath it receives none.
- Keys MUST be delivered in the order pressed, and each MUST be answered — its handler run and the next description drawn — before the next is delivered.
- Ctrl+Shift+C is one of the reserved keys, on every target and whether or not anything is selected; it copies the selection under [Selection and Copying](#selection-and-copying) wherever the host receives it. On the web a browser may take it for a command of its own before the page receives it, which [Architecture: Reserved Keys](../architecture/index.md#reserved-keys) records as the maintainer's documented exception. Ctrl+C without Shift is an ordinary key and reaches the plugin.

#### Scenario: A focused node takes its keys first

- **GIVEN** a screen with a focused select node and a `key` handler
- **WHEN** the user presses Down and then a key the select does not use
- **THEN** the select moves its cursor and `key` is not called for Down, and `key` is called for the second key

### Paste

The user pastes text into a screen as into any text field: with a paste shortcut, or on the web from the browser's own menu. Pasting belongs to the user and the host, as copying does; a plugin is handed the text the user chose to paste, and nothing else of the clipboard.

- The paste shortcuts MUST be Ctrl+V, Ctrl+Shift+V and Shift+Insert, each with no other modifier, on every target. Pressing one while a plugin's screen is shown MUST be a paste, whether or not the screen offers `paste` and whether or not the clipboard holds text. On the web, every paste the browser raises on the page — from one of those keys or from its own menu — MUST be a paste, and a paste shortcut that raises none pastes nothing.
- The pasted text MUST be, on the desktop, the plain text the system clipboard holds when the shortcut is pressed, and on the web, the plain text the browser hands the page with its paste event. The host MUST NOT read the clipboard in any other way on the web, so pasting asks for no browser permission. In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), a paste shortcut MUST NOT read the system clipboard: it is a paste of no text, which is not delivered, so a plugin sees nothing where a window would have delivered the clipboard's text; text is pasted through the driver instead, delivered as any other paste.
- A paste MUST be routed as a key is, in this order: while a dialog the plugin asked for through `tx.select`, `tx.input` or `tx.grid.select` is open, to that dialog only, and never to a focused node beneath it or to `paste`; otherwise first to the focused node, and when the description has none, or its node's spec says it does not consume a paste, to the screen's `paste` handler. A dialog or node that consumes a paste takes it, and `paste` MUST NOT be called. A screen with no `paste` handler receives nothing: the paste is not delivered as a key either.
- Before the text is delivered to `paste`, each carriage return followed by a line feed, and each carriage return on its own, MUST become one line feed. Line feeds and tabs MUST be kept, and every other control character — the rest of U+0000 to U+001F, U+007F, and U+0080 to U+009F — MUST be removed. Text that is empty once this is done MUST NOT be delivered.
- Text longer than the bound [Plugin System: Initial Limits](../plugin-system/index.md#initial-limits) sets for one paste, measured in UTF-8 bytes once normalised, MUST NOT be delivered, whole or in part. The user is shown nothing and the plugin is told nothing.
- Pasting MUST NOT need a capability and MUST NOT give a plugin access to the clipboard: it receives only the text of a paste the user made, when the user made it. Reading the clipboard is not offered, under [Plugin System: Capabilities](../plugin-system/index.md#capabilities).
- A paste does not count as a key the user pressed, nor as an event such a key caused. The capabilities [Plugin System: Capabilities](../plugin-system/index.md#capabilities) honours only while a plugin answers a key — writing to the clipboard, opening a plugin, and opening an address — are therefore refused while it answers `paste`.
- A paste MUST be delivered in order with keys and pointer events, and answered — its handler run and the next description drawn — before the next is delivered.
- Nothing pasted MUST reach a plugin while the approval screen or a diagnostic is shown, or a plugin whose screen is not shown or has failed.
- A paste clears the selection as a key does, under [Selection and Copying](#selection-and-copying), and is still delivered.

#### Scenario: Pasted text reaches the screen

- **GIVEN** a screen with `paste` and `key` handlers and no focused node, and a clipboard holding `one`, a carriage return and a line feed, `two`, a carriage return, `three`, a tab, `four`, an escape character and `x`
- **WHEN** the user presses Ctrl+V on the desktop, or pastes in a browser
- **THEN** `paste` is called once with `one\ntwo\nthree\tfourx`, and `key` is not called

#### Scenario: Every paste shortcut pastes

- **GIVEN** a screen with `paste` and `key` handlers, and a clipboard holding `ab`, on the desktop and in a browser
- **WHEN** the user presses Ctrl+V, then Ctrl+Shift+V, then Shift+Insert, then V with Ctrl and Alt
- **THEN** `paste` is called with `ab` three times, and `key` is called only for the last press

#### Scenario: A focused input takes the paste

- **GIVEN** a screen with a `paste` handler and a focused input node, and a clipboard holding `ab`
- **WHEN** the user presses Ctrl+V
- **THEN** the input's value ends with `ab`, and `paste` is not called

#### Scenario: A dialog over a focused input takes the paste

- **GIVEN** a screen with a `paste` handler and a focused input node, over which the plugin has opened an input dialog with `tx.input`, and a clipboard holding `ab`
- **WHEN** the user presses Ctrl+V
- **THEN** the dialog's value ends with `ab`, the focused input's value is unchanged, and `paste` is not called

#### Scenario: A screen without a paste handler gets nothing

- **GIVEN** a screen with a `key` handler and no `paste` handler, and a clipboard holding `ab`
- **WHEN** the user presses Ctrl+V
- **THEN** `key` is not called, and nothing else is delivered

#### Scenario: A paste past the bound is dropped

- **GIVEN** a screen with a `paste` handler
- **WHEN** the user pastes text of exactly the bound, and then text one byte longer
- **THEN** `paste` is called once, with the first, and the second is delivered in no part

#### Scenario: A paste is not a key press

- **GIVEN** a plugin approved for `clipboard` and `plugins` whose `paste` handler writes to the clipboard and opens another plugin
- **WHEN** the user pastes
- **THEN** the write and the opening are both refused

#### Scenario: Nothing is pasted into the approval screen

- **GIVEN** the approval screen for a plugin with a `paste` handler
- **WHEN** the user presses Ctrl+V
- **THEN** nothing is approved, and once the user approves, the plugin has received no paste

### Pointer Input

The pointer reaches a plugin only through nodes that ask for it, with `click`, `hover` and `wheel`, and only as the `NodeEvent` members [Screens](#screens) lists. Of the buttons, only the primary one acts.

- A node with `click` is a click target, and so is a link under [Links](#links). A click — pressing and releasing the primary button with the pointer staying in the cell it was pressed in — on a click target that sets `click` MUST be delivered to the screen's `event` as `{ id, type: "click", count }`, where `id` is the target's `click` and `count` is the number of clicks made in quick succession at that place, as the platform counts them: 1 for a single click, 2 for the second click of a double click, 3 for the third.
- When click targets overlap, a click MUST be delivered only to the topmost target under the pointer: a node drawn later is above one drawn earlier, so a child is above its container and a later child of a layer above an earlier one. One click delivers at most one event, and opens at most one link.
- A press that moves to another cell before it is released selects, under [Selection and Copying](#selection-and-copying), and MUST NOT be delivered as a click.
- A node with `hover` is a hover region. When the topmost region under the pointer changes, the host MUST deliver `{ id, type: "leave" }` for the region the pointer left and then `{ id, type: "enter" }` for the region it entered. Regions are told apart by `id`: moving between two nodes with the same `hover` delivers nothing. The pointer leaving the screen leaves its region.
- For each id, the host MUST deliver `enter` and `leave` alternately, beginning with `enter`: a plugin never receives a `leave` for a region it was not told it entered, nor two `enter`s without a `leave` between them.
- A node with `wheel` is a wheel region. Turning the wheel, or scrolling with a trackpad, over a wheel region MUST be delivered to the screen's `event` as `{ id, type: "wheel", rows }`, where `id` is the region's `wheel` and `rows` is a whole number of rows, never zero: positive towards the end of the content, which is the wheel turned down, and negative towards its start. It MUST be delivered only to the topmost wheel region under the pointer, whatever node is focused. A node drawn over a region that sets no `wheel` does not hide it, whether or not it is a click target or a hover region. Scrolling sideways and scrolling by touch deliver nothing, and a modifier held while the wheel turns changes nothing.
- The host MUST turn what the platform reports into rows — a line is one row, and a distance is measured in cell heights — and MUST keep the part of a row left over and add it to what the wheel reports next, so a slow trackpad still scrolls. The part left over MUST be dropped when the wheel next turns over another region or over none, when it reverses direction, when another screen is shown, and when pointer events are held; time alone never drops it. A report of no movement changes nothing.
- A wheel event MUST be dropped when, as it is about to be delivered, its region is no longer the topmost wheel region at the cell the wheel turned over.
- Wheel events for one region that wait behind an unanswered event MUST be delivered as one whose `rows` is their sum, so scrolling stops when the hand does. A sum of zero delivers nothing. Only wheel events with nothing between them but movements that change no region are combined: a key, a paste, a click, a wheel event for another region, or a movement that changes the hover region keeps its place between them, and a waiting wheel event that is itself dropped, because its region is no longer the topmost at its cell, separates those around it as well. A movement between them that changes no region as the first is delivered stays in its place after it, and still delivers its `leave` and `enter` if the description that follows makes it change one.
- A target's or a region's area is the part of its node that is visible on screen. A node cut off entirely is neither.
- While the pointer is over a click target, the host MUST show the platform's pointing cursor and, unless the topmost target sets `highlight: false`, MUST draw the theme's hover highlight over that target's area, rounded when that node sets `round`. When the topmost target sets `highlight: false`, no hover highlight is drawn at all, neither over it nor over a target beneath it; its clicks, the pointing cursor and its other members work as they would without it. `highlight: true`, like an absent `highlight`, leaves the highlight on. On a node that is not a click target, `highlight` has no effect. [Theming: Highlights](../theming/index.md#highlights) owns the highlight's appearance. No hover highlight is drawn while a selection is being dragged.
- A `click`, `hover` or `wheel` id is the plugin's own. Several nodes MAY share one, and one MAY equal an interactive node's `id`; the event's `type` tells them apart.
- Pointer events MUST NOT be delivered while a dialog the plugin asked for through `tx.select`, `tx.input` or `tx.grid.select` is open, while the approval screen is shown, or to a plugin whose screen is not shown or has failed. While they are not delivered, the host MUST show no hover highlight and no pointing cursor, and movement changes no region; the first movement after delivery resumes delivers the `leave` and `enter` that bring the region up to date. Nothing makes up for the wheel turned meanwhile.
- Keys and pointer events MUST be delivered in the order the user produced them, and each MUST be answered — its handler run and the next description drawn — before the next is delivered. Wheel events delivered as one, as above, are the one exception.
- A pointer event is neither a key the user pressed nor an event such a key caused. The capabilities [Plugin System: Capabilities](../plugin-system/index.md#capabilities) honours only while a plugin answers a key — writing to the clipboard, opening a plugin, and opening an address — are therefore refused while it answers a pointer event.
- A select, input, grid or grid-select node answers no pointer input of its own. A click on one reaches only a target that contains it, and the wheel turned over one only a wheel region that contains it.
- Pointer input is additional to the keyboard, which [Architecture: Product Shape](../architecture/index.md#product-shape) requires to operate everything. A plugin SHOULD offer a key for everything a click target, a hover region or a wheel region does; the host cannot know what a click means, so it does not check.

#### Scenario: A double click

- **GIVEN** a screen with a row whose `click` is `"open:3"`
- **WHEN** the user double-clicks the row
- **THEN** `event` receives `{ id: "open:3", type: "click", count: 1 }` and then `{ id: "open:3", type: "click", count: 2 }`, and a description is drawn after each

#### Scenario: The topmost target takes the click

- **GIVEN** a row with `click: "row"` holding a text node with `click: "remove"`
- **WHEN** the user clicks the text node, and then the row beside it
- **THEN** `event` receives a click for `"remove"` and then one for `"row"`, and nothing else

#### Scenario: A target without a highlight

- **GIVEN** a layer holding a row with `click: "beneath"` and, over a part of it, a row with `click: "quiet"` and `highlight: false`
- **WHEN** the user moves the pointer onto the part they share and clicks
- **THEN** no hover highlight is drawn over either row, the pointing cursor is shown, and `event` receives a click for `"quiet"`

#### Scenario: A target nested in one without a highlight

- **GIVEN** a row with `click: "quiet"` and `highlight: false` holding a text node with `click: "nested"`
- **WHEN** the pointer moves onto the text node, and then onto the row beside it
- **THEN** the hover highlight is drawn over the text node, and then none is drawn

#### Scenario: Entering and leaving

- **GIVEN** a column with `hover: "menu"` holding a text node with `hover: "help"`
- **WHEN** the pointer moves into the column, onto the text node, back onto the column, and out of the window
- **THEN** `event` receives, in order, `enter` for `"menu"`, `leave` for `"menu"`, `enter` for `"help"`, `leave` for `"help"`, `enter` for `"menu"`, and `leave` for `"menu"`

#### Scenario: A dialog holds the pointer

- **GIVEN** a plugin awaiting `tx.select`, whose screen beneath the dialog holds click targets and a hover region the pointer was in when the dialog opened
- **WHEN** the user clicks a target and moves the pointer out of the region, and then the dialog is answered and the pointer moves
- **THEN** no event is delivered while the dialog is open, no highlight or pointing cursor is shown, and the first movement after it closes delivers `leave` for the region

#### Scenario: A click is not a key press

- **GIVEN** a plugin approved for `clipboard` that writes to the clipboard in `event`
- **WHEN** the user clicks one of its click targets
- **THEN** the write is refused, as it is in a plugin that writes while answering `enter`, `leave` or `wheel`

#### Scenario: The wheel turns through a click target

- **GIVEN** a column with `wheel: "list"` whose rows are click targets that set no `wheel`, beside a focused input
- **WHEN** the user turns the wheel down by three lines over one of the rows, and then up by one
- **THEN** `event` receives `{ id: "list", type: "wheel", rows: 3 }` and then `{ id: "list", type: "wheel", rows: -1 }`

#### Scenario: A slow trackpad still scrolls

- **GIVEN** a node with `wheel: "list"` and cells 20 pixels tall
- **WHEN** a trackpad reports 10 pixels down over it, and then 10 more
- **THEN** `event` receives nothing for the first, and `{ id: "list", type: "wheel", rows: 1 }` for the second

#### Scenario: Waiting wheel events are combined

- **GIVEN** a screen still answering a key, with a wheel region
- **WHEN** the user turns the wheel down by one row four times over the region, presses another key, and turns it down once more
- **THEN** `event` receives one wheel event with `rows: 4`, then `key` receives the key, then `event` receives one with `rows: 1`

#### Scenario: A dialog holds the wheel

- **GIVEN** a plugin awaiting `tx.select` over a wheel region
- **WHEN** the user turns the wheel over the region, and then answers the dialog
- **THEN** no wheel event is delivered, while the dialog is open or after it closes

### Links

A node with `href` is a link. The host opens its address — a web address in the user's browser, a mail address in their mail client — when the user clicks the link, or presses Enter while it is focused, without running the plugin, and shows the address before the user chooses to open it.

- The host MUST accept as an address only a string that the [WHATWG URL Standard](https://url.spec.whatwg.org/) parses as an absolute URL whose scheme is `http`, `https` or `mailto`, that carries no username and no password, and whose serialisation is no longer than the bound [Plugin System: Initial Limits](../plugin-system/index.md#initial-limits) sets for one address. Any other `href` makes the description invalid under [Description](#description). The check MUST accept and refuse the same strings on every target.
- What the host shows and opens MUST be the address's serialisation under that standard, not the string the plugin wrote, so that the address shown is exactly the address opened.
- A link is a click target under [Pointer Input](#pointer-input): the pointing cursor and the hover highlight are shown for it, and `highlight: false` applies to it, as that section states, and a click is taken only by the topmost target under the pointer, whether that target is a link, a node with `click`, or both.
- The first click of a run on a link that is the topmost target MUST open its address; a second or third click in quick succession opens nothing more. When the link also sets `click`, each click is also delivered as Pointer Input states, and the address is opened whatever the plugin does in answer.
- A click on a link is answered in order with keys, pastes and other pointer events, as Pointer Input requires. As the button is pressed, the host MUST remember the full serialised address of the link the pointer line, below, is then showing, or that it shows none. When the click is answered, the host MUST open the address of the topmost link at the cell clicked if, and only if, that link's full serialised address equals the one remembered; otherwise it opens nothing. A click on a link while the pointer line shows nothing therefore opens nothing, though the link is still a click target and a `click` it sets is still delivered.
- Opening a link MUST NOT run the plugin, ask it for a description, or tell it anything; only the `click` event of a link that also sets `click` reaches it. On the web the plugin's worker takes no part: the page opens the address.
- No link opens while pointer events are held under Pointer Input: while a dialog the plugin asked for is open, while the approval screen is shown, or when the plugin's screen is not shown or has failed.
- A link MAY be marked `focus: true`, under [Keys](#keys). A focused link MUST consume Enter pressed with no modifier, and MUST consume no other key, so every other key reaches the screen's `key` handler. Enter is answered in order with every other input. As Enter is pressed, the host MUST remember the full serialised address of the link the focus line, below, is then showing, or that it shows none. When Enter is answered, the host MUST open the address of the link then focused if, and only if, that link's full serialised address equals the one remembered; otherwise it opens nothing. What is compared is the address, never the text on the line, so two addresses that shorten to the same line are never mistaken for one another. An open dialog takes Enter first, as it takes every key.
- `href` and the `focus` of a link are members of `Style`, which text, row, column, box, layer, rule and spinner nodes take, and of the image node, which takes `highlight` as well and no other member of `Style`. An image with `href` is a link like any other, over the image's visible area, whether its picture is still loading, drawn, or the placeholder. It MUST be ordered among click targets by its place in the description, as Pointer Input orders every target, though its picture is drawn above the cells: a node later in the description takes a click on the cells it shares with the image. A select, input or grid-select node defines a `focus` of its own and no `href`, and a grid node defines neither: an `href` on one of them is ignored, as every member its type does not define is, and the node is not a link. A focused select, input or grid-select therefore takes Enter as its own spec says, whatever `href` it carries.
- The host MUST show where each way of following a link leads, on up to two address lines. While the pointer is over a link that is the topmost click target, the pointer line MUST show that link's address. While the description has a focused link, the focus line MUST show `Enter ` followed by that link's address. Both lines are shown when both apply, even when they show the same address, except on the short screens below. Neither is shown while pointer events are held or while a selection is being dragged.
- An address line MUST be shown only when it has at least 16 cells for the address: the pointer line on a screen at least 16 cells wide, and the focus line, which also needs the six cells of `Enter `, on a screen at least 22 cells wide. On a narrower screen that line is not shown, so a click, or Enter, opens no link there.
- The address lines MUST be placed as follows, every case defined by the screen's rows and the row the pointer is on:
  - When both lines are shown, they take two rows together, the pointer line on the lower: the bottom two rows, or, while the pointer is on one of those, the top two. When the pointer is on a row of both pairs — on a screen of two rows, or on the middle row of a screen of three — only the pointer line is shown, placed as a single line.
  - A single line takes the bottom row, or, while the pointer is on it, the top row. On a screen of one row it takes that row, and covers the link the pointer is over; this is the only case in which an address line covers the pointed-at link.
  - Each line is drawn from its row's first cell, in the `chrome` appearance on the theme's background, as wide as what it shows.
- An address line MUST take no pointer input: a click on one lands on what the screen holds beneath it, as if the line were absent.
- An address that does not fit the width its line has for it — the screen's, less the six cells of `Enter ` on the focus line — MUST be shortened so that no part of a host is ever shown as though it were the whole of it:
  - Its leading part is shown whole: for `http` and `https`, the scheme, `://`, the host and the port when there is one; for `mailto`, `mailto:` and everything before the first `?`. As much of the rest as fits follows, and then `…` in the line's last cell.
  - When the leading part does not fit with the `…` after it, the line MUST show `…` followed by as many characters from the end of the leading part as fit, and nothing of the rest: the end of a host is the part that says whose it is.
- The address lines MUST paint no cell: the cells, what a test reads as the screen, and what a selection copies are as if they were absent. They are the last of the layers [Drawing](#drawing) lists.
- On the desktop the host MUST hand the address to the platform's handler for its scheme — the default browser for `http` and `https`, the mail client for `mailto`. Where the platform cannot open it, nothing fails and nothing is shown. In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), the address MUST NOT be handed to the platform: it is recorded for the driver instead. Which link Enter opens, the check on its address, and that the plugin is not run are as with a window; there is no pointer, so no link is clicked and no address line is shown.
- On the web the page MUST open the address in a new browsing context with no opener and no referrer, within the user activation the click or the key press gave the page. The browser shows an `http` or `https` address there, and hands a `mailto` address to whatever handles mail addresses for it — the system's mail client, or a web mail service the user registered with the browser — as it does for a mail link on any page. When the page holds no user activation as it comes to open an address — because the browser did not count the key as one, or because the activation lapsed while earlier input was being answered — it MUST open nothing and MUST NOT ask the browser to open anything. Nothing fails, nothing is shown, and the plugin is told nothing. A browser that refuses an address the page did ask it to open, for a reason of its own such as a pop-up blocker the user set, shows whatever it shows.
- A link MUST NOT need a capability or an approval. A plugin approved for `browse` can also open an address from its own code with `tx.browse`, under [Plugin System: Capabilities](../plugin-system/index.md#capabilities), which applies the same check and opens the address the same way.
- A description that holds nodes another plugin returned to it, under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities), holds their links as it holds any other member: each `href` is checked with the rest of the description of the plugin whose screen it is, and opens as above.

#### Scenario: A click opens a link without running the plugin

- **GIVEN** a screen holding a text node `docs` with `href: "https://example.com/docs"` and no `click`
- **WHEN** the user clicks it
- **THEN** `https://example.com/docs` is opened once, and the plugin is not called and is asked for no description

#### Scenario: The address shown is the address opened

- **GIVEN** a text node with `href: "HTTPS://Example.COM/a b"`
- **WHEN** the pointer moves over it, and the user clicks it
- **THEN** the pointer line shows `https://example.com/a%20b`, and that address is what opens

#### Scenario: An address the host does not accept

- **GIVEN** four descriptions, each holding one text node whose `href` is, in turn, `javascript:alert(1)`, `file:///etc/passwd`, `https://user:secret@example.com/`, and `https://example.com/` followed by a path that makes it one character longer than the bound
- **WHEN** the host receives each
- **THEN** nothing of it is drawn, and the failure screen names the path to the node and its `href`

#### Scenario: A link that also reports clicks

- **GIVEN** a row with `href: "https://example.org/"` and `click: "visit"`
- **WHEN** the user double-clicks it
- **THEN** `https://example.org/` is opened once, and `event` receives `{ id: "visit", type: "click", count: 1 }` and then `{ id: "visit", type: "click", count: 2 }`

#### Scenario: Clicking an image opens its full-size version

- **GIVEN** a screen holding an image of 8 by 4 cells with `src: "thumbs/harbour.png"` and `href: "https://example.com/photos/harbour.png"`
- **WHEN** the pointer moves onto any of its cells, and the user clicks
- **THEN** the pointing cursor is shown, the hover highlight is drawn over the image's 8 by 4 cells and over its picture, the pointer line shows `https://example.com/photos/harbour.png`, that address is opened once, and the plugin is not called and is asked for no description; the same holds while the picture is still loading and when it shows the placeholder

#### Scenario: A focused image

- **GIVEN** a screen 60 cells wide with a `key` handler, holding an image of 8 by 4 cells with `src: "thumbs/harbour.png"`, `href: "https://example.com/photos/harbour.png"` and `focus: true`, with the pointer over no link
- **WHEN** the user presses Enter
- **THEN** the bottom row showed `Enter https://example.com/photos/harbour.png` before the press, Enter opens that address, and it is not delivered to `key`

#### Scenario: A later target over an image link

- **GIVEN** a layer holding an image of 8 by 4 cells with `src: "thumbs/harbour.png"` and `href: "https://example.com/photos/harbour.png"`, and after it a text node `x` with `click: "close"`, in the image's top-left cell
- **WHEN** the user clicks the image's top-left cell, and then its bottom-right cell
- **THEN** the first click delivers `{ id: "close", type: "click", count: 1 }` and opens nothing, no pointer line being shown while the pointer is on that cell; the second opens `https://example.com/photos/harbour.png` and delivers nothing

#### Scenario: The topmost target decides

- **GIVEN** a row with `click: "row"` holding a text node with `href: "https://example.com/"`
- **WHEN** the user clicks the text node, and then the row beside it
- **THEN** the first click opens `https://example.com/` and delivers nothing, and the second delivers a click for `"row"` and opens nothing

#### Scenario: The address lines move out of the pointer's way

- **GIVEN** a screen 40 cells wide and 10 rows tall, with no focused link, whose top row holds a link to `https://example.com/top` and whose bottom row holds a link to `https://example.org/bottom`
- **WHEN** the pointer moves over the top row's link, and then over the bottom row's
- **THEN** the bottom row shows `https://example.com/top` while the pointer is on the top row, and the top row shows `https://example.org/bottom` while the pointer is on the bottom row; the cells the screen holds, and what copying them gives, are unchanged throughout

#### Scenario: Enter opens the focused link

- **GIVEN** a screen with a `key` handler, holding a text node with `href: "https://example.com/"` and `focus: true`, with the pointer over no link
- **WHEN** the user presses Enter, and then Down
- **THEN** the bottom row shows `Enter https://example.com/` before either press; Enter opens that address and is not delivered to `key`; and Down is delivered to `key`

#### Scenario: Both destinations are shown

- **GIVEN** a screen 40 cells wide and 10 rows tall, holding in its middle rows a focused link to `https://example.com/a` and a link to `https://example.org/b`, with the pointer resting on the second
- **WHEN** the user presses Enter, and then clicks where the pointer rests
- **THEN** before either, the bottom row shows `https://example.org/b` and the row above it shows `Enter https://example.com/a`; Enter opens `https://example.com/a`, and the click opens `https://example.org/b`

#### Scenario: Enter typed ahead opens nothing it did not show

- **GIVEN** a screen whose focused link goes to `https://example.com/a`, and whose `key` handler moves focus to a link to `https://example.org/b` when Down is pressed
- **WHEN** the user presses Down and then Enter before Down is answered, and once the focus line shows `Enter https://example.org/b`, presses Enter again
- **THEN** the first Enter opens nothing, because the focus line was showing `https://example.com/a` as it was pressed, and the second opens `https://example.org/b`

#### Scenario: A long address keeps its host, or the end of it

- **GIVEN** a link to `https://docs.example.com/guides/getting-started` on a screen 30 cells wide, and a link to `https://example.com.attacker.example/login` on a screen 20 cells wide
- **WHEN** the pointer moves over each
- **THEN** the first screen's pointer line shows `https://docs.example.com/guid…`, and the second's shows `…om.attacker.example`

#### Scenario: Enter compares addresses, not lines

- **GIVEN** a screen 34 cells wide whose focused link goes to `https://docs.example.com/guides/one`, and whose `key` handler moves focus to a link to `https://docs.example.com/guides/two` when Down is pressed
- **WHEN** the user presses Down and then Enter before Down is answered
- **THEN** the focus line shows `Enter https://docs.example.com/gu…` for both links, and Enter opens nothing, because the address remembered as it was pressed is `https://docs.example.com/guides/one`

#### Scenario: Narrow screens

- **GIVEN** a screen holding a focused link to `https://example.com/a` and a link to `https://example.org/b` under the pointer, shown once 20 cells wide and once 15 cells wide
- **WHEN** the user presses Enter, and then clicks where the pointer rests, on each
- **THEN** at 20 cells the pointer line shows `https://example.org…`, no focus line is shown, Enter opens nothing and the click opens `https://example.org/b`; at 15 cells no address line is shown and neither opens anything

#### Scenario: Short screens

- **GIVEN** a screen 40 cells wide holding a focused link to `https://example.com/a` and a link to `https://example.org/b` under the pointer, shown once one row tall, with both links on that row, and once three rows tall, with the pointer on the middle row
- **WHEN** the user presses Enter, and then clicks where the pointer rests, on each
- **THEN** on both only the pointer line is shown, on the one row over the link it points at and on the bottom of the three rows; Enter opens nothing and the click opens `https://example.org/b`, the line over the link notwithstanding

#### Scenario: Focus without a link

- **GIVEN** a description holding a text node with `focus: true` and no `href`
- **WHEN** the host receives it
- **THEN** nothing of it is drawn, and the failure screen names the path to the node

#### Scenario: A focused select is not a link

- **GIVEN** a screen with a focused select node that also carries `href: "https://example.com/"`
- **WHEN** the user presses Enter
- **THEN** the description is valid, the select answers Enter as [Dialogs](../dialogs/) says it does, nothing is opened, and no address line is shown

#### Scenario: A link drawn by another plugin

- **GIVEN** a plugin whose screen holds nodes returned by a plugin it uses through `provides` and `uses`, one of them a text node with `href: "https://example.org/report"`
- **WHEN** the user clicks that text node
- **THEN** `https://example.org/report` is opened, and neither plugin is called

#### Scenario: A dialog holds links

- **GIVEN** a plugin awaiting `tx.select`, whose screen beneath the dialog holds a link and a focused link
- **WHEN** the user clicks the link, and presses Enter
- **THEN** nothing is opened, no address line is shown, and the dialog takes Enter

#### Scenario: No activation, no open

- **GIVEN** a screen holding a link, in a browser page that holds no user activation when the page comes to open the link's address
- **WHEN** the user's click on the link is answered
- **THEN** nothing is opened, the page asks the browser to open nothing, and nothing fails

### Selection and Copying

The user selects with the primary button on any screen — a plugin's, a dialog over it, the approval screen, and every diagnostic — and copies what is selected as text. Selecting and copying belong to the user and the host: no plugin takes part in them or learns of them.

- Pressing and moving the pointer to another cell MUST select a stream of cells between the cell pressed and the cell under the pointer, inclusive. The two cells are put in reading order — by row, then by column — whichever way the pointer moved, and the stream runs from the earlier to the later: the rest of the earlier cell's row, every row between, and the later cell's row up to and including it. Dragging either way between the same two cells selects the same cells. With Alt held at the press, it MUST select instead the rectangle of every row and every column between the two cells, whichever corner the pointer moved to. Once the pointer has moved, the selection follows it, including back to the cell pressed.
- A double click away from any click target MUST select the word under the pointer: the run of cells on that row that show a character other than a space, bounded by blank cells, line glyphs, spinners and the edge of the screen. Only a line glyph or a spinner's glyph the host drew, under [Drawing](#drawing) and [Animation](#animation), bounds a word; the same character a text node supplied is part of the word like any other character. A double click on a blank cell, a line glyph or a spinner selects nothing. A triple click away from any click target MUST select the whole row.
- Over a click target, a second and third click are clicks with their count under [Pointer Input](#pointer-input), and select nothing.
- Selected cells MUST be shown under the theme's selection highlight, which [Theming: Highlights](../theming/index.md#highlights) owns. The selection marks cells, not content: it stays on the same cells when a new description is drawn, and cells that a smaller screen no longer has are not selected.
- Releasing the button after a press that moved, and after a double or triple click that selected something, MUST copy the selection. Ctrl+Shift+C MUST copy the selection wherever the host receives it, and does nothing when nothing is selected. On the web a browser may take Ctrl+Shift+C before the page receives it, and then neither copies the selection nor clears it; there, releasing the button is how the user copies.
- The copied text MUST be built from what the selected cells show when it is copied: on each row, the characters of the selected cells from left to right, with a blank cell, a cell holding a line glyph, and a spinner's cell each copied as a space — only a glyph the host drew, under [Drawing](#drawing) and [Animation](#animation); the same character a text node supplied copies as itself; a two-cell character copied whole when either of its cells is selected; trailing spaces removed from every row; and the rows joined by line feeds. Text that is empty once built MUST NOT be written, leaving the clipboard as it was.
- Copying MUST NOT need a capability, MUST NOT run any plugin, and MUST NOT tell a plugin what was selected or copied. Where the platform refuses the write, the clipboard is left as it was and nothing fails.
- The selection stays shown after it is copied, until the user presses any key other than Ctrl+Shift+C, clicks without moving, or starts another selection. A key that clears the selection is still handled as it would be otherwise; a modifier pressed on its own is not a key press. A click without moving that lands on a click target is also delivered as a click.
- Turning the wheel MUST leave the selection as it is, and is delivered under [Pointer Input](#pointer-input) while a selection is being dragged.
- Selecting MUST work while pointer events are held under [Pointer Input](#pointer-input), so text under a dialog, on the approval screen or in a diagnostic can be copied.

#### Scenario: A selection across boxes leaves the frames out

- **GIVEN** a row of two boxes, each 12 cells wide, holding `left 中x` and `right one`, in a 30 by 4 space
- **WHEN** the user drags across the whole of the second row and releases
- **THEN** the clipboard holds ` left 中x    right one`: each frame's `│` became a space, the wide character came whole, and the trailing spaces were removed

#### Scenario: A backward drag selects what a forward drag does

- **GIVEN** a row of two boxes, each 12 cells wide, holding `left 中x` and `right one`, in a 30 by 4 space
- **WHEN** the user presses on the `o` of `one` and drags up and left to the `l` of `left`, and releases
- **THEN** the clipboard holds `left 中x    right o`, exactly what a drag from the `l` to the `o` copies

#### Scenario: A rectangle

- **GIVEN** a row of two boxes, each 12 cells wide, holding `left 中x` and `right one`, in a 30 by 4 space
- **WHEN** the user holds Alt and drags from the second column of the first row to the fifth column of the third row
- **THEN** the clipboard holds an empty line, `left`, and an empty line, joined by line feeds, because the frame's top edge and the blank row below the text copied as spaces and were trimmed

#### Scenario: Box-drawing characters in text are copied

- **GIVEN** a box 20 cells wide at the left edge of the screen, holding a text node `a─b │ c`
- **WHEN** the user drags across the whole row holding the text and releases, and then double-clicks the `a`
- **THEN** the first copy holds ` a─b │ c`: the frame's left edge became a space, its right edge was trimmed, and the text's own `─` and `│` came through; the double click selects and copies `a─b`

#### Scenario: A double click takes a word

- **GIVEN** a row of two boxes, each 12 cells wide, holding `left 中x` and `right one`, in a 30 by 4 space, with no click target in it
- **WHEN** the user double-clicks the `g` of `right`
- **THEN** `right` is selected and copied

#### Scenario: Ctrl+Shift+C never reaches the plugin

- **GIVEN** a plugin that records every key it receives, with nothing selected, on the desktop or in a browser that lets the page take Ctrl+Shift+C
- **WHEN** the user presses Ctrl+Shift+C, then selects text and presses Ctrl+Shift+C again
- **THEN** the plugin recorded neither press, the clipboard was unchanged by the first, and the second copied the selection

#### Scenario: A key clears the selection and is still delivered

- **GIVEN** a selection on a plugin's screen
- **WHEN** the user presses Down
- **THEN** the selection is no longer shown and the plugin receives Down as usual

#### Scenario: Copying a diagnostic

- **GIVEN** the failure screen of a plugin that threw
- **WHEN** the user triple-clicks the row holding the exception's message
- **THEN** that row's text is copied, though the failed plugin cannot run

### Images

- An image MUST occupy the cells this section decides, and no others: `grow`, the cross-axis stretch under [Cells and Layout](#cells-and-layout), and a layer's filling under [Description](#description) do not size it.
  - Given both `width` and `height`, it occupies exactly that many cells.
  - Given one of them, it occupies that many cells along that axis and, along the other, the number of cells that keeps its picture's proportions, to the nearest whole cell, a half rounding up, and at least one cell unless the given axis is zero.
  - Given neither, it occupies its picture's own size in cells, to the nearest whole cell and at least one cell along each axis. When that is wider than the width its parent has for it, it occupies that width instead, and as many rows as keep the proportions, as when only `width` is given.
- A picture's size in cells MUST be its size in pixels measured against a cell's, one pixel of the picture counting as one of the device-independent pixels the host draws cells in, so that it is the same on every display and every target. A raster picture's size is the width and height its file states, which are those it decodes to.
- A vector picture's size MUST be resolved from the `width`, `height` and `viewBox` of its outermost element as follows. A length in another unit is converted to pixels as CSS converts it, at 96 pixels to the inch; a `width` or `height` that is not a length or a percentage counts as absent; and a `viewBox` whose width or height is zero or less counts as absent.
  - With a `viewBox`, and neither `width` nor `height`, its size is the `viewBox`'s width and height.
  - With a `viewBox` and exactly one of them, that one is its length, or, as a percentage, that share of the `viewBox`'s length on the same axis; the other is derived from it with the `viewBox`'s proportions.
  - With a `viewBox` and both, each is its length, or, as a percentage, that share of the `viewBox`'s length on its axis.
  - With no `viewBox`, and both a length, its size is those lengths.
  - With no `viewBox`, and either absent or a percentage, a provisional size is taken first — a length as given, a percentage as that share of 100 pixels, an absent one as 100 pixels. Its size is then the extent of what it draws, from its origin to the furthest it draws to the right and downward, on both axes, replacing even a length that was given; when that extent is zero or less on either axis, the provisional size stands.
  - A size that is zero or less on either axis — a resolved size, or the provisional size before what is drawn is measured — cannot be drawn, and shows the placeholder.
- A size the host derives, or takes from a picture, MUST be no more cells along either axis than 8,192 device-independent pixels measure, the picture being fitted inside it as always; a `width` or `height` the plugin gives is not limited by this.
- Until a picture's proportions are known, while it is loading, and when they never will be, while it shows the placeholder, it MUST count as a square whose side is one cell's height. When they become known, the host asks for a new description under [Screens](#screens), and the image is laid out with them.
- Once known, a source's proportions MUST be kept for as long as the plugin runs, up to the bound [Plugin System: Initial Limits](../plugin-system/index.md#initial-limits) sets, so that an image that leaves the screen and comes back is laid out with them at once.
- The picture MUST be drawn scaled to fit inside the cells the image occupies, with its proportions kept.
- How large a picture is, and whether it has loaded, MUST NOT be told to the plugin: it is asked for a new description, and for nothing else.
- The visible part of an image is the part of its area inside its containers and the screen. A background or a dialog drawn over an image, under [Drawing](#drawing), does not change what is visible of it: one hidden that way entirely is still a visible image. Where this section and [Remote Images](#remote-images) say that an image, its picture or its placeholder is drawn or shown, they say what is drawn for the image; how much of that appears on the screen is what [Drawing](#drawing) states.
- An image MUST be loaded only while some part of it is visible. One cut off entirely is not loaded, and keeps the size it has until it is.
- `svg` supplies vector markup inline. It MUST be drawn without access to anything outside the markup itself: an external reference inside it MUST NOT be fetched.
- `src` names a file by a path relative to the plugin's entry, or an `https` address under [Remote Images](#remote-images). A path MUST resolve inside the plugin's marketplace after symbolic links are resolved; an absolute path, any other string with a scheme, or a path that leaves the marketplace MUST be refused, and MUST NOT be read or requested.
- PNG, JPEG, WebP, GIF and SVG files MUST be supported. An animated picture is shown as its first frame.
- A raster picture whose stated width or height, or whose decoded size, exceeds the bound Plugin System: Initial Limits sets MUST show the placeholder, judged from what its file states before it is decoded. A vector picture is drawn at the size it occupies on screen, no more than that bound's width and height, whatever size it resolves to.
- A file named by `src` whose size exceeds the bound Plugin System: Initial Limits sets for one asset MUST NOT be read past that bound, nor decoded, and MUST show the placeholder, an SVG file as much as a raster one.
- Reading an asset needs no capability: a plugin may show the files that ship with it.
- An image that is still loading MUST leave its space empty, and MUST be drawn when it arrives. An image that cannot be loaded or decoded, that exceeds a bound, or whose source is refused MUST show a placeholder in its space and MUST NOT be a plugin failure. The placeholder MUST be drawn as [Theming](../theming/)'s `muted` variable on the nearest background around the image.
- Vector images SHOULD be drawn sharp at the size they occupy on screen.
- In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), the host MUST NOT read, request, decode or resolve any picture — a file named by `src`, an `https` address, or inline `svg` markup. Every image is then laid out as one whose proportions are not known, as the square this section gives such an image on each axis it does not size itself; it is never drawn, never shows the placeholder, and no description is asked for on its account. An image paints no cell either way, so what is read from the cells beneath it is what a window composes there. The rules of this section about loading, drawing, the placeholder, bounds on files and pictures, and remembered proportions do not apply to a driven run.

#### Scenario: An asset outside the marketplace

- **GIVEN** a description with an image whose `src` is `../../secrets.png`
- **WHEN** it is drawn
- **THEN** nothing outside the marketplace is read, and the image's space shows the placeholder

#### Scenario: An asset past its bound

- **GIVEN** a marketplace holding `big.png` and `big.svg`, each one byte larger than the bound Plugin System: Initial Limits sets for one asset
- **WHEN** a screen shows an image of each, on the desktop and in a browser
- **THEN** neither file is read past that bound or decoded, and both images show the placeholder

#### Scenario: One axis given

- **GIVEN** an image with `src: "wide.png"` and `width: 20`, whose picture is 10 cells wide and 3 cells tall in the measure above, laid out at the top of a column
- **WHEN** it is drawn while the picture loads, and again after it has loaded
- **THEN** while it loads the image is 20 cells wide and as many rows tall as a square 20 cells wide, and nothing is drawn in it; once it has loaded, a new description is asked for and the image occupies 20 by 6 cells, the picture filling them

#### Scenario: The height given

- **GIVEN** an image with `src: "wide.png"` and `height: 3`, whose picture is 10 cells wide and 3 cells tall
- **WHEN** it is drawn after the picture has loaded
- **THEN** the image occupies 10 by 3 cells

#### Scenario: Neither axis given

- **GIVEN** a column 40 cells wide holding an image with `src: "badge.png"` and no `width` or `height`, whose picture is 6 cells wide and 2 cells tall, and a column 3 cells wide holding the same image
- **WHEN** both are drawn after the picture has loaded
- **THEN** the first image occupies 6 by 2 cells, and the second 3 by 1

#### Scenario: A vector picture's size

- **GIVEN** images with no `width` or `height`, where a cell is drawn 8.4 pixels wide and 20 tall, each holding in `svg` the markup of one row of the table below, the markup without a `viewBox` drawing a rectangle from 0,0 to 84,40 unless the row says otherwise
- **WHEN** each is drawn
- **THEN** each occupies the cells its row gives

| Outermost element | Resolved size | Cells |
|---|---|---|
| `width="84" height="40"` | 84 by 40 | 10 by 2 |
| `viewBox="0 0 84 40"` | 84 by 40 | 10 by 2 |
| `width="42" viewBox="0 0 84 40"` | 42 by 20 | 5 by 1 |
| `width="50%" viewBox="0 0 168 80"` | 84 by 40 | 10 by 2 |
| `width="50%" height="50%" viewBox="0 0 168 80"` | 84 by 40 | 10 by 2 |
| `width="84" height="50%" viewBox="0 0 100 80"` | 84 by 40 | 10 by 2 |
| `width="auto" height="40" viewBox="0 0 84 40"` | 84 by 40 | 10 by 2 |
| no `width`, `height` or `viewBox` | 84 by 40, what it draws | 10 by 2 |
| `width="200"`, no `viewBox` | 84 by 40, what it draws | 10 by 2 |
| `viewBox="0 0 0 40"` only | 84 by 40, what it draws | 10 by 2 |
| no `width`, `height` or `viewBox`, drawing nothing | 100 by 100 | 12 by 5 |
| `width="50%"`, no `viewBox`, drawing nothing | 50 by 100 | 6 by 5 |
| `width="0" height="40"` | none | the placeholder, over a square |
| `width="-42" viewBox="0 0 84 40"` | none | the placeholder, over a square |

#### Scenario: A derived size is bounded

- **GIVEN** an image with `width: 20` whose `svg` states `width="1"` and `height="100000000"`
- **WHEN** it is drawn
- **THEN** its height is the number of cells 8,192 pixels measure, the picture is fitted inside, and nothing fails

#### Scenario: A picture that never loads

- **GIVEN** an image with `src: "missing.png"` and `width: 10`, where the marketplace holds no such file, and an image with `src: "missing.png"` and no size
- **WHEN** they are drawn
- **THEN** each shows the placeholder over the size of a square: the first 10 cells wide and as many rows as a square 10 cells wide, and the second one row tall and as many cells wide as a square one row tall; and the plugin is told nothing

#### Scenario: Growing does not size an image

- **GIVEN** a row 40 cells wide holding an image with `src: "wide.png"`, `height: 3` and `grow: true`, whose picture is 10 cells wide and 3 cells tall, and a text node `end`
- **WHEN** it is drawn after the picture has loaded
- **THEN** the image occupies 10 by 3 cells and `end` begins in the eleventh cell

#### Scenario: Proportions are remembered

- **GIVEN** a plugin whose screen shows an image with `src: "wide.png"` and `width: 20` once its picture has loaded, and whose `key` handler removes the image on one key and brings it back on another
- **WHEN** the user presses the two keys
- **THEN** the description drawn after the second key lays the image out at 20 by 6 cells at once, with no square in between

#### Scenario: The plugin learns nothing of a picture

- **GIVEN** a plugin that records every call the host makes to it, showing an image with `src: "wide.png"` and `width: 20`
- **WHEN** the picture loads
- **THEN** the plugin is asked for one new description, and is called with nothing that names the picture, its size or that it loaded

### Remote Images

A plugin approved for `images` can show pictures from the network by naming their address in `src`. The host fetches, keeps, decodes and draws them itself, so a picture's bytes never reach the plugin and are not fetched again each time the screen is drawn.

- A `src` that the [WHATWG URL Standard](https://url.spec.whatwg.org/) parses as an absolute URL whose scheme is `https` is a remote image. The host MUST request it only when the URL carries no username and no password, its serialisation is no longer than the bound [Plugin System: Initial Limits](../plugin-system/index.md#initial-limits) sets for a remote image's address, and the plugin whose screen holds the image is approved for `images` on its origin, under [Plugin System: Capabilities](../plugin-system/index.md#capabilities). Otherwise the image is refused: nothing is requested, and it shows the placeholder. A URL with any other scheme, `http` included, is a string with a scheme, which [Images](#images) refuses.
- A remote image in nodes another plugin returned, under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities), MUST be judged against the approval of the plugin whose screen holds it, not of the plugin that returned it.
- In an application driven without a window, under [Architecture: Driving Without a Window](../architecture/index.md#driving-without-a-window), the host MUST NOT request any remote image, whatever the plugin is approved for; each is laid out, and never drawn, as [Images](#images) states for every image in a driven run.
- The host MUST request the picture with `GET` at the URL's serialisation, and MUST send no cookie, no stored credential, no referrer, and no header that identifies the user or the plugin beyond what the platform adds to every request it makes.
- On the desktop, a redirect MUST be followed only when its target, resolved against the address that answered with it, passes every check the first bullet makes of a `src` before it is requested — the scheme `https`, no username and no password, a serialisation no longer than the bound on a remote image's address, and an origin the plugin is approved for under `images`, which under `true` is any `https` origin — and no more times than [Plugin System: Initial Limits](../plugin-system/index.md#initial-limits) lets one request follow redirects. A redirect whose target fails any of those checks MUST NOT be followed, nothing is requested from it, and the image fails. On the web, where a page cannot inspect a redirect before it is followed, a redirect MUST NOT be followed at all, and the image fails.
- On the web, the page MUST request the picture itself, and the plugin's worker takes no part. The request is subject to the browser's cross-origin rules: the page can draw only a picture whose server allows the deployment's origin to read it, as it can read a `fetch` response only from such a server, and a picture the browser blocks fails.
- A response whose status is not in the 200 range fails. A body longer than the bound Plugin System: Initial Limits sets MUST stop being received once it exceeds the bound, and the image fails.
- The format MUST be recognised from the bytes received, not from the address or the response's headers. PNG, JPEG, WebP and GIF MUST be shown; any other format, SVG included, fails.
- A picture's bytes and pixels MUST NOT reach the plugin, and drawing the screen again MUST NOT request a picture again.
- A picture that was received MUST be kept for as long as the plugin runs, up to the bound Plugin System: Initial Limits sets for the bytes kept, and MUST NOT be requested again while it is kept, however many images name it and however often. The bytes of a picture whose request is still in flight, waiting to be decoded, count against that bound and MUST NOT be dropped to make room for another picture. Of the other kept pictures the least recently shown is dropped first, except that one an image is waiting to have decoded from the kept bytes is dropped only when no other can be; such a picture, once dropped, is requested again, and that request keeps its bytes until they are decoded. Kept pictures are dropped when the plugin is reloaded, fails or exits, and none is written to disk. Images that name one address while it is being received share that request. The host's own cache is the only one: on the web the page's request MUST NOT be answered from, or stored in, the browser's HTTP cache, so a picture that is not kept is requested again from its server on both targets.
- No more remote requests than the bound Plugin System: Initial Limits sets MUST be in flight for one plugin at once, on both targets, whatever origins they name. A request is in flight from its start until it fails, is cancelled, or its picture has been decoded for every visible image naming it that holds a share of the drawing budget — at once on arrival when none holds a share — so a request whose picture waits to be decoded keeps its place among those in flight. A further request MUST wait, and when one in flight ends, the waiting request whose image comes first in the screen's current description MUST start next. On the web the browser also limits how many connections a page opens to one server; that limit is the browser's own, varies with the server's protocol, and is shared with everything else the page requests, and the host's bound holds whether or not the browser's is reached.
- Which images are visible is what [Images](#images) states, so covering an image with a background or a dialog changes nothing about its request, its picture or its share of the drawing budget.
- A request, waiting or in flight, MUST be cancelled once no visible image names its address — its image was cut off entirely, or left the description — and when the plugin is reloaded, fails or exits. A request still being received is closed: nothing more is received for it, what was received is discarded rather than kept, and an image that names the address again requests it again. A request whose picture was received in full and waits to be decoded ends instead, and its picture stays kept as any received picture does, until a reload, failure or exit drops it with the rest.
- One plugin's remote pictures MUST be decoded no more at once than the bound Plugin System: Initial Limits sets, each from its received bytes, and a picture's decoded pixels MUST be released once it is shrunk to the size it is drawn at. Bytes still being received count against the bound on one remote image, and against the bytes kept only once the picture is received in full.
- The pixels kept for drawing a remote picture are its pixels shrunk to fit the device pixels of the area its image occupies, never more than the picture's own, counted at four bytes a pixel, once for each address and drawn size however many images share them. One plugin's kept pixels MUST stay within the bound Plugin System: Initial Limits sets for remote pictures drawn, which is apart from the bound on the bytes kept. The visible remote images whose pictures have been received are given that budget in the order of the screen's current description: each whose shrunk picture fits in what is left takes its share, judged from the size the picture's file states before it is decoded, and each whose picture does not fit MUST show the placeholder, while a later one that fits is still drawn. The budget MUST be given out again only when the visible remote images, their addresses or their areas change, or a picture is received, and never when the screen is drawn again without such a change, so a screen over the budget shows the same images drawn and the same placeholders on every redraw, decoding and requesting nothing more. A shrunk picture whose image loses its share or is no longer visible MUST be released, and is made again from the kept bytes when an image naming it is given a share, or requested again when they are no longer kept.
- Every term of what one plugin's remote images hold is bounded by Plugin System: Initial Limits, whatever its description: the bytes kept, those requests still in flight received in full included, the bytes being received for each request in flight, the pixels of each picture being decoded, and the pixels kept for drawing. Local assets and inline `svg` are drawn as [Images](#images) states and are not counted against these bounds.
- A request has no time bound of its own: until it is answered, fails, or is cancelled, the image is loading.
- A remote image that fails or is refused shows the placeholder, as [Images](#images) states, and is never a plugin failure.

#### Scenario: Pictures drawn stay within their budget

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose screen is a layer holding twelve remote images, `/1.png` to `/12.png` in that order, each a cell narrower and shorter than the one before so that part of each is visible, and each picture's file stating a size whose shrunk picture at its image's area takes one eighth of the bound on remote pictures drawn, and all twelve within the bound on the bytes kept
- **WHEN** every picture has been received, on the desktop and in a browser
- **THEN** `/1.png` to `/8.png` are drawn and `/9.png` to `/12.png` show the placeholder
- **WHEN** the plugin returns the same description after each of ten keys
- **THEN** the same eight are drawn and the same four show the placeholder each time, no picture is decoded again, and nothing is requested
- **WHEN** the plugin's next description no longer holds `/3.png`
- **THEN** `/9.png` is drawn, decoded from the kept bytes without a request, and `/10.png` to `/12.png` still show the placeholder

#### Scenario: A remote image is fetched once

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose screen shows an image with `src: "https://img.example.com/cat.png"` and `width: 20`, and whose `key` handler returns a new description on every key
- **WHEN** the picture arrives, and the user then presses ten keys
- **THEN** the server received one `GET` for `/cat.png`, carrying no cookie, no credential and no referrer; the picture is drawn; the plugin received nothing of it; and the ten keys requested nothing

#### Scenario: An origin that was not declared

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, and a plugin that declares no `images`
- **WHEN** each shows an image with `src: "https://img.example.org/cat.png"`
- **THEN** nothing is requested from `img.example.org`, both images show the placeholder, and neither plugin fails

#### Scenario: An origin that was not approved

- **GIVEN** a running plugin approved for `images` on `https://img.example.com`, whose local source is edited to declare `https://img.example.org` as well
- **WHEN** it shows an image with `src: "https://img.example.org/cat.png"` before it is reloaded
- **THEN** nothing is requested and the image shows the placeholder; once reloaded, the plugin is withheld until the user approves the new origin

#### Scenario: An address that is not https

- **GIVEN** a plugin approved for `images` on `https://img.example.com`
- **WHEN** it shows images with `src` `http://img.example.com/cat.png` and `https://user@img.example.com/cat.png`
- **THEN** nothing is requested, and both show the placeholder

#### Scenario: A picture too large

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose server answers `/huge.png` with a body one byte longer than the bound, and `/wide.png` with a small PNG that states a width of 10,000 pixels
- **WHEN** the plugin shows both
- **THEN** receiving `/huge.png` stops once it exceeds the bound, `/wide.png` is not decoded, and both show the placeholder

#### Scenario: A picture that cannot be shown

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose server answers `/page.png` with an HTML page, `/logo.png` with an SVG, `/gone.png` with status 404, and `/avatar` with a PNG
- **WHEN** the plugin shows all four
- **THEN** the first three show the placeholder, and the fourth is drawn though its address names no format

#### Scenario: Redirects follow the target's rule

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose server redirects `/moved.png` to `/cat.png` on the same origin, `/away.png` to `https://img.example.org/cat.png`, `/userinfo.png` to `https://user@img.example.com/cat.png`, `/edge.png` to an address on the same origin whose serialisation is exactly the bound on a remote image's address, and `/long.png` to one a character longer
- **WHEN** the plugin shows all five, on the desktop and in a browser
- **THEN** on the desktop `/moved.png` and `/edge.png` draw the picture their targets serve, and `/away.png`, `/userinfo.png` and `/long.png` show the placeholder with nothing requested at their targets; in the browser all five show the placeholder

#### Scenario: Requests in flight are bounded

- **GIVEN** a plugin approved for `images` on `https://img.example.com` and `https://img.example.org`, whose screen shows eight visible remote images, `/1.png` to `/8.png` in that order, alternately on each origin, and whose servers hold every response open until told to answer
- **WHEN** the screen is drawn, on the desktop and in a browser
- **THEN** the two servers together have received six requests, for `/1.png` to `/6.png`
- **WHEN** the server answers `/3.png`
- **THEN** `/7.png` is requested next, once `/3.png` is decoded, and `/8.png` only when another request ends

#### Scenario: A request no visible image needs is cancelled

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose screen shows `/slow.png`, which its server sends slowly
- **WHEN** the plugin's next description no longer holds that image before the body is complete, on the desktop and in a browser
- **THEN** the host closes the request, nothing of `/slow.png` is kept, and a description that shows it again requests `/slow.png` a second time
- **WHEN** instead the plugin is reloaded while `/slow.png` is in flight
- **THEN** the host closes the request, and `/slow.png` is requested again only when the reloaded plugin's screen shows it

#### Scenario: A panel over remote images

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose screen shows one image, of `https://img.example.com/cat.png`, with its picture drawn, and whose `key` handler lays a panel with a background over the whole image on one key and removes it on another
- **WHEN** the user presses the two keys, on the desktop and in a browser
- **THEN** nothing of the image appears on the screen while the panel is open, its picture appears there once the panel is removed, and the server receives no further request

#### Scenario: A server that does not allow the page

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose server sends no cross-origin permission for `/cat.png`
- **WHEN** the plugin shows it on the desktop and in a browser
- **THEN** the desktop draws it, and the browser shows the placeholder

#### Scenario: A kept picture is not fetched again

- **GIVEN** a plugin approved for `images` on `https://img.example.com`, whose `key` handler removes an image of `https://img.example.com/cat.png` on one key and shows it again on another
- **WHEN** the picture has arrived and the user presses the two keys, and then reloads the plugin
- **THEN** the server received no request for the picture while the user pressed the keys, and one more after the reload

#### Scenario: A remote image drawn by another plugin

- **GIVEN** a plugin approved for `images` on `https://img.example.com` that returns an image of `https://img.example.com/cat.png` through `provides`, and a plugin with no `images` approval that uses it and puts that node on its screen
- **WHEN** the screen is drawn
- **THEN** nothing is requested, and the image shows the placeholder

### Failure Screen

- When a plugin fails, the host MUST replace that plugin's screen with a diagnostic that shows the plugin's name, the failure's message, and the source file and position when known, unless it fails while a stop that ends it is in progress, which [Plugin System: Stopping](../plugin-system/index.md#stopping) reports without a diagnostic.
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

Returning the whole screen each time means there is no stale state to reconcile and nothing for a plugin author — or a program writing a plugin — to keep in sync. Descriptions are small, and the host is free to draw only what changed. It is also free not to read a description again when nothing in it can have changed, as [Why Only a Frozen Description Is Reused](#why-only-a-frozen-description-is-reused) explains.

### Why Host-Owned Interactive Nodes

A list with a filter, a cursor, a scrolling window and key hints is a lot of behavior to get right. Describing it as one node that the host animates and answers keys for gives every plugin the same behavior for free, keeps key latency out of the plugin's isolate, and leaves the plugin with only what it must decide: what to offer and what to do with the answer.

### Why Text Is Measured the Way Terminals Measure It

Plugins written for `tx` print through terminals as well as drawing on its own canvas, and [Grid](../grid/) aligns columns in both. The measure above is the one modern terminals and the `wcwidth` family of functions converge on — East Asian Width for wide characters, the emoji sequence rules for emoji, zero for combining marks — applied to whole grapheme clusters, so a character with its accents, or a family emoji, never splits across cells or puts the cursor between its parts. Capping a cluster at two cells keeps every glyph inside the box a terminal would give it. Ambiguous characters take one cell because `tx` draws outside an East Asian context and the bundled font draws them narrow. Controls draw nothing because a plugin cannot move the cursor; a tab has no tab stops to move to.

### Why Frames Are Drawn as Lines but Laid Out as Glyphs

A frame built from the font's box-drawing characters is only as good as the font: the characters leave gaps between cells at some sizes, their corners cannot be rounded, and a background drawn behind each run of text cannot be rounded either. Drawing frames, rules and backgrounds as shapes removes all three and lets a plugin draw an interface that does not look like text art. Keeping a line glyph in every cell a line passes through keeps the screen readable as cells: a test asserts a frame exactly as it asserts text, the two targets are compared cell for cell, and a selection can tell a frame from the text inside it. The cell records that the host drew the line, rather than relying on which character it holds, because a plugin may write the same characters in its own text and that text must copy as written. Showing each line only through the cells that still hold its glyph also makes a node drawn later hide an earlier line exactly as it hides earlier text, and no renderer has to decide it.

### Why the Screen Is Composed in Layers

The cells decide everything a node paints into them: a later node replaces what an earlier one left wherever it paints, the same for characters, lines and backgrounds, so a layer's order means one thing, and a test reads the result as cells. A two-cell character is cleared whole when either half is painted over, because a character cut in half is a glyph no cell can hold.

What is not made of cells sits in layers above them. An image is a picture drawn at the display's resolution and paints no cell of its own, so a later node cannot replace it as it replaces a character. A later background hides it all the same, because a panel, a menu or a palette laid over a screen is meant to cover what is beneath it, and a picture showing through would make it unreadable. The cells already record when their background was painted, which is what hides an outline too, so one rule serves both, and a dialog, whose cells all have a background, needs no rule of its own. Text without a background does not hide an image: it covers only the strokes of its characters, and cutting whole cells out of a picture for it would leave holes. The cut follows cells, so at a rounded corner of a later background the image ends at the edge of the corner's cell.

A hidden image counts as visible for loading and for the drawing budget, so covering it changes nothing about its request, its picture or its share. The cost is that a remote picture in the panel can be left without a share.

An outline marks a node, often one that holds a picture, so it sits above images; it is a line along cell edges, so it covers at most a picture's outermost pixels. The two highlights answer the user, so they go over everything, images included; the selection is over the hover highlight because it is what the user chose.

How the rules answer the combinations a reader will ask about:

| Over | Under | Result |
|------|-------|--------|
| Later text | Earlier line | The line is hidden in the text's cells and shown in the rest |
| Later text | Earlier background | The background stays; the text is drawn on it |
| Later text | Earlier half of a two-cell character | The whole character is cleared; its other cell is blank on its own background |
| Later background | Earlier text, line or background | All hidden in its area; outside a rounded corner the earlier background shows |
| Later frame or rule | Earlier text or line | Hidden in the cells of the new line glyphs |
| A frame's title | Its own frame | The title is text; the frame's line stops at its edges |
| Later background | Earlier outline | The outline is hidden along those cells |
| Later text, frame or image | Earlier outline | The outline stays shown |
| Later background | Earlier image, loaded or a placeholder | The picture or placeholder is clipped away in those cells, a rounded corner's whole cell included, and the rest of it stays where it is |
| Image, loaded or a placeholder | Earlier background, or text or a line, earlier or later | The picture or placeholder is drawn over it; it shows through transparent pixels and in the margins a picture leaves in its cells |
| Image, loading | Anything | Nothing is drawn for it; what is beneath shows |
| Later image, loaded or a placeholder | Earlier image, loaded or a placeholder | The later picture or placeholder is drawn over the earlier, which shows through its transparent pixels and in the margins a picture leaves in its cells |
| Outline | Image | The outline is drawn over the image |
| Dialog | Anything of the screen | The dialog hides it in every cell it draws in |
| Hover or selection highlight | Anything | Laid over it at the highlight's opacity |
| Address lines | Anything, the highlights included | Drawn over it on the theme's background; no cell changes |
| Container edge | Any node | Nothing is painted or drawn beyond it; an outline runs along it; a rounded corner cut off is not drawn, and the cut edge is square |

### Why a Spinner Is the Host's

A plugin that is waiting — on a network response, on a program, on another plugin — has nothing to do, and should not have to run to show that it is waiting. A spinner the host turns costs the plugin nothing, never makes the host ask for a description, and moves however busy or idle the plugin is, as the dialogs' caret and indicator already do under [Dialogs: Presentation](../dialogs/index.md#presentation). It follows their discipline: no timer while none is on screen, never in the way of input, and a clock tests can set.

The phase comes from the host's clock rather than from each spinner, because a description is replaced whole and a spinner in it has no identity to keep a phase with; one clock keeps every spinner turning steadily however often the plugin redraws, and keeps several in step. The four half-filled circles are in the bundled font and read as rotation in one cell. At 125 milliseconds a step, a spinner turns once every half second — once per blink of a dialog's caret, so the two share their redraws — and redraws one cell eight times a second. The interval is a design value and may be tuned. Anything else a plugin wants to animate it animates itself, with `tx.sleep` and a new description, under [Plugin System: Waiting](../plugin-system/index.md#waiting).

A spinner's glyph copies as a space, as a frame's line does, because it is the host's decoration and changes from one moment to the next; text the user selects beside it keeps its columns.

### Why Containers Stretch Across Their Parent

A frame, a background or a rule that stops at its content's width rarely means anything; it is almost always meant to reach its parent's edge, and without the stretch every plugin computes that width itself from the size `view` was given. Text, images and interactive nodes keep their content size, because a highlighted word should stay word-sized and the interactive nodes' own specs fix how they fit their content. A node that sets its size across its parent keeps it, so the stretch is a default and never a constraint.

### Why Pointer Input Is Additional

`tx` is driven from the keyboard, and the host's own screens and every interactive node stay keyboard-operable. Pointer input is offered because a menu, a tab or a row is quicker to click than to reach by keys, not as a second way the interface must work. The host asks plugins to keep a key for every click but cannot check it: it does not know what a click does.

### Why Only Nodes That Ask Receive the Pointer

Delivering every press and movement with its cell would hand plugins a stream of coordinates to hit-test against a layout only the host computed. A node that asks with an id moves hit-testing to the host, where the layout is, and keeps the plugin's side to what it already does for interactive nodes: react to an event with an id. The topmost target alone takes a click so that one click is one event; a plugin that nests a button in a clickable row gets the button's click, not both.

### Why a Target Can Turn Its Highlight Off

The highlight shows which target a click would reach. It suits a row or a tab, but over a large clickable area it tints everything the area holds. With `highlight: false` none is drawn while that area is the topmost target under the pointer, and the plugin can show feedback of its own when `hover` tells it that the pointer entered: an outline, a background, or another variable. The host offers no other look for the highlight, because the theme alone decides how a highlight looks. A target beneath stays unlit too, because lighting it would point at a target the click does not reach. The choice is not inherited, so a small button inside a large quiet area still lights up.

### Why Enter and Leave Always Alternate

A plugin that expands a menu on `enter` and collapses it on `leave` breaks if it ever sees one without the other. The host therefore holds the region still while it cannot deliver — under a dialog, under approval — rather than dropping the events it could not send, and brings the plugin up to date with the next movement. It does not re-check the region after every description, because a plugin whose `enter` moves the region away from a still pointer would then be sent `leave` and `enter` without end.

### Why the Wheel Arrives as Rows

A plugin that draws its own scrolling content moves it by rows, because a row is the smallest step a grid of cells can show. Platforms report the wheel in lines or in pixels, in steps that differ by device, and only the host knows how tall a cell is, so the host does the arithmetic once and keeps the part of a row left over. That part belongs to one movement over one region: carried to another region, or into the opposite direction, it would move content the user did not mean to move. What is left is always less than a row, so it needs no timer to drop it.

A wheel can turn faster than a plugin draws. Delivering each turn on its own would keep the content moving after the hand has stopped, so the turns that wait are added up; a plugin that moves by the sum ends where it would have ended one turn at a time, unless it clamps at an end of its content that turns in both directions met. A click target inside a list takes the click from what is beneath it but not the wheel, because a list of clickable rows is the most common thing to scroll.

### Why Links Are the Host's

A link is the user asking to go somewhere, at the moment they ask. If a click had to reach the plugin and the plugin had to ask the host to open the address, the opening would wait on plugin code, could be made by a plugin at any other moment, and on the web would arrive at the page from the plugin's worker rather than inside the click the browser saw. The host already knows which node was clicked and what it names, so it opens the address itself: no plugin code runs, the plugin cannot open anything a link did not show, and on the web the page opens it while the user's click or key press still counts as an activation, which a browser requires before it opens a new browsing context.

A link needs no capability. The user sees the address before choosing it and chooses it themselves, so an approval would ask them to agree in advance to what they decide at the click; and a plugin that wanted to send data somewhere could already do so through `fetch`, under [Architecture: Trust Posture](../architecture/index.md#trust-posture). What the host guards against is the extremely stupid: a link that runs script, reads a local file, hands the platform a custom scheme that some other program answers, or hides its real host behind a username. Only `http`, `https` and `mailto` are opened, an address with credentials is refused, and the address shown is the serialisation the host opens, so a plugin cannot show one address and open another by spelling it oddly.

A link takes part in pointer input as a click target, so the cursor, the highlight, `highlight: false` and the topmost-target rule mean the same thing on a link as on any node that answers a click. A node may be a link and report its clicks too, for a plugin that marks a link as visited; the address opens whatever the plugin does with the click. Only the first click of a run opens it, so a double click opens one browser tab, not two.

Links are reached from the keyboard because [Architecture: Product Shape](../architecture/index.md#product-shape) requires everything to be. The focus a description already gives one node serves: a plugin moves focus between its links as it moves it between its interactive nodes, by describing a different node as focused, and the host answers Enter on the focused one as it would a click. Enter alone, because that is what follows a link in a browser; every other key still reaches the plugin, so the keys it uses to move between links keep working. Marking a styled node or an image focused that has no `href` is refused rather than ignored, because it marks a node that answers no key; allowing it later breaks no plugin. The rule is confined to the node types that take `Style`, and to images, because the interactive nodes have always taken focus and define it themselves; an `href` on one of those is ignored like any member its type does not define, rather than refused, so that Enter keeps the one meaning its spec gives it and a description that carries a stray `href` there still works.

An image takes `href`, `focus` and `highlight`, and no other member of `Style`, because a picture that opens its full-size version is the commonest thing a plugin would link that is not text. Wrapping it in a container to carry the link already works, but makes the link's area the container's, which is wider than the picture whenever the container stretches. It takes `highlight` because the hover highlight over an image link tints the whole picture. The rest of `Style` says how cells are painted, or reports the pointer to the plugin, which a container around the image can do. An image link is ordered among click targets by its place in the description, like every other target, rather than lifted above them because its picture is drawn above the cells. That keeps one rule for which target takes a click, one that does not change as the picture loads, is drawn, or fails; and the pointer line, the cursor and any highlight drawn are those of the target that takes it. A plugin that wants an image on top places it last.

### Why There Are Two Address Lines

The user should see where a link goes before following it, and there are two ways to follow one: a click, on the link under the pointer, and Enter, on the focused link. They are often different links. One line showing whichever was pointed at last would, at some moment, show the destination of one while the user acts on the other, so the host shows both: the pointer line for a click and the focus line for Enter, marked `Enter` so that the user can tell them apart. What each shows depends only on where the pointer is and which link is focused, so there is no hidden state to remember. Each press remembers the full address its line was showing, and the link is opened only if it still has that address when the press is answered. Enter typed before the focus line caught up with the keys before it therefore opens nothing, because the user could not have seen where it led; pressing it again, now that the line shows the destination, opens it. The comparison is of addresses, not of what the line showed, because a shortened line can look the same for two addresses that differ after the cut. A click is held to the same rule, which matters only where the pointer line cannot be shown.

The host has no row of its own on a plugin's screen: the whole space belongs to the plugin, and taking rows away from it to show addresses would shrink every screen for the moments a link is pointed at or focused. So the lines are laid over the screen only while they are wanted, where browsers show an address — at the bottom-left — and move to the top while the pointer is on a row they would cover, so that they do not cover the link being pointed at on any screen with a row to spare. They paint no cell: they are the host's decoration, like a highlight, so they change neither what a test reads nor what the user copies.

Wherever a line cannot be shown, what it would announce does not open, so the rule that the user sees an address before it opens holds on every screen. A line needs 16 cells for the address: `…` and fifteen characters hold the end of most hosts, enough to say whose an address is, while a line with less would be shown in name only. On a short screen the two lines cannot both stay off the pointer's row, and the pointer line is the one kept, because a pointer resting on a link is about to click it; Enter waits until the pointer moves off the link or the screen is taller. On a screen of one row there is nowhere else to put a line, so it covers the link it describes, and since it takes no pointer input, the click still reaches the link beneath.

An address too long for its line keeps its scheme and its whole host, where they fit, and loses the end of its path, because the host says where the address goes and the path says only what is asked of it there. Cutting at the screen's edge alone would show `https://example.com.attacker.example/` as `https://example.com…` on a narrow screen. When even the host does not fit, the line keeps the end of the host, which names whose it is, and marks what was left out at the start; it never shows the start of a host that could be read as a whole one.

### Why Images Size by Their Proportions

A plugin that names a picture it did not make — a remote one above all — does not know its proportions without reading its header, and could not turn them into cells if it did, because only the host knows a cell's shape and a plugin cannot learn it. So the host derives the axis the plugin leaves out, and the plugin gives the one it cares about: the width of a column, or the height of a row. Given neither, a picture takes its own size, as a browser shows an image it is given no size for, narrowed to what its parent has so that a photograph does not run off the side of the screen. Its pixels are counted as device-independent pixels, so that size is the same on every display and on both targets.

Some size has to be taken before a picture's proportions arrive, and a square is the least wrong guess for a picture nothing is known of; it also gives a picture that never arrives a space in which its placeholder shows. The plugin is not told the size: the need was to choose a height, which layout now does, and telling it would add an event every plugin must handle, a round trip before the picture settles, and a way for a plugin to work out a cell's size in pixels. An image takes no size from `grow` or the stretch, because a picture keeps its proportions and would sit in the middle of empty cells. Proportions are remembered for the plugin's run so that a screen that windows its content does not jump each time an image comes back into view.

### Why Remote Images Are the Host's

The plugin names a picture and the host fetches it, so the picture's bytes never enter the plugin's isolate, are never copied into a description, and are not sent again each time the screen is drawn: the plugin's memory and every redraw stay the size of the text it describes. Pictures have a capability of their own rather than riding on `fetch`, because showing a picture is less than reading a response: a plugin that shows avatars from a service need not be able to read anything else from it, and the user is asked to let it show pictures rather than to let it send requests. The host contacts the origin on the plugin's behalf, which tells that server the picture was shown and whatever the plugin put in the address, as a `fetch` request would; the approval names the origins for that reason, and within them the user is responsible for what they approved, under [Architecture: Trust Posture](../architecture/index.md#trust-posture).

What the host guards against is the extremely stupid. Only `https` is requested, because a picture fetched in the clear can be swapped on the way and tells the network what the user looks at; no cookie, credential or referrer is sent, as for `fetch`; the format is read from the bytes, so a server cannot have an SVG document, with its own references, treated as a picture; and every bound applies before the picture is decoded, so a small file cannot claim a picture that fills memory. Redirects follow `fetch`'s rule on each target, so the two network paths of one plugin never differ there. On the web the page decodes and draws the picture itself, and a browser hands a page the bytes of a response from another origin only when that server allows it, so a remote picture on the web needs the same permission from its server as a `fetch` there does.

A refused or failed picture shows the placeholder rather than failing the plugin, as a refused or broken asset already does: whether a picture can be shown is often known only after it has been requested, and one missing picture should not take the rest of the screen with it. Pictures are kept in memory for the plugin's run and no longer: enough that a screen does not fetch a picture again when it scrolls back, bounded so that a plugin cannot make the host hold more than it allows, and gone on a reload, when the user expects to see what the server now has. A request keeps its place in flight until its picture is decoded, and the bytes it received are never dropped to make room in the meantime. Were they dropped, a screen of more visible pictures than the bytes kept can hold would request them again and again for as long as one picture took to decode, and every way of holding those requests back broke the order or the pace of the others; holding the place in flight bounds the bytes those requests hold by the same six, within the bytes kept. What one plugin's pictures can take is bounded at every stage by a number of its own, whatever the description: the bytes kept, the requests in flight and what each may receive, one picture decoded at a time, and a budget for the pixels held for drawing. The screen does not bound the last, because a layer can stack any number of pictures over one area; the budget is given out in the description's order, so the pictures a plugin puts first are the ones drawn, and only when what is shown changes, so a screen over it draws the same pictures each time rather than making and dropping them on every redraw. A request no visible image needs is cancelled, so a screen that scrolls quickly past a long list of pictures does not leave a queue behind it. The browser's HTTP cache is left out on the web, as it is for `fetch`, so a reload reaches the server on both targets whatever caching headers it sends, and the host's cache is the one rule a plugin author meets.

### Why Selection Belongs to the Host

Everything on screen is drawn, so there is no text the platform could select on its own. Selection is the user reading the screen, the same on every screen whoever drew it, so the host owns it: a plugin cannot interfere with it, needs no capability for the user to copy its text, and learns nothing of what the user took. Selecting cells rather than content is what a terminal does and what the cells already are; line glyphs the host drew copy as spaces so that a frame never ends up in copied text while the text beside it keeps its columns, and the same characters written by a plugin copy as themselves.

### Why Ctrl+Shift+C

Ctrl+Shift+C is the copy key of terminals on Linux, which is the look `tx` takes, and it leaves Ctrl+C to plugins, for which it often means "stop". It is reserved whether or not anything is selected, so what it does never depends on something the plugin cannot see. Copying on release is the other terminal convention and needs no key at all, which is why the maintainer kept Ctrl+Shift+C when a browser was found to take it for itself: on the web, where a browser may claim the key, releasing a selection still copies, as [Architecture: Reserved Keys](../architecture/index.md#reserved-keys) records.

### Why a Paste Is the Host's

A dialog's text input already takes a paste as the host's behaviour, with no capability, because the user chose what to paste and when; a screen of the plugin's own is no different. Under [Architecture: Trust Posture](../architecture/index.md#trust-posture) the user decides what to install, and a paste hands a plugin only what the user put in front of it, as typing would, so no capability or approval is asked for. Reading the clipboard on a plugin's own initiative stays not offered, because that would take what the user did not choose to give.

The text arrives through its own handler rather than on a key, so a plugin that ignores pasting never mistakes Ctrl+V for the letter v. Ctrl+Shift+V and Shift+Insert are the paste keys of terminals on Linux, beside Ctrl+V. On the web a page is given the clipboard's text only inside the browser's paste event, so the host takes it from there; reading the clipboard directly would ask the user for a permission. Line breaks are kept, unlike in a dialog's single-line input, because a pasted list or block of text is often what the plugin wants, and every line break arrives as a line feed whatever the source platform wrote. Tabs are kept for pasted tables. Other control characters, such as a terminal's escape sequences, are removed: no node draws them and no plugin should have to strip them. A paste is not counted as a key press for the capabilities that need one, because on the web it can come from the browser's menu with no key at all; the narrower rule is the same on every target and may be widened later without breaking a plugin.

### Why Wake-Ups Are Combined

The first wake-up of a run already delivers every result ready by then, so each later one finds nothing new and costs only a round of delivery, during which any key queued behind those wake-ups waits. A plugin that streams answers can queue wake-ups faster than the host answers them one by one, and key response then falls behind by the length of the run. Combining stops at the first message that is not a wake-up, so input keeps its place and only rounds that could deliver nothing new are saved.

### Why Waiting Results Come Before a Description

Combining wake-ups saves nothing when each result starts the next call, or when another message lies between two wake-ups: each result is then followed by a description that the next result makes out of date. The host therefore looks at what is waiting before it asks. The bound of 16 milliseconds is about one frame at 60 Hz. A description replaced sooner could not have been seen, so waiting costs nothing visible, and a longer bound would show the first result later. It is a time and not a number of results, because one result may cost a plugin a thousand times what another does. A key found waiting goes first even after the bound, because its answer shows the results as well, and a description before it would only make the user wait.

### Why Only a Frozen Description Is Reused

The host asks for a description after every result because it cannot know whether the result matters to the screen. Reading the answer costs time in proportion to the screen, so a plugin that polls would pay for its largest screen while nothing happens. The plugin does know, and returning the object it returned before says so.

The same object alone is not enough. A plugin may keep one tree, change it in place and return it again, and its screen would then stop changing without any error. An object frozen throughout cannot change, so the language keeps the promise and neither the plugin nor the host has to. A getter and a hole in an array are left out because what they give is not held by the object. A plugin that freezes nothing is read as before, and pays only for one look at the root.

Freezing the object on the plugin's behalf would break a plugin that changes its tree in place, and comparing two trees costs most of what reading one costs.

### Font

The prototype bundled DejaVu Sans Mono in regular and bold. Which font ships is a design choice; the requirement is that one does, and that a cell is the same shape everywhere.

## Constraints

- There is no scrolling container, no text wrapping, and no absolute positioning in 3.0.0. A plugin that shows more than fits must window its own content or use a node that has a viewport of its own.
- Touch input is not delivered to plugins, buttons other than the primary one do nothing, the wheel is delivered only vertically and moves nothing by itself, a select or grid-select included, and a row of an interactive node cannot be activated with the pointer: pointer input reaches only the nodes that ask for it, under [Pointer Input](#pointer-input).
- The interface is drawn on a GPU surface and exposes no accessibility tree. This is a known gap.
- The spinner is the only animation a description can express; everything else on a plugin's screen is static until the next description, which a plugin can time with `tx.sleep`.
- On a desktop whose window manager takes Alt with a drag for itself, the rectangular selection is not available; nothing replaces it.
- Text entry is by key events; input methods that compose characters are not specified.
- Only plain text is pasted. Pasted images, files and formatted text are not delivered.
- A link is a whole node. Part of a run of text cannot be a link; an inline link is a text node of its own in a row. Only `http`, `https` and `mailto` addresses are opened.
- On a screen narrower than 16 cells no link opens by a click, and on one narrower than 22 none opens by Enter. On a screen of two rows, or of three with the pointer on the middle row, Enter opens no link while the pointer is over a link.
- The address of a link cannot be copied from an address line, which paints no cell; it can be copied where the plugin also writes it as text.
- A plugin cannot learn a picture's size or whether it loaded; it lays an image out by giving one axis, both, or neither.
- A remote image is an `https` raster picture. A remote SVG, a picture over `http`, and a picture whose bytes the plugin supplies are not shown, and an animated picture shows its first frame. Remote pictures are kept in memory for the plugin's run, and never on disk.
- On the web a remote picture is shown only from a server that allows the deployment's origin to read it, and through no redirect; on the desktop a redirect is followed within the approved origins.

## Open Questions

- How is touch input delivered, and how is a row of a select or grid-select activated, a column opened, or a dialog dismissed with the pointer? This gates any phone target.
- Should a click count as a key the user pressed for the capabilities that need one — writing to the clipboard, opening a plugin, and opening an address? Today it does not, so a launcher opens a plugin from a key only, and a click opens an address only through a link. A click is as deliberate as a key press; entering and leaving a region are not, and would not count whatever the answer.
- Should the wheel move the viewport of a select, a grid-select or a dialog? It moves none today.
- Should there be a scrolling container, and wrapped text?
- Should a selection on the Linux desktop also become the primary selection, pasted with the middle button, as terminals do?
- How is the interface made accessible to screen readers, given that it is drawn rather than composed of platform elements?
- Should vector images be drawn at the display's density rather than at the size their own markup states? The prototype needed markup about twice the on-screen size to stay sharp.
- Should a plugin be able to draw over the whole window, including where the host would show its own hints?
- Should the user be able to copy a link's address, for instance from a menu the pointer opens over a link?

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [Dialogs](../dialogs/)
- [Grid](../grid/)
- [Theming](../theming/)
- [Change 0049: Render the UI Tree](../../changes/0049-render-the-ui-tree.md)
- [Change 0061: Draw Shapes and Layers](../../changes/0061-draw-shapes-and-layers.md)
- [Change 0062: Deliver Pointer Events](../../changes/0062-deliver-pointer-events.md)
- [Change 0063: Select and Copy Text](../../changes/0063-select-and-copy-text.md)
- [Change 0065: Stream Fetch Responses](../../changes/0065-stream-fetch-responses.md)
- [Change 0067: Draw a Spinner](../../changes/0067-draw-a-spinner.md)
- [Change 0068: Paste Into Screens](../../changes/0068-paste-into-screens.md)
- [Change 0069: Open Links on Nodes](../../changes/0069-open-links-on-nodes.md)
- [Change 0070: Let Plugins Open Addresses](../../changes/0070-let-plugins-open-addresses.md)
- [Change 0071: Size Images by Their Proportions](../../changes/0071-size-images-by-their-proportions.md)
- [Change 0072: Show Remote Images](../../changes/0072-show-remote-images.md)
- [Change 0074: Give Plugins a Stop Notice](../../changes/0074-give-plugins-a-stop-notice.md)
- [Change 0075: Drive tx Without a Window](../../changes/0075-drive-tx-without-a-window.md)
- [Change 0083: Deliver the Mouse Wheel](../../changes/0083-deliver-the-mouse-wheel.md)
- [Change 0091: Deliver Waiting Results Before Asking Again](../../changes/0091-deliver-waiting-results-before-asking-again.md)
- [Change 0092: Reuse an Unchanged View](../../changes/0092-reuse-an-unchanged-view.md)
- [Change 0112: Turn Off the Hover Highlight](../../changes/0112-turn-off-the-hover-highlight.md)
- [Change 0113: Let a Background Hide Images](../../changes/0113-let-a-background-hide-images.md)
- [WHATWG URL Standard](https://url.spec.whatwg.org/)
- [HTML: User activation](https://html.spec.whatwg.org/multipage/interaction.html#tracking-user-activation)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0049-render-the-ui-tree](../../changes/0049-render-the-ui-tree.md) |
| 2026-12-12 | Decide how many cells a character occupies | [0049-render-the-ui-tree](../../changes/0049-render-the-ui-tree.md) |
| 2026-12-13 | Add `rule`, `layer`, `round`, `outline` and padding; draw frames, rules and backgrounds as shapes over line glyphs; stretch containers across their parent | [0061-draw-shapes-and-layers](../../changes/0061-draw-shapes-and-layers.md) |
| 2026-12-13 | Deliver clicks, entering and leaving to nodes that ask with `click` and `hover`; show a pointing cursor and a hover highlight over click targets; resolve whether plugins receive pointer events | [0062-deliver-pointer-events](../../changes/0062-deliver-pointer-events.md) |
| 2026-12-13 | Select cells with the pointer on every screen and copy them as text, on release and with Ctrl+Shift+C; resolve whether text on screen can be selected | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | By the maintainer's decision, Ctrl+Shift+C copies wherever the host receives it; on the web a browser may take it first, and releasing a selection is how the user copies there | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | Chunks of a streamed response that arrive before the previous description is drawn are delivered together, followed by one description | [0065-stream-fetch-responses](../../changes/0065-stream-fetch-responses.md) |
| 2026-12-14 | Add the `spinner` node, which the host turns through four glyphs every 125 milliseconds on its clock without running the plugin; a spinner's glyph copies as a space and bounds a word; resolve whether a description can request animation without a plugin timer | [0067-draw-a-spinner](../../changes/0067-draw-a-spinner.md) |
| 2026-12-14 | Text the user pastes with Ctrl+V, Ctrl+Shift+V or Shift+Insert, or on the web from the browser's menu, reaches a screen's `paste` handler when no open dialog or focused node consumes it, normalised and bounded, with no capability and never as a key; a paste is not a key press for the clipboard or for opening a plugin | [0068-paste-into-screens](../../changes/0068-paste-into-screens.md) |
| 2026-12-14 | Add `href`, which makes a node a link the host opens in the user's browser, or a mail address in their mail client, on a click or on Enter while it is focused, without running the plugin and with no capability; only `http`, `https` and `mailto` addresses without credentials and within a bound are accepted, shown and opened as their serialisation; the address of the link under the pointer and, marked `Enter`, of the focused link are shown on the bottom rows, or the top rows while the pointer is on one of them, with a long address's scheme and host kept whole where they fit, and otherwise cut to `…` and their end, so that no part of a host is shown as if it were the whole of it, painting no cell; a click or Enter opens a link only if its full address equals the one its line was showing as the key or button was pressed; a line needs 16 cells for the address and is not shown on a narrower screen, and on short screens only the pointer line is kept; an image may be a link too, ordered among click targets by its place in the description; an `href` on an interactive or grid node is ignored; on the web the page opens nothing when it holds no user activation | [0069-open-links-on-nodes](../../changes/0069-open-links-on-nodes.md) |
| 2026-12-14 | `tx.browse` applies the check links do and opens an address as a link is opened; opening an address joins the capabilities a paste and a pointer event do not count as a key press for | [0070-let-plugins-open-addresses](../../changes/0070-let-plugins-open-addresses.md) |
| 2026-12-14 | An image's `width` and `height` become optional: given one, the host derives the other from the picture's proportions and the cell's shape; given neither, the image takes its picture's own size, narrowed to its parent; until the proportions are known it counts as a square; a vector picture's size is resolved from its markup, its `viewBox` included; a derived or own size is at most 8,192 pixels along either axis; `grow` and the stretch do not size an image; proportions are remembered for the plugin's run and never told to the plugin | [0071-size-images-by-their-proportions](../../changes/0071-size-images-by-their-proportions.md) |
| 2026-12-14 | `src` may name an `https` address, shown for a plugin approved for `images` on its origin: the host requests it with no cookie, credential or referrer, follows redirects as `fetch` does on each target, each target checked as its `src` is, needs the server's cross-origin permission on the web, recognises PNG, JPEG, WebP and GIF from the bytes, keeps it in memory for the plugin's run as the only cache on both targets, the browser's HTTP cache bypassed, holds six requests in flight for one plugin, decodes one picture at a time and draws within a budget of 128 MiB of pixels, given in the description's order, cancels a request no visible image needs, and shows the placeholder for every refusal and failure; a raster picture is bounded before it is decoded, and an asset past its bound is read no further | [0072-show-remote-images](../../changes/0072-show-remote-images.md) |
| 2026-12-15 | A remote image's request stays in flight, holding one of the six, until its picture is decoded, fails, is cancelled, or arrives with no image given a share of the drawing budget; the bytes a request in flight received count against the bytes kept and are never dropped to make room, and a kept picture an image waits to have decoded is dropped only when no other can be, and requested again when it is; a request cancelled after its picture was received in full ends and its picture stays kept | [0072-show-remote-images](../../changes/0072-show-remote-images.md) |
| 2026-12-15 | A plugin being stopped is asked for no description, and its screen keeps the last one drawn until the stop has finished; a plugin that fails while being stopped is given no failure screen | [0074-give-plugins-a-stop-notice](../../changes/0074-give-plugins-a-stop-notice.md) |
| 2026-12-15 | A run of wake-ups queued while the host is busy is answered with one round of delivery and at most one frame, moving no other message; in an application driven without a window nothing is drawn and the cells alone are composed, no picture is read, requested or decoded and every image is laid out as one whose proportions are not known, never drawn and never a placeholder, a paste shortcut reads no clipboard, and a link's address is recorded rather than handed to the platform | [0075-drive-tx-without-a-window](../../changes/0075-drive-tx-without-a-window.md) |
| 2026-12-24 | Deliver the mouse wheel and trackpad scrolling to nodes that ask with `wheel`, in whole rows with the part of a row left over kept, to the topmost wheel region under the pointer; combine wheel events for one region that wait behind an unanswered event; resolve whether the wheel is delivered, leaving open whether it moves a node's viewport | [0083-deliver-the-mouse-wheel](../../changes/0083-deliver-the-mouse-wheel.md) |
| 2026-12-24 | A web address may open a screen with arguments | [0088-carry-arguments-in-a-web-address](../../changes/0088-carry-arguments-in-a-web-address.md) |
| 2026-12-24 | Asynchronous results already waiting are delivered before the next description is asked for, at most 16 milliseconds after the first of them plus the round under way and at most another 16 milliseconds of looking through what is waiting, unless input is found waiting, which goes first; a key, paste or pointer event found waiting is handled before a description only a result asked for | [0091-deliver-waiting-results-before-asking-again](../../changes/0091-deliver-waiting-results-before-asking-again.md) |
| 2026-12-24 | A description whose object `view` returns again, frozen throughout, is kept without its members being read again, and a result after which nothing on screen can have changed draws no frame | [0092-reuse-an-unchanged-view](../../changes/0092-reuse-an-unchanged-view.md) |
| 2026-12-26 | The placeholder of an image is drawn as `muted` on the nearest background around the image | — |
| 2026-12-27 | While a click target with `highlight: false` is the topmost one under the pointer, no hover highlight is drawn, over it or over a target beneath it; an image takes `highlight` too | [0112-turn-off-the-hover-highlight](../../changes/0112-turn-off-the-hover-highlight.md) |
| 2026-12-27 | An image is not drawn in the cells into which a later node painted a background of its own, and the rest of it stays in place; it still counts as visible for loading and the drawing budget | [0113-let-a-background-hide-images](../../changes/0113-let-a-background-hide-images.md) |
