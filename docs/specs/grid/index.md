# Grid

## Overview

The grid lays text out in aligned cells. It exists so that a plugin with rows to show does not have to own column measurement, width arithmetic, colour resolution, or the behavior of a list the user drives — the parts every such plugin gets subtly wrong and none of them should have to solve twice.

A grid is not only a table. A table — a header row over columns of equal meaning — is one layout; a flow, where a list of short items fills as many columns as the width affords, is another. Both are the same cells measured the same way, so both belong to one owner.

The same cells reach the user three ways, and this spec owns all three: a static node in a screen, a node the user drives to choose a row and an action on it, and lines a headless command prints to its standard output.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0057](../../changes/0057-add-grid-nodes-and-printing.md) plans the work.

## Background

Every plugin that has rows to show reaches the same wall. It measures column widths, discovers that string length is not width on screen, decides what an absent value renders as, decides whether to emit colour, discovers that colour depends on several environment variables with a precedence order, and then has to make the rows something a user can move through. None of that is about the plugin's own subject, and all of it is easy to get almost right.

`tx` already owns the hard half. [UI](../ui/) places nodes in cells. [Dialogs](../dialogs/) owns selecting, filtering, scrolling, and opening a sub-dialog. [Theming](../theming/) owns what a role looks like and whether printed text carries colour. The grid is what makes that machinery reachable by a plugin that only wants to show rows.

The driven grid then costs almost nothing extra: a driveable grid is a select over rows. The grid supplies the cells; dialogs supplies the driving.

Where the cells end up follows from where the plugin is running. A screen is a [description](../ui/index.md#description), so a grid inside a screen is a node; a [headless command](../plugin-system/index.md#plugin-commands) has standard output and no screen, so a grid there is printed text.

## Requirements

### Grid Surfaces

- The host MUST offer the grid in exactly three forms: the static node `grid`, the driven node `grid-select` together with its request form `tx.grid.select`, and the headless `tx.grid.print`. It MUST NOT expose a layout primitive, a measuring function, or a renderer.
- All three MUST lay out the same cells by the same rules — [Cell Values](#cell-values), [Table Layout](#table-layout), and [Flow Layout](#flow-layout) — so rows shown in a screen and the same rows printed by a command differ only in where they are drawn.
- The grid needs no capability: it reaches nothing outside the plugin. `tx.grid` MUST be present on every target, per [Plugin System: Plugin API](../plugin-system/index.md#plugin-api).
- The grid MUST resolve every appearance through [Theming](../theming/) and MUST NOT decide a colour, a dim, or an inversion itself.
- A grid declaring no layout MUST be laid out as a table. It is the shape a caller who said nothing meant, and the only one that needs no width.

The shape is conceptual:

```ts
// ThemeVariable is Theming's; Sizing and the node contract are UI's.
// Nothing about them is redefined here.

// `variable` and `align` describe a static or printed cell. Neither survives
// into a driven grid; see the note below this block.
type Cell = {
  readonly text: string
  readonly variable?: ThemeVariable
  readonly align?: "start" | "end"
}

type Row = readonly (Cell | string)[]

type GridContent = {
  readonly layout?: "table" | "flow"
  readonly headers?: readonly string[]
  readonly rows: readonly Row[]
  readonly empty?: string
  readonly summary?: string
}

// A static grid in a screen.
type GridNode = Sizing & GridContent & { readonly type: "grid" }

// A printed grid. `colour` is the caller's own request for or against colour;
// Theming owns what it means.
type GridRequest = GridContent & { readonly colour?: boolean }

// Actions are declared per row, so two rows may offer different ones.
type GridAction<A> = {
  readonly label: string
  readonly value: A
}

type GridSelectRow<T, A> = {
  readonly cells: Row
  readonly value: T
  readonly actions?: readonly GridAction<A>[]
}

type GridSelectRequest<T, A> = {
  readonly message: string
  readonly headers?: readonly string[]
  readonly rows: readonly GridSelectRow<T, A>[]
}

type GridSelection<T, A> = {
  readonly value: T
  readonly action?: A
}

// A driven grid in a screen. It reports through Screen.event:
//   { id, type: "submit", result: GridSelection<T, A> }
//   { id, type: "cancel" }
type GridSelectNode<T, A> = Sizing & {
  readonly type: "grid-select"
  readonly id: string
  readonly request: GridSelectRequest<T, A>
  readonly focus?: boolean
  readonly keyHints?: boolean
}

// The `tx.grid` member Plugin System names.
type GridApi = {
  print(request: GridRequest): void
  select<T, A>(
    request: GridSelectRequest<T, A>,
  ): Promise<GridSelection<T, A> | undefined>
}
```

A `Cell` is the same shape wherever it appears, but two of its three fields are honoured only when the grid is static or printed. A cell's `variable` and its `align` are dropped when the same cell is presented for selection, under the rules [Driven Grid](#driven-grid) states; a plugin reading this block should not expect either to reach a selectable row. A cell's `align` is dropped by [Flow Layout](#flow-layout) too, for its own reason.

#### Scenario: The same rows in a screen and in a command

- **GIVEN** one set of headers and rows, used as a `grid` node in a plugin's screen and passed to `tx.grid.print` by the same plugin's command
- **WHEN** the screen is drawn and the command is run
- **THEN** every cell begins in the same column in both, and the plugin named no appearance in either

### Cell Values

A cell's text arrives from the plugin, and a plugin's text arrives from somewhere it does not control. The grid MUST therefore treat it as data.

- A cell supplied as a bare string MUST mean exactly the cell that string would make with no variable and no alignment, so the shorthand and the full form differ in notation alone. A row MAY mix the two forms freely.
- A cell declaring no `variable` MUST be drawn as `content`, the role [Theming: Theme Variables](../theming/index.md#theme-variables) gives a surface's own text. An absent `variable` names that role rather than leaving the cell's appearance for the implementation to choose, so the bare-string shorthand and a cell declaring `content` render identically. What an absent `align` means is [Table Layout](#table-layout)'s to state, and it states it.
- Every string the grid draws or prints MUST have its control characters removed before it is measured, so text carrying a newline, a carriage return, or an escape sequence can neither break the layout apart nor reach a terminal as a command. This binds every plugin-supplied string without exception — a cell's text, a header, the empty message, the summary, a selecting request's message, and an action's label — and binds all three forms, because the guarantee [Printing](#printing) makes about what reaches the terminal cannot hold for only some of them, and a row is one line in a screen as much as in a terminal.
- The removal MUST also be applied to every string a driven grid presents through the select [Dialogs](../dialogs/) owns. The grid is where text the plugin did not author enters a list, so it is where the text is made safe.
- Text MUST be measured in cells rather than code units, so a row of wide or astral characters occupies the cells it will actually take. How many cells a character that is not one cell wide occupies is not this spec's to decide; see [UI: Open Questions](../ui/index.md#open-questions).
- A cell whose text is empty after that removal MUST render a placeholder rather than an empty column, and the placeholder MUST be `—`. The placeholder MUST NOT be substituted for an empty header, empty message, empty summary, or empty action label, which are the plugin's to leave blank.
- A string MUST NOT be trimmed, wrapped, re-cased, re-ordered, or otherwise rewritten beyond removing control characters.
- A grid's column count MUST be the largest number of cells any one of its rows supplies, or the number of headers where more headers are supplied than that. A row supplying fewer cells than that count MUST have its missing trailing cells rendered as the placeholder rather than having its row shortened.

#### Scenario: A cell carrying an escape sequence

- **GIVEN** a screen-clearing escape sequence in a cell's text, in a header, in the empty message, in the summary, and in an action's label
- **WHEN** the grid is drawn as a node, driven, and printed
- **THEN** no sequence reaches a terminal, every row and line keeps its shape, and the remaining text is drawn

#### Scenario: A cell of wide characters

- **GIVEN** a cell holds characters each occupying two cells
- **WHEN** the grid measures its column
- **THEN** the column is wide enough for the cells the text occupies on screen, not for its code-unit count

### Table Layout

- A table MUST align every cell of a column to one width, and that width MUST be the widest cell in the column, header included.
- Columns MUST be separated by a gap of two cells, and the final column MUST NOT be padded, so the grid never adds trailing whitespace to a line. That clause states what not padding the final column achieves; it binds the grid's own padding and nothing else. A cell's own trailing characters are preserved exactly as [Cell Values](#cell-values) preserves every other character it was handed, so a line whose last cell ends in spaces MUST still end in them. What a line MUST NOT carry is whitespace the grid put there.
- A cell declaring no alignment, or declaring `start`, MUST be padded to its column's width at its end; a cell declaring `end` MUST be padded at its start instead, so a column of counts lines up on its digits. Those two are the whole alignment vocabulary.
- A header row, when supplied, MUST be drawn once above the rows and MUST be emphasized relative to them: it is drawn as `strong`.
- A grid asked to draw no rows MUST show its supplied empty message, and MUST NOT show a header row over nothing.
- A summary, when supplied, MUST be drawn once beneath the rows, separated from them by a blank line, and MUST be de-emphasized relative to them: it is drawn as `muted`.
- A grid with no rows and a summary MUST show the empty message, then that same blank line, then the summary. The empty message stands where the rows would have been and is separated from the summary exactly as rows would have been, so the spacing beneath a grid does not change with whether it happened to have anything in it. A grid with no rows and no summary MUST show the empty message alone, with no trailing blank line.
- A grid with no rows that supplies no empty message MUST show nothing where its rows would have been, and MUST show a supplied summary alone with no leading blank line. The message is the plugin's to word, so a grid whose rows can never be empty MUST NOT be obliged to invent one, and there is nothing for a blank line to separate a summary from.
- When the width available is narrower than the table's natural width, the table MUST NOT re-wrap or re-flow a column in a way that changes which row a cell belongs to.

#### Scenario: Aligned columns

- **GIVEN** rows whose first cells are `alpha`, `b`, and `charlie-delta`
- **WHEN** the table is laid out
- **THEN** every second cell begins at the same column, two cells after the end of `charlie-delta`

#### Scenario: Empty grid

- **GIVEN** a grid with a header row and no rows, and the empty message `Nothing to show.`
- **WHEN** it is laid out
- **THEN** `Nothing to show.` is shown and no header row appears

#### Scenario: Empty grid with a summary

- **GIVEN** a grid with no rows, the empty message `Nothing to show.`, and a summary
- **WHEN** it is laid out
- **THEN** `Nothing to show.` is shown, then one blank line, then the summary

#### Scenario: Empty grid with no empty message

- **GIVEN** a grid with no rows, no empty message, and a summary
- **WHEN** it is laid out
- **THEN** the summary is the only thing shown

#### Scenario: The grid adds no trailing whitespace

- **GIVEN** any table whose last column's cells differ in width, none of them ending in a space
- **WHEN** it is printed
- **THEN** no printed line ends in a space

#### Scenario: A cell's own trailing spaces survive

- **GIVEN** a table whose last column holds a cell whose text ends in two spaces
- **WHEN** it is printed
- **THEN** that line ends in exactly those two spaces, whether or not the cell carries a hue

### Flow Layout

A flow is the same cells with no column meaning: a list of short items filling the width available.

- A flow's items MUST be the cells of its rows, flattened into one sequence in row order and, within a row, in cell order. A row of one cell therefore contributes one item, and a row of several contributes several. The rows are how a grid carries cells; only a table gives a row's shape any further meaning, so a flow MUST NOT reject a multi-cell row, MUST NOT join one into a single item, and MUST NOT pad rows out to a common length.
- A flow MUST place its items into as many equal columns as the width available affords, and MUST use one column when it affords no more.
- Items MUST read down each column before across, so a flowed list stays alphabetical down the page.
- Every item MUST be padded to the shared column width except the last on its line, so the grid adds no trailing whitespace here either. As in [Table Layout](#table-layout), that binds the padding alone: an item's own trailing characters are preserved, and only the whitespace the grid would have added is the whitespace it does not add.
- A flow MUST ignore a supplied header row and MUST ignore a cell's declared alignment, because its columns carry no per-column meaning and there is nothing for a cell to be aligned against; supplying either MUST NOT be an error. A cell's declared variable MUST still be honoured, because that is a property of the cell rather than of a column.
- A flow MUST draw the empty message and the summary exactly as [Table Layout](#table-layout) requires, so the two layouts differ only in how the cells are placed.

#### Scenario: Items flow down then across

- **GIVEN** six items and a width affording two columns
- **WHEN** the flow is laid out
- **THEN** the first three items form the left column and the remaining three the right

#### Scenario: A multi-cell row contributes several items

- **GIVEN** a flow of two rows, the first carrying the cells `alpha` and `beta` and the second carrying `gamma`
- **WHEN** the flow is laid out
- **THEN** it places three items in the order `alpha`, `beta`, `gamma`

### Static Grid

A screen with rows to show describes them as a `grid` node and the host draws them where [UI](../ui/) places the node.

- A `grid` node MUST draw exactly the lines its content lays out to, one line per row of cells, with every rule of [Cell Values](#cell-values), [Table Layout](#table-layout), and [Flow Layout](#flow-layout) holding for it.
- A table MUST be laid out at its natural width whatever space the node is given, under [Table Layout](#table-layout)'s rule against re-flowing. A table wider or taller than the space the node has is cut off at the edge of that space, as [UI: Cells and Layout](../ui/index.md#cells-and-layout) requires of every node.
- A flow MUST lay out against the width the node has: its declared `width`, or the width its parent leaves it. That width MUST be the only width a flow in a screen lays out against.
- A `grid` node MUST NOT answer keys, MUST NOT take focus, MUST NOT keep state between descriptions, and MUST NOT scroll. It draws the content of the description it is in, so a plugin changing that content sees the change in the next description.
- A cell's `variable` MUST be honoured, and resolved by [Theming](../theming/) as it is for any node that names one.
- A grid with nothing to draw — no rows, no empty message, and no summary — MUST draw nothing and occupy no lines.

#### Scenario: A flow follows the width it is given

- **GIVEN** a `grid` node holding a flow of six items in a space affording two columns
- **WHEN** the window is resized so that the space affords three
- **THEN** the items are placed into three columns, down each before across

#### Scenario: A table wider than its space

- **GIVEN** a `grid` node holding a table whose natural width exceeds the space the node has
- **WHEN** it is drawn
- **THEN** every row is still one line with its cells in their own columns, and what does not fit is cut off at the edge

### Printing

Printing is a command producing output and finishing. It is the grid's form for a [headless command](../plugin-system/index.md#plugin-commands), which has standard output and no screen.

- `tx.grid.print` MUST write the lines the layout produced to the command's standard output, each ended by a line break, in order with everything else the command writes there.
- `tx.grid.print` MUST be refused outside a headless command, with an error saying that a screen shows a grid as a node. It MUST therefore be refused on the web, where commands do not exist.
- Printing MUST write once and return. It MUST NOT read input, wait, or hold the terminal.
- The text printed MUST be identical whether standard output is a terminal or a pipe, given the same width, apart from the hues [Theming: Colour Enablement](../theming/index.md#colour-enablement) drops. Nothing about the output MUST depend on where it goes beyond that width and that colour decision.
- Printed output MUST NOT contain cursor-positioning, screen-clearing, or repaint escape sequences.
- What is printed MUST be the lines the layout produced, character for character. Nothing on the way to standard output MUST be allowed to change them: removing whatever trails a line would rewrite a cell's own characters, which [Cell Values](#cell-values) forbids.
- The width a printed grid lays out against MUST be the terminal width the command was given, per [Plugin System: Plugin Commands](../plugin-system/index.md#plugin-commands), and MUST be eighty columns when that width is not known, so a layout that depends on the width — the [flow](#flow-layout) — still produces one determinate answer through a pipe.
- Whether printed text carries colour MUST be decided by [Theming: Colour Enablement](../theming/index.md#colour-enablement) and by nothing else. A request's `colour` member MUST be passed to that decision unchanged; the grid gives it no meaning of its own.
- Printing MUST NOT require a terminal, so a grid remains printable when output is redirected.

#### Scenario: Piped output matches the terminal

- **GIVEN** a grid printed by a command on a terminal of eighty columns and the same grid printed with standard output piped and no width known
- **WHEN** both outputs are compared with hues removed
- **THEN** they are identical

#### Scenario: Printing leaves the terminal alone

- **GIVEN** a command prints a grid and returns
- **WHEN** the output is inspected
- **THEN** it carries no repaint or screen-clearing sequence and the scrollback above it is untouched

#### Scenario: Printing from a screen is refused

- **GIVEN** a plugin's screen calls `tx.grid.print` from a key handler
- **WHEN** the call is made
- **THEN** it fails with an error naming the `grid` node, and nothing is written anywhere

### Driven Grid

A driven grid lets the user choose a row. It is a `grid-select` node in a screen, or a request made with `tx.grid.select`.

- A driven grid MUST present its rows as the options of the select [Dialogs](../dialogs/) owns, so movement, filtering, the viewport, the cursor bar, the key hints, and cancellation behave exactly as [Dialogs: Selection](../dialogs/index.md#selection) and [Dialogs: Filtering](../dialogs/index.md#filtering) require, and this specification restates none of it.
- A `grid-select` node MUST behave as the select node [Dialogs](../dialogs/) owns given the same `id`, `focus`, `keyHints`, and size, with the grid's request mapped to a select request under the rules below. Focus and key routing are [UI: Keys](../ui/index.md#keys)'; how long the host keeps the node's state between descriptions is Dialogs'.
- A `grid-select` node MUST report through the screen's `event` handler: a completed selection as `{ id, type: "submit", result }`, where `result` is the selection, and a cancellation as `{ id, type: "cancel" }`.
- `tx.grid.select` MUST present the same request the way [Dialogs](../dialogs/) presents a requested select, MUST resolve with the selection, and MUST resolve to nothing when cancelled. It MUST be refused in a headless command, as a requested select is: a command that needs the user opens its screen.
- A row's cells MUST be presented as the multi-cell option [Dialogs: Select Request](../dialogs/index.md#select-request) owns, so alignment within a row is one contract rather than two.
- Every row MUST carry the value that identifies it, declared on the row rather than in a list parallel to the rows, so a row the caller cannot identify is unrepresentable rather than rejected. Row and action values are subject to the rule Dialogs states for every option value.
- A cell's declared `variable` MUST NOT survive into a driven grid: every cell of a selectable row is drawn as `content`, whatever role it declared. [Dialogs: Select Request](../dialogs/index.md#select-request) takes an option's cells as display text, and [Dialogs: Presentation](../dialogs/index.md#presentation) requires every column's cursor bar to be the inversion alone with no cell shaded differently beneath it; a per-cell role would have to be composed with that bar on the active row and would contradict it. A plugin that needs a row's state visible while selecting MUST put it in a cell's text.
- A cell's declared `align` MUST NOT survive into a driven grid either. [Dialogs: Select Request](../dialogs/index.md#select-request) takes an option's cells as plain display text and [Dialogs](../dialogs/) puts per-field alignment out of scope, so there is nothing on that side for a declared alignment to be expressed against; a selectable row's cells are aligned exactly as [Dialogs: Presentation](../dialogs/index.md#presentation) aligns the fields of a column and no further.
- A selecting request MAY declare headers, and they MUST be presented as the headers of the column [Dialogs: Select Request](../dialogs/index.md#select-request) owns, under that specification's rules for them; this specification restates none of them.
- The rows of a selecting request MUST be presented with the same column count and the same placeholder for a missing trailing cell that [Cell Values](#cell-values) fixes, so a set of rows differing in cell count is padded rather than rejected. [Dialogs: Select Request](../dialogs/index.md#select-request) requires every option of a column to declare the same number of cells, and the grid — which already has one column-count rule — MUST satisfy that rather than pass a ragged set of rows through to be rejected.
- A cancelled selection MUST report nothing but the cancellation and MUST have no other effect.

#### Scenario: Select a row

- **GIVEN** a driven grid of three rows
- **WHEN** the user moves to the second and confirms
- **THEN** the selection carries the value the plugin supplied for that row

#### Scenario: A cell's role does not survive selection

- **GIVEN** a row whose second cell declares the `danger` variable
- **WHEN** the same row is shown in a `grid` node and then in a `grid-select` node
- **THEN** the static cell is drawn as `danger` and the selectable one as `content`

#### Scenario: A driven node reports through the screen

- **GIVEN** a screen describing a focused `grid-select` node with the id `fleet`
- **WHEN** the user confirms a row, and on another occasion presses Escape at the rows
- **THEN** the screen's `event` handler receives one `submit` event for `fleet` carrying the selection, and on the other occasion one `cancel` event for `fleet`

### Row Actions

- A row MAY declare its own actions, and they MUST be presented as the sub-dialog that row opens, so acting on a row is the drilling [Dialogs: Sub-Dialog Columns](../dialogs/index.md#sub-dialog-columns) already owns. Actions are declared per row rather than once for the grid, so two rows MAY offer different ones and a row MAY offer none while its neighbour does.
- An empty action list MUST mean that the row declares no actions, exactly as omitting it does, and MUST NOT be rejected — the row resolves alone, by the rule below. This follows the principle [Dialogs: Select Request](../dialogs/index.md#select-request) states and this specification does not restate: emptiness is rejected only where it contradicts the declaration carrying it, and a row saying it has no actions contradicts nothing. It is also the shape a plugin computing actions per row will write, where a row offering none produces an empty list rather than an absent one. The same principle governs an empty header list, which means no headers, and an empty cell list, which is rejected there as a row that declared no cells at all.
- A selection MUST report which row was chosen and, when the chosen row declared actions, which action was chosen, so a plugin never has to infer one from the other and never has to reconstruct the row from the action.
- A row declaring no actions MUST resolve on the row alone, so a grid used only to pick something needs no action model. Its selection MUST carry no `action`, and an absent `action` on a selection MUST mean exactly that: the chosen row offered none. It MUST NOT be produced by a row that offered actions, because backing out of an actions column returns to the row list rather than selecting the row without one.
- The grid MUST NOT run, spawn, interpret, or name a command. What an action means belongs to the plugin that declared it.

#### Scenario: Act on a row

- **GIVEN** a driven grid whose rows declare the actions `connect` and `open logs`
- **WHEN** the user confirms a row and then confirms `connect`
- **THEN** the selection carries both that row's value and the `connect` action

#### Scenario: A row offering no actions

- **GIVEN** a driven grid whose rows compute their actions, leaving one row with an empty action list
- **WHEN** the user confirms that row
- **THEN** the selection carries that row's value and no action, and nothing was rejected

#### Scenario: Backing out of the actions

- **GIVEN** the actions for a row are on screen
- **WHEN** the user backs out
- **THEN** the row list is being driven again with its cursor where it was, and nothing has been selected

## Design

### Ownership

The host owns cell sanitation, width measurement, column and flow geometry, the empty and summary lines, the mapping of rows onto a select, and the one-shot print. The grid owns no subject matter: it never fetches, never parses a payload, never formats a date or a duration, and never decides what a row means.

It relies on three neighbours and re-implements none of them. [UI](../ui/) answers where a node goes and which node gets a key; [Theming](../theming/) answers what a variable looks like; [Dialogs](../dialogs/) answers how a list is driven.

### Why Geometry Is Pure

Widths, gaps, padding, alignment, flow placement, and the empty and summary lines are decided from values alone, so they are testable as pure functions rather than through a drawn frame. It is what makes a width bug a failing assertion on a number instead of a diff of a drawn panel, and it is what lets one set of rules serve a screen and a pipe.

### Why Formatting Is Not Here

A duration, a timestamp, a byte count, and a relative time are all things a plugin will want in a cell, and none of them belong to the grid. They are policy — how precise, in whose timezone, rounded which way — and a grid that decided them would be making a product decision on behalf of every plugin. The grid takes strings.

### Why One Owner for Three Forms

The three forms share every measurement decision and differ only in where the cells end up and whether the user drives them. Splitting them would duplicate the geometry, and the duplication would drift the moment one of them gained a column rule the others did not.

### Why Nodes and a Print

A plugin never holds a terminal. Its screen is a description, so the grid in a screen is a node the host draws and, when driven, answers keys for; its command has only standard streams, so the grid in a command is text. `tx.grid.print` is refused in a screen and `tx.grid.select` in a command because each would need the thing the other context has.

### After a Selection

The first thing a plugin will want to do with a chosen row is run something on it. The grid runs nothing and hands nothing over for that: a plugin that wants to run a program acts on the selection it was given through the `exec` capability, under [Plugin System: Capabilities](../plugin-system/index.md#capabilities).

## Constraints

- Sorting, grouping, filtering the supplied rows, pagination, and any query language are out of scope. A plugin supplies the rows it wants, in the order it wants them.
- Borders, rules, box drawing around a grid, zebra striping, and per-cell background fills are out of scope. A plugin that wants a frame puts the node in a box.
- Column spanning, row spanning, nested grids, wrapped multi-line cells, and per-row heights are out of scope; a row is one line.
- Caller-specified column widths, minimum or maximum widths, weights, and horizontal scrolling are out of scope.
- A static grid has no viewport. A plugin with more rows than fit shows a driven grid, or supplies only the rows it wants shown.
- Machine-readable output — JSON, CSV, TSV — is out of scope. A command that offers it writes it itself and never routes it through the grid.
- Value formatting of every kind is out of scope: durations, dates, relative times, numbers, byte sizes, and truncation policy for a plugin's own text.
- Activating a row with the pointer, column reordering, resizable columns, multi-row selection, and in-place editing of a cell are out of scope. Multi-row selection stays out of scope although [Dialogs: Multi-Select](../dialogs/index.md#multi-select) exists: a driven grid never declares a multiple column, and its selection carries no list of rows.
- Match highlighting within a cell is out of scope, as it is for [Dialogs](../dialogs/).
- Running, spawning, or supervising a process is out of scope; the grid reports a chosen action and nothing more.
- Printing exists only in a headless command and so only on the desktop. A driven grid exists only in a screen.

## Open Questions

- Whether `flow` earns its place before a shipped plugin needs it is undecided. It is specified because the grid is named for cells rather than tables and because a flowed list is the second-most-common shape a command shows, but nothing `tx` ships produces one today.
- Whether a grid SHOULD do anything at all when the width available is narrower than its natural width, beyond not re-flowing, is undecided. Dropping a column, eliding one, and — for a printed grid — letting the terminal wrap are all defensible, and the right answer likely depends on a real plugin's columns.
- Whether the placeholder for an absent value SHOULD be caller-supplied rather than fixed at `—` is undecided; fixing it keeps grids across plugins looking alike, which is the stronger default until someone has a reason.
- Whether a selection SHOULD be able to report that the user chose a row and explicitly declined every action, distinctly from cancelling, is undecided.
- Whether a selection SHOULD say that its chosen row offered no actions by something other than the absence of its `action` is undecided. The absence carries the meaning, and what the field holds when it is there is the plugin's own value — so nothing stops a plugin giving an action the very value a field that is not there reads as, and the two questions "is the field there" and "is what the field holds the absent value" then answer differently. They differ for that one plugin alone, which is what makes it hard to see: the second question is the one a reader asks by reflex, and it agrees with the first everywhere else. Two shapes would close it. A selection could name which of the two answers it is in a field every selection carries, whose values are this specification's rather than any plugin's — which distinguishes the two without reading `action` at all — at the cost of a longer reading in the commoner case, the one where an action was chosen. Or an action's value could be constrained so that it can never be the value an absent field reads as, which removes the case rather than making it representable and costs a plugin only a value it was unlikely to want. Reporting a separate flag saying whether the row offered actions is rejected rather than left open: it would be a second thing that can disagree with the first, which is the fault it was meant to cure. The first real plugin to use row actions would settle both which shape is worth its cost and whether the cost is worth paying.
- Whether a selectable row's cells SHOULD be able to carry their declared variable after all is undecided. The reason they cannot is [Dialogs](../dialogs/)' rule that a cursor bar is the inversion alone, and that binds only the active row; whether the rows behind it could keep their roles without the list reading as two different things is the open part.
- Whether the grid SHOULD offer a repeating select — return to the rows after the plugin has acted, as a file manager does — is undecided. A `grid-select` node that stays in the description after its event comes close; whether its cursor and filter should survive the event is Dialogs' state rule to answer.
- How many cells a character that is not one cell wide occupies is owned by [UI: Open Questions](../ui/index.md#open-questions). Whatever is decided there MUST be the one measure every form of the grid uses, and for printed text it MUST agree with what a terminal does, or [Printing](#printing)'s alignment fails for that character.

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [UI](../ui/)
- [Dialogs](../dialogs/)
- [Theming](../theming/)
- [Change 0057: Add Grid Nodes and Printing](../../changes/0057-add-grid-nodes-and-printing.md)
- [Change 0062: Deliver Pointer Events](../../changes/0062-deliver-pointer-events.md)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0057-add-grid-nodes-and-printing](../../changes/0057-add-grid-nodes-and-printing.md) |
| 2026-12-13 | Narrow the pointer exclusion to activating a row | [0062-deliver-pointer-events](../../changes/0062-deliver-pointer-events.md) |
