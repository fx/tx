# Dialogs

## Overview

`tx` provides two dialogs to every plugin: a `select` — single-choice unless a column is declared [multiple](#multi-select) — and a single-field text `input`. The two compose when a select option is marked as user-provided. The host owns both: it draws them, animates them, and answers their keys, and a plugin supplies only what to offer and decides what the answer means.

Each dialog comes in two forms that are one dialog rather than two that could drift apart. A plugin's screen MAY ask a question and wait for the answer, with `tx.select` and `tx.input`; or it MAY place a dialog inside its own screen as a node of its [UI](../ui/) description and be told the answer as an event. Confirm and every other dialog are outside this specification.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0056](../../changes/0056-add-select-and-input-nodes.md) plans the work; [Change 0068](../../changes/0068-paste-into-screens.md) plans the further paste shortcuts and pasting on the web.

## Background

A plugin does not draw and shares no objects with the host, per [Plugin System](../plugin-system/) and [UI](../ui/). It describes its screen as plain data and the host draws it. A dialog is therefore something the host does on a plugin's behalf: the plugin hands over a request as plain data and receives a result as plain data.

The host owns dialogs because a list with a filter, a cursor, a scrolling window, nested columns and key hints is a lot of behavior to get right, and most plugins are built from it. Owning it once gives every plugin the same keys and the same look, keeps key handling out of the plugin's isolate, and leaves the plugin only what it must decide: what to offer and what the answer means.

## Requirements

### Dialog Forms

Conceptual shape:

```ts
type TextField = {
  readonly type: "text"
  readonly name: string
  readonly message: string
  readonly initialValue?: string
}

type SelectOption<T> = {
  // Exactly one of `label` and `cells`, never both and never neither, and the
  // same one on every option of a column; the Select Request rules own this.
  readonly label?: string
  readonly cells?: readonly string[]
  readonly value: T
  readonly fields?: readonly TextField[]
  readonly dialog?: SelectRequest<T> | TextField
  // A pre-tick, accepted only in a column declaring `multiple`.
  readonly selected?: boolean
}

type SelectRequest<T> = {
  readonly message: string
  readonly options: readonly SelectOption<T>[]
  readonly headers?: readonly string[]
  readonly filter?: "typed" | "always"
  readonly expand?: "enter" | "tab"
  // Per column, like `headers` and `filter`.
  readonly multiple?: boolean
}

type SelectResult<T> = {
  readonly value: T
  readonly values: Readonly<Record<string, string>>
  readonly selected: readonly T[]
}

type InputRequest = {
  readonly message: string
  readonly initialValue?: string
}

// Promise forms: members of the `tx` object.
select<T>(request: SelectRequest<T>): Promise<SelectResult<T> | undefined>
input(request: InputRequest): Promise<string | undefined>

// Node forms: members of the UI `Node` union. `Sizing` is UI's.
type SelectNode<T = unknown> = Sizing & {
  readonly type: "select"
  readonly id: string
  readonly request: SelectRequest<T>
  readonly focus?: boolean
  readonly keyHints?: boolean
}

type InputNode = Sizing & {
  readonly type: "input"
  readonly id: string
  readonly request: InputRequest
  readonly focus?: boolean
  readonly keyHints?: boolean
}

// What a node form reports through `Screen.event`.
type DialogEvent =
  | { readonly id: string; readonly type: "submit"; readonly result: SelectResult<unknown> | string }
  | { readonly id: string; readonly type: "cancel" }
```

The exact structural representation MAY vary, but it MUST preserve the owned contracts above.

- The host MUST provide exactly two dialogs, `select` and `input`, each in a promise form and a node form; confirm and every other dialog are outside the contract. [Plugin System: Plugin API](../plugin-system/index.md#plugin-api) owns the `tx` object the promise forms are members of, and [UI: Description](../ui/index.md#description) owns the description the node forms are members of.
- Every rule of this specification MUST hold for both forms alike. Where a rule says a dialog *resolves with* a result, the promise form's promise resolves with it and the node form reports one `submit` event carrying it; where a rule says a dialog *cancels* or *resolves with `undefined`*, the promise resolves with `undefined` and the node reports one `cancel` event. Where a rule says a request is *rejected*, the promise form's promise rejects before anything is shown, and a description carrying the node form is invalid as a whole under [UI: Description](../ui/index.md#description), so nothing of it is drawn.
- Everything in a request and everything in a result MUST be plain data, option values included: a request crosses from the plugin to the host and a result crosses back, each as a copy. A request holding anything that is not plain data MUST be rejected. A result's values are therefore equal to the values the plugin supplied, never the same objects.
- A promise form MUST be available to a plugin's screen only, and only while that screen is the one being shown. A plugin answering a call from another plugin under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities) is not showing a screen, so both promise forms MUST be refused there. The host MUST show the dialog over that plugin's screen, drawing only the dialog's own cells as [Presentation](#presentation) defines them, so the latest description stays visible everywhere else. While it is open the dialog MUST be offered every key that would otherwise be delivered to the plugin, and no key MUST reach the screen's `key` handler or a focused node of its description; the keys [Architecture: Application Shell](../architecture/index.md#application-shell) reserves stay the host's.
- A promise-form dialog MUST measure against the whole space the plugin's screen has, and MUST always draw its key hint line. Once it settles, the host MUST ask the screen for a new description, as [UI: Screens](../ui/index.md#screens) requires after an asynchronous result.
- A plugin MUST NOT have more than one promise-form dialog open at a time: calling `tx.select` or `tx.input` while one is open MUST reject without disturbing the open one.
- In a headless command both promise forms MUST be refused with an error stating that a command cannot show a dialog. A command that needs to ask hands over to its screen, per [Plugin System: Plugin Commands](../plugin-system/index.md#plugin-commands).
- A dialog MUST NOT act on its outcome. What a selection, a submitted value, or a cancellation means belongs to the plugin.
- [Dialog Nodes](#dialog-nodes) owns what is particular to the node form: identity, focus, size, and events.

#### Scenario: A screen asks and waits

- **GIVEN** a plugin whose key handler calls `tx.select` with three plain options and stores the answer when the promise resolves
- **WHEN** the user presses that key, then Down and Enter
- **THEN** the select appears over the plugin's screen, Down and Enter are not delivered to the screen's `key` handler, the promise resolves with the second option's value, and the screen is described again showing the stored answer

#### Scenario: A command cannot show a dialog

- **GIVEN** a plugin's headless command
- **WHEN** it calls `tx.select` or `tx.input`
- **THEN** the call is refused with an error, nothing is drawn, and the command keeps running

#### Scenario: A second question while one is open

- **GIVEN** a plugin with a promise-form select open
- **WHEN** an asynchronous continuation of that plugin calls `tx.input`
- **THEN** that call rejects and the open select is unchanged

### Select Request

One principle settles every empty list a caller can pass, here and in the specifications that build on this one: **an empty collection MUST be rejected where its emptiness contradicts the declaration carrying it, and MUST mean "none" where it does not.** A list is not harmless merely because it is empty; what decides is whether the caller has said two things that cannot both be true. Declaring a select and supplying no options, or marking an option as collecting input and supplying no fields, are each a statement contradicted by its own contents. Supplying no headers is not: a caller saying a column has none has said one coherent thing, and a rule already says what that means.

- A select request with no options MUST be rejected, because a select with nothing to select asks the reader for nothing.
- A select MUST show the request message and the display text of every option the [filter](#filtering) leaves visible and the [viewport](#viewport) has room for.
- A select MUST treat an option's display text as display text and option values as opaque values.
- An option MUST declare either one label or a list of cells, and MUST NOT declare both or neither; a request violating that MUST be rejected. An empty cell list is not a list of cells, so an option declaring one has declared neither and is rejected by this rule already; no separate validation of an empty cell list MUST be added, and none is needed.
- Every option of one column MUST declare the same one of those two shapes. A column mixing label options with cell options MUST be rejected: a label is not a one-cell row, and treating it as one would put a lone label into a field measured against cells that mean something else. Each column decides its own shape independently, exactly as it decides its own headers, so a column of labels MAY open a column of cells and the reverse.
- An option declaring cells MUST have its cells aligned into fields shared with every other option of its column, as [Presentation](#presentation) requires, so a column of cells reads as a table rather than as padded labels.
- A column of cell options MUST declare the same number of cells on every one of them, and a request violating that MUST be rejected.
- A request MAY declare headers for its own column, and headers MUST be accepted only on a column of cell options and MUST match those cells in number; a request violating either MUST be rejected. An empty header list MUST mean that the column declares no headers, exactly as omitting it does, and MUST NOT be rejected: nothing about a column of cells claims it has headers, so declaring none contradicts nothing.
- A select MUST preserve option order and MUST NOT remove options whose display text or values repeat.
- The first option MUST be active when the dialog opens.
- An option that declares no fields MUST be a plain option, and an option that declares fields MUST be a user-provided option.
- A request in which an option declares an empty field list or repeats a field name within that same option MUST be rejected. The empty list is rejected because an option declaring fields is a user-provided option by the rule above it, and one that collects nothing is that declaration contradicting itself.

#### Scenario: Invalid empty request

- **GIVEN** a caller supplies an empty options array
- **WHEN** it calls `tx.select`
- **THEN** the call rejects before anything is shown

#### Scenario: Duplicate options remain available

- **GIVEN** two options have equal labels or values
- **WHEN** the dialog is shown
- **THEN** both appear in their supplied positions and can be selected independently

#### Scenario: Invalid field declaration

- **GIVEN** an option declares two fields sharing one name, or an empty field list
- **WHEN** the caller calls `tx.select`
- **THEN** the call rejects before anything is shown

#### Scenario: Invalid cell declaration

- **GIVEN** a column whose options declare differing numbers of cells, or an option declaring both a label and cells or neither, or a column mixing label options with cell options, or headers declared on a column of labels, or headers whose count differs from its column's cells
- **WHEN** the caller calls `tx.select`
- **THEN** the call rejects before anything is shown

#### Scenario: A value that is not plain data

- **GIVEN** a request one of whose option values is a function or a class instance
- **WHEN** the caller calls `tx.select`
- **THEN** the call rejects before anything is shown

#### Scenario: Cells align across a column

- **GIVEN** a column of options whose first cells are `alpha`, `b`, and `charlie-delta`
- **WHEN** the dialog is shown
- **THEN** every option's second cell begins at the same cell column

### Selection

- Up and Down MUST move the active option by one position among the visible options and MUST keep it at the first or last visible option when movement would pass that boundary.
- Home and End MUST make the first and the last visible option active.
- Page Up and Page Down MUST move the active option by the number of option rows the [viewport](#viewport) shows, clamped at the first and last visible option.
- Enter on a plain option declaring no sub-dialog MUST confirm the selection and resolve with a result carrying the exact value belonging to that option, no collected values, and the `selected` list [Multi-Select](#multi-select) defines; [Sub-Dialog Columns](#sub-dialog-columns) governs Enter on an option that declares one.
- Escape before a selection is confirmed MUST cancel the dialog and resolve with `undefined`; after confirmation the outcome is fixed, and [Presentation](#presentation) bounds how long settlement may take. Escape is the only cancel key.
- Printable input — a key that types a character, pressed without Ctrl, Alt, or Meta — MUST always reach the [filter](#filtering), except the Space keystroke a [multiple column](#multi-select) takes for ticking; apart from that one key, there is no state of an open list in which typing leaves the dialog unchanged.

Every option is visible while the filter text is blank; [Filtering](#filtering) defines visibility otherwise.

#### Scenario: Select a value

- **GIVEN** a dialog with three plain options and the first active
- **WHEN** the user presses Down and then Enter
- **THEN** the select resolves with a result whose value is the second option's value and whose collected values are empty

#### Scenario: Movement stops at a boundary

- **GIVEN** the last option is active
- **WHEN** the user presses Down
- **THEN** the last option remains active

#### Scenario: Jump to the end

- **GIVEN** a dialog with thirty options and the first active
- **WHEN** the user presses End, then Page Up
- **THEN** the last option becomes active, and then the option one viewport height above it

#### Scenario: Cancel

- **GIVEN** a selection dialog is open
- **WHEN** the user presses Escape
- **THEN** the select resolves with `undefined`, and the plugin and the application keep running

### Filter Request

- Filtering MUST always be live: typed text MUST narrow the list in every column and whatever the list's length. There MUST be no setting that makes typing do nothing.
- A select request MAY carry a `filter` setting of `"typed"` or `"always"`, and an omitted setting MUST mean `"typed"`. It MUST decide only whether the filter is on screen before anything has been typed into it.
- `"typed"` MUST keep the filter off screen until something is typed into it, and `"always"` MUST show it from the moment the dialog opens.
- The setting belongs to the request it is written on: a nested sub-dialog request MUST decide its own column's filter, and an omitted setting MUST mean `"typed"` there too. Unlike the `expand` binding, it MUST NOT be read from the root request for every column.

#### Scenario: Typing brings the filter up

- **GIVEN** a request with no `filter` setting
- **WHEN** the dialog opens and the user types `a`
- **THEN** the filter was not on screen before the keystroke, is after it, and the options are narrowed to those matching `a`

#### Scenario: Filter shown before a keystroke

- **GIVEN** a request with `filter: "always"`
- **WHEN** the dialog opens
- **THEN** the filter is on screen with no text in it

### Filtering

- The filter MUST be the element that receives typed text from the moment the dialog opens, with no key moving focus to or from it.
- Printable input, Backspace, and pasted text MUST edit the filter text exactly as they edit a [text input's](#text-input) value, except the Space keystroke a [multiple column](#multi-select) takes for ticking.
- The dialog MUST show the current filter text once there is any, and MUST show it in a place whose appearing and disappearing moves no option row.
- The filter's terms are the whitespace-separated pieces of its text; an option MUST be visible when every term occurs within its display text under a case-insensitive comparison, or when the option declares fields.
- What an option's display text is follows the shape it declared, and matching follows that: on an option declaring a label, every term MUST be matched against that label; on an option declaring cells, every term MUST be matched against each cell individually rather than against the cells joined together, and the option MUST be visible when every term occurs within at least one of its cells — so a term never matches by spanning the gap between two cells. Every option of one column declares the same one of those shapes, so no column mixes the two readings. Headers MUST NOT participate in matching.
- Visible options MUST keep their supplied order; the filter MUST NOT rank, reorder, or deduplicate them.
- Whenever the filter text changes, the first visible option MUST become active.
- When no option is visible, the dialog MUST indicate that nothing matches, Enter and navigation MUST do nothing, and cancellation MUST remain available.
- Escape MUST cancel the dialog even while the filter text is non-empty; it MUST NOT clear the filter instead.
- Once field collection begins, the filter MUST stop accepting input alongside option navigation.
- The filter text MUST NOT appear in the result.

#### Scenario: Type to narrow, then select

- **GIVEN** a dialog listing `Alpha`, `Beta`, `Gamma`, and `Alphabet`
- **WHEN** the user types `alp` and presses Enter
- **THEN** only `Alpha` and `Alphabet` were visible, in that order, and the select resolves with `Alpha`'s value

#### Scenario: Terms match cells individually

- **GIVEN** a column of cell options, one of which carries the cells `alpha` and `beta`
- **WHEN** the user types `alphab`
- **THEN** that option is not visible, because no single cell contains the term

#### Scenario: Several terms in any order

- **GIVEN** a dialog listing `release branch`, `branch backup`, and `main`
- **WHEN** the user types `branch rel`
- **THEN** only `release branch` is visible

#### Scenario: Backspace widens the match

- **GIVEN** the filter text `gam` leaves only `Gamma` visible
- **WHEN** the user presses Backspace three times
- **THEN** every option is visible again and the first is active

#### Scenario: A user-provided option stays reachable

- **GIVEN** a dialog whose last option is `Other…` with a text field
- **WHEN** the user types `zzz`
- **THEN** `Other…` is the only visible option, and it is active

#### Scenario: Nothing matches

- **GIVEN** a dialog with plain options only
- **WHEN** the user types text no label contains and presses Enter
- **THEN** the dialog shows that nothing matches, stays open, and Escape still resolves `undefined`

#### Scenario: Navigation survives the filter

- **GIVEN** the filter text leaves three options visible
- **WHEN** the user presses Down twice
- **THEN** the third visible option is active, whatever its position in the supplied list

### Viewport

The height this section measures against is the height the dialog has: for the promise form, the rows of the plugin's screen; for the node form, the rows [UI: Cells and Layout](../ui/index.md#cells-and-layout) gives the node.

- A select MUST show at most ten option rows at once, and fewer so that the dialog as a whole — its edges, its key hint line where one is drawn, and any entry panel beneath its frame — fits the height it has. The budget MUST count a hint line row only where one is drawn: where [key hints are off](#dialog-nodes), the row a hint line would have taken MUST go to the option rows. One row is the floor wherever the height affords one and something is visible to fill it; where the height cannot afford that row, or the filter has left nothing visible, the select MUST show no option rows at all, and MUST still draw its edges, still navigate, and still resolve with a choice it cannot draw.
- Wherever the select shows any option rows, the active option MUST be among them, and the window MUST move only as far as needed to keep it there. A window collapsed to no rows MUST keep the place it held, so the height growing back reopens it there rather than at the top of the list.
- When visible options exist above or below the window, the select MUST indicate that on that side together with how many are hidden there. The counts describe the rightmost column, which is the one taking keys and the only one scrolling.
- After the height it has changes, the window MUST reflect the new row count.
- Opening a sub-dialog MUST NOT cost the dialog any rows: the columns sit beside each other rather than over each other, so every column is windowed against the same height whatever the depth.
- The columns share one band of option rows, and the band is as tall as its tallest column. An entry panel appearing beneath the browser — a field under collection, or a text-field sub-dialog — MUST therefore shrink that band for every column rather than only for the one taking keys, because a column keeping a taller window would take the dialog past the height it has. Each column MUST return to the window it was left on once the band grows back, so the shrink costs no column its place in its own list.

#### Scenario: Long list opens at the top

- **GIVEN** a select with thirty options given forty rows
- **WHEN** the dialog opens
- **THEN** the first ten options are shown, the first is active, and the dialog indicates twenty more below

#### Scenario: Window follows the active option

- **GIVEN** the first ten of thirty options are shown
- **WHEN** the user presses Down ten times
- **THEN** the eleventh option is active, options two through eleven are shown, and the dialog indicates one above and nineteen below

#### Scenario: Height bounds the window

- **GIVEN** a select with thirty options, its key hint line drawn, given nine rows
- **WHEN** the dialog opens
- **THEN** it shows six option rows inside nine rows in all, and the active option is among them

#### Scenario: A height affording no option row

- **GIVEN** a select whose height is exactly its two edges and its hint line
- **WHEN** it is shown and the user presses Down and Enter
- **THEN** it shows no option rows, still draws its edges, and resolves with the second option's value

### Field Model

- A field MUST describe exactly one value the user supplies and MUST carry a type that discriminates it, a name that is unique within the option declaring it, and a message to display while it is collected.
- `text` MUST be the only field type available to callers.
- A field name MUST be an opaque key that identifies the collected value to the caller and MUST NOT be shown in place of the field's message.
- The fields of an option MUST form an ordered list whose order is the order they are collected in.
- A field's optional initial value MUST be the starting value when that field is collected, meaning exactly what it means for a standalone `input` request.

#### Scenario: Field names key the result

- **GIVEN** an option declares text fields named `owner` and `repository`
- **WHEN** the user supplies both values
- **THEN** the collected values are keyed by those names rather than by the messages displayed for them

#### Scenario: Field collected with an initial value

- **GIVEN** a chosen option declares a text field whose initial value is `origin`
- **WHEN** that field is collected
- **THEN** it starts with `origin` entered and editable, exactly as a standalone `input` request carrying that initial value would

### Text Input

- An input MUST show the request message and the current value.
- An input MUST begin with the request's initial value when one is supplied and MUST begin with an empty value otherwise.
- Printable input MUST append to the current value in typed order.
- A paste, under [UI: Paste](../ui/index.md#paste), which owns the paste shortcuts and where the pasted text comes from on each target, MUST append the pasted text whole, in order, with control characters — line breaks included — left out, so a pasted line break never submits. Pasting is the host's behavior: it MUST NOT give the plugin any access to the clipboard, and needs no capability.
- Backspace MUST remove the last character of the current value and MUST do nothing when the value is empty.
- Any other key MUST leave the value unchanged.
- Enter MUST resolve with the current value exactly as entered, including the empty string; whether an empty value is acceptable belongs to the plugin.
- Escape MUST cancel the dialog and resolve with `undefined`, so a caller can distinguish cancellation from an empty submission.
- An input MUST NOT trim, validate, or transform the value.

#### Scenario: Enter a value

- **GIVEN** an input dialog with no initial value
- **WHEN** the user types `main` and presses Enter
- **THEN** the input resolves with `main`

#### Scenario: Edit an initial value

- **GIVEN** an input dialog whose initial value is the four-character `main`
- **WHEN** the user presses Backspace five times and types `dev`
- **THEN** the fifth Backspace changes nothing, the shown value is `dev`, and Enter resolves with `dev`

#### Scenario: Empty submission differs from cancellation

- **GIVEN** an input dialog with an empty value
- **WHEN** the user presses Enter in one run and Escape in another
- **THEN** the first run resolves with the empty string and the second resolves with `undefined`

#### Scenario: A pasted line break does not submit

- **GIVEN** an input dialog with no value and a clipboard holding `ab`, a line break, and `cd`
- **WHEN** the user pastes
- **THEN** the value is `abcd`, the dialog stays open, and the plugin has learned nothing of the clipboard beyond what the user later submits

### User-Provided Options

- Choosing a user-provided option MUST collect its fields instead of resolving immediately, one at a time rather than together, using the text input behavior above.
- The dialog MUST NOT present a field before the preceding field is submitted, and MUST NOT accept option navigation once field collection has begun.
- After the last field is submitted, the select MUST resolve with a result carrying the chosen option's exact value and one collected value per declared field, keyed by that field's name.
- The result MUST let a caller tell the two kinds of option apart: a plain option carries no collected values, and a user-provided option carries exactly the field names it declared.
- Escape at any stage before the last field is submitted MUST discard every value collected for that option, and what it does next depends on where the option was chosen. For an option chosen at the leftmost column it MUST cancel the entire dialog and resolve with `undefined`. For an option chosen in a column [opened over it](#sub-dialog-columns), and for a text-field sub-dialog wherever it was opened, it MUST close that entry alone and return to the column that opened it, with that column as it was left. In neither case MUST the dialog return to an earlier field or expose a partial result. This rule is the one statement of what Escape does during entry; the hint wording in [Presentation](#presentation) follows it.

#### Scenario: Provide a value directly

- **GIVEN** a dialog offering two known branches and an option declaring one text field named `branch`
- **WHEN** the user chooses that option, types `release`, and presses Enter
- **THEN** the select resolves with a result carrying that option's exact value and the collected value `release` under `branch`

#### Scenario: Several requested values

- **GIVEN** a chosen option declares text fields named `owner` and `repository` in that order
- **WHEN** the dialog collects them
- **THEN** `owner` is prompted and submitted before `repository` appears, and the result carries both collected values

#### Scenario: Cancel during field collection at the leftmost column

- **GIVEN** the user has chosen a user-provided option at the leftmost column and submitted the first of its two fields
- **WHEN** the user presses Escape
- **THEN** the select resolves with `undefined`, the already collected value is discarded, and the option list is not presented again

#### Scenario: Escape during field collection in an opened column

- **GIVEN** the user has opened a sub-dialog column, chosen a user-provided option in it, and submitted the first of its two fields
- **WHEN** the user presses Escape
- **THEN** the entry closes, the collected value is discarded, the opened column is taking keys again as it was left, and the select stays open

### Sub-Dialog Columns

An option MAY declare a sub-dialog holding a nested select request or a single text field:

- An option declaring a sub-dialog MUST be marked in its list, and opening one MUST add a column to the right of the column it was opened from, inside the same dialog and inside the same frame.
- Enter MUST open the sub-dialog of an option that declares one, and MUST take an option that declares none. The right arrow MUST open a declared sub-dialog whatever the binding below, and MUST do nothing on an option declaring none.
- The root request MAY rebind opening from Enter to Tab, and an omitted `expand` setting MUST mean `"enter"` — the binding the rule above states. Under the Tab binding Enter MUST take an option whether or not it declares a sub-dialog, and Tab MUST open a declared one, as MUST Shift+Tab. The binding MUST be read from the root request alone and MUST apply to every column.
- Only the rightmost column MUST answer keys; the columns left of it MUST stay shown and ignore input until it closes.
- The left arrow MUST close the rightmost column and return to the one that opened it, and MUST do nothing at the leftmost column, where closing the dialog is Escape's alone.
- Escape with more than one column open MUST close only the rightmost and return to its parent with the parent's state unchanged; at the leftmost column it MUST cancel the dialog and resolve with `undefined`. [User-Provided Options](#user-provided-options) owns Escape while a field or a text-field sub-dialog is taking input.
- Completing a nested select column MUST resolve the whole select with a result carrying the completing option's exact value and every input value collected along the path, keyed by field name with the deeper submission winning a repeated name.
- Submitting a text-field sub-dialog MUST resolve the whole select with a result carrying the opening option's exact value and every input value collected along the path including the submitted text under its field's name, keyed by field name with the deeper submission winning a repeated name.
- Opening a sub-dialog MUST NOT change its parent's filter text or active option, and closing it MUST restore exactly what the parent showed before it opened.
- A request MUST be rejected when any reachable sub-dialog declares an empty options list, or when any reachable option declares an empty field list or repeats a field name within itself.
- A select that collects fields or opens sub-dialogs MUST be one dialog: it MUST NOT settle, report an event, or ask the plugin anything between its selection, its columns, and its field stages.

#### Scenario: Drill into a nested select

- **GIVEN** the active option declares a nested select whose second option is plain
- **WHEN** the user presses Enter, then Down, then Enter
- **THEN** the nested select opens as the column to its right and the select resolves with the second nested option's value

#### Scenario: Submit a text leaf

- **GIVEN** the active option declares a text-field sub-dialog named `tag`
- **WHEN** the user presses the right arrow, types `nightly`, and presses Enter
- **THEN** the select resolves with the opening option's value and the collected value `nightly` under `tag`

#### Scenario: Back out to the parent

- **GIVEN** a sub-dialog is open as the column right of its parent
- **WHEN** the user presses the left arrow or Escape
- **THEN** that column closes, the parent shows the same filter text and active option as before, and the select stays open

#### Scenario: An entry opened over a column names backing out

- **GIVEN** a text leaf, or a field of an option chosen in an opened column, is taking input
- **WHEN** the user reads the hint line under its panel and presses Escape
- **THEN** the line reads `Enter submit · Esc back`, and Escape closes that entry and returns to the column that opened it rather than cancelling the dialog

#### Scenario: Opening without a declaration does nothing

- **GIVEN** the active option declares no sub-dialog
- **WHEN** the user presses the right arrow
- **THEN** nothing opens and the dialog stays on the same option

### Multi-Select

A column MAY let the reader tick several of its options and take them together. Ticking is a property of one column rather than of the dialog, so a column browser can offer a multiple choice at one level and a single choice at another.

- A select request MAY declare `multiple`, and the setting MUST belong to the column it is written on, exactly as `headers` and `filter` do: a nested sub-dialog request decides its own column, and an omitted setting MUST mean the column is single-choice. Unlike the `expand` binding, it MUST NOT be read from the root request for every column.
- An option MAY declare `selected: true` to open ticked. That declaration MUST be accepted only on an option of a column declaring `multiple`, and a request declaring it anywhere else, at any reachable depth, MUST be rejected: a pre-tick in a column that cannot tick contradicts the column carrying it. `selected: false` MUST mean exactly what omitting it means and MUST NOT be rejected, because declaring that an option starts unticked contradicts nothing.
- In a multiple column, the Space keystroke — the Space key pressed with no modifier — MUST toggle the tick on the active option and MUST NOT reach the filter. With no option visible it MUST do nothing. Pasted text carrying a space MUST reach the filter whole, as [Filtering](#filtering) requires, and MUST tick nothing. In a column not declaring `multiple`, Space MUST remain printable input that reaches the filter.
- Every option of a multiple column MUST be tickable, an option declaring a sub-dialog or fields included. Ticking MUST NOT open a sub-dialog, collect a field, or move the active option, and the keys that open a sub-dialog MUST keep opening it.
- A tick MUST belong to the column it was made in. It MUST survive the filter hiding its option, and a column closed and re-opened from the same option within one dialog MUST show the ticks it was left with. Cancelling the dialog MUST discard every tick.
- Ticking MUST NOT add a way to complete the dialog. Completion MUST be reached only as [Selection](#selection), [User-Provided Options](#user-provided-options), and [Sub-Dialog Columns](#sub-dialog-columns) already require, and Enter confirming a plain option in a multiple column MUST run the confirmation flash [Presentation](#presentation) describes, as it does anywhere else.
- Every result MUST carry `selected`. It MUST hold the value of every ticked option of every column opened during the dialog, whether or not that column is still open when the dialog completes, ordered by column as the columns stand in the request — a column before the columns opened from its options, and siblings in the order of the options that open them — and within a column by supplied option order, ticked options the filter hides included. A column never opened holds no ticks, its pre-ticks included. Only when no opened column holds a tick MUST it instead be exactly the completing option's value alone: a tick in one column is enough for `selected` to hold the ticks alone, and a column holding none contributes nothing to it. A dialog declaring no multiple column therefore always resolves `selected` as that one value.
- `value` and `values` MUST keep their meaning when options are ticked: `value` MUST be the completing option's value whether or not it is ticked, and `values` MUST hold only the fields collected along the path to it, so a ticked option's own fields MUST NOT be collected.
- Every row of a multiple column MUST carry a tick cell at its start, before its label or its first cell, drawn as [Theming](../theming/)'s `marker` variable and as part of the cursor bar on the active row. A header row of a multiple column MUST be offset by the same cell, so each header stays over its field. The tick cell MUST NOT take part in [filtering](#filtering), and a column too narrow for its whole row MUST narrow its label or fields before the tick cell, because a row whose tick cannot be seen cannot be told ticked.

The tick cell is the tick glyph followed by one space: `■` on a ticked option and `□` on an unticked one. Reference rendering of a multiple column with the first and third options ticked and the second active, appearances omitted; the frame fits its content, as [Presentation](#presentation) requires, so it is as wide as its title needs:

```text
╔═ Which hosts? ═╗
║ ■ alpha        ║
║ □ beta         ║  ← cursor bar
║ ■ gamma        ║
║ □ delta        ║
╚════════════════╝
 ↑↓ move · Space tick · Enter select · type to filter · Esc cancel
```

#### Scenario: Tick two and take them

- **GIVEN** a multiple column listing `alpha`, `beta`, and `gamma` with the first active and nothing ticked
- **WHEN** the user presses Space, Down, Down, Space, and Enter
- **THEN** the select resolves with `gamma`'s value as `value`, `alpha`'s and `gamma`'s values in that order as `selected`, and empty collected values

#### Scenario: Nothing ticked takes the active option

- **GIVEN** a multiple column listing `alpha`, `beta`, and `gamma` with nothing ticked
- **WHEN** the user presses Down and Enter
- **THEN** the select resolves with `beta`'s value as `value` and as the only entry of `selected`

#### Scenario: A pre-tick is submitted without being touched

- **GIVEN** a multiple column whose second option declares `selected: true`
- **WHEN** the dialog opens and the user presses Enter
- **THEN** the second option is drawn ticked, and the select resolves with the first option's value as `value` and the second's alone as `selected`

#### Scenario: A pre-tick outside a multiple column is rejected

- **GIVEN** a nested sub-dialog request not declaring `multiple`, one of whose options declares `selected: true`
- **WHEN** the caller calls `tx.select`
- **THEN** the call rejects before anything is shown

#### Scenario: Space ticks rather than filters

- **GIVEN** a multiple column whose filter is empty
- **WHEN** the user types `a`, presses Space, and types `b`
- **THEN** the filter text is `ab`, and the option that was active when Space was pressed is ticked

#### Scenario: A pasted space still filters

- **GIVEN** a multiple column listing `release branch` and `main`
- **WHEN** the user pastes `rel br`
- **THEN** the filter text is `rel br`, only `release branch` is visible, and nothing is ticked

#### Scenario: A hidden tick is still taken

- **GIVEN** a multiple column listing `alpha`, `beta`, and `gamma` with `alpha` ticked
- **WHEN** the user types `gam` and presses Enter
- **THEN** `alpha` is not visible, and the select resolves with `gamma`'s value as `value` and `alpha`'s alone as `selected`

#### Scenario: Ticks across columns

- **GIVEN** a multiple root column whose first option is plain and whose second opens a multiple nested column
- **WHEN** the user ticks the first root option, opens the second, ticks the nested column's second option, and presses Enter on its first
- **THEN** `selected` holds the first root option's value and then the nested second option's value

#### Scenario: A tick in one column is enough

- **GIVEN** a single-choice root column whose first option opens a multiple nested column
- **WHEN** the user opens it, ticks its second option, and presses Enter on its first
- **THEN** the select resolves with the nested first option's value as `value` and the nested second option's value alone as `selected`

#### Scenario: Ticks survive backing out

- **GIVEN** a nested multiple column with one option ticked
- **WHEN** the user presses the left arrow and then opens the same option's sub-dialog again
- **THEN** the same option is drawn ticked

#### Scenario: Ticks in a closed column are taken

- **GIVEN** a single-choice root column whose first option opens a multiple nested column and whose second option is plain
- **WHEN** the user opens the nested column, ticks its first option, presses the left arrow, and presses Enter on the plain root option
- **THEN** the select resolves with the plain option's value as `value` and the nested first option's value alone as `selected`

#### Scenario: Ticks are taken in request order

- **GIVEN** a multiple root column whose first option is plain, whose second opens one multiple nested column, and whose third opens another
- **WHEN** the user ticks an option of the third option's column, backs out, ticks an option of the second option's column, backs out, ticks the first root option, and presses Enter on it
- **THEN** `selected` holds the first root option's value, then the tick from the second option's column, then the tick from the third's

#### Scenario: A column never opened contributes nothing

- **GIVEN** a single-choice root column whose second option opens a multiple nested column with a pre-ticked option
- **WHEN** the user presses Enter on the first root option without opening anything
- **THEN** `selected` is exactly the first root option's value

### Presentation

The look is Norton Commander's: framed panels, a title set into the frame, a full-width cursor bar, and a key bar underneath. Every width and height below is in cells, and "the width it has" and "the height it has" mean the space of the plugin's screen for the promise form and the space [UI: Cells and Layout](../ui/index.md#cells-and-layout) gives the node for the node form.

- Every dialog MUST be drawn inside a frame whose top edge carries its message as a title: the request message for a select or a standalone input, and the field's message for a field under collection.
- A select MUST use a double-line frame; a standalone input and a field under collection MUST use a single-line frame.
- Frame edges, the title, the key hints, the overflow counts, the filter prompt, the column divider, and a header row MUST be drawn as [Theming](../theming/)'s `chrome` variable; option cells, option labels, and entered text MUST be drawn as its `content` variable.
- The active option MUST be drawn as [Theming](../theming/)'s `cursor` variable spanning its column's full width. The rightmost column MUST take whatever width the title or the edges left the panel spare, so a select showing one column has its bar spanning the frame's whole inner width. Where a dialog node is on a background that already has the colour of the bar, the active option MUST be drawn with the bar's two colours exchanged, as [Theming: Theme Variables](../theming/index.md#theme-variables) states, its tick cell and its marker included.
- A dialog MUST resolve every appearance it draws through [Theming](../theming/) and MUST NOT choose a dim, an inversion, or a colour itself. That a dialog looks greyscale by default is the default theme's property rather than a prohibition this specification makes.
- The filter and the overflow counts MUST be set into the frame's own edges rather than drawn as rows of the panel: the filter into the bottom edge, the counts into the top and bottom edges on their right. Neither MUST cost the panel a row, and neither appearing nor disappearing MUST move an option row. The room the counts take MUST be held whether a count is showing or not, so the title does not resize as the reader scrolls. Both describe the rightmost column: it is the one taking keys, and it is the only one that scrolls.
- A key hint line MUST appear beneath the frame, except under a [dialog node](#dialog-nodes) whose `keyHints` is false, naming exactly the keys the dialog answers where the reader is: a select's names moving, ticking when the column taking keys is [multiple](#multi-select), opening when the row under the cursor leads somewhere, taking when that row can be taken, backing out once a column has been opened, typing to filter, and cancelling; an entry's names submitting and then whichever of backing out or cancelling Escape performs there. A dialog MUST draw exactly one such line however many columns it is showing, or none where key hints are off.
- Backing out and cancelling MUST NOT both be named. Above the leftmost column Escape backs out exactly as the left arrow does, so the line MUST name the two keys as the one thing they do there and MUST NOT promise a cancellation the dialog will not perform; cancelling MUST be named only at the leftmost column, where it is what Escape does. An entry's line MUST name whichever of the two [User-Provided Options](#user-provided-options) says Escape performs for it.
- The line names the keys the dialog answers in the mode it is in — leftmost column or a column opened over it, list or entry — and MUST NOT track momentary availability. Typing to filter MUST be named whether or not the filter is on screen, because typing always filters. Moving and taking MUST stay named when a filter has left nothing to move over or take, though both are no-ops in that state. A phrase that came and went as the reader typed would be one more thing moving under them, which is the churn the filter and the overflow counts were set into the frame's edges to stop; a mode changes only when the reader opens or closes a column, which they do deliberately.
- Every column of a select MUST be drawn inside one frame — the one the first level drew, and the only one however deep the reader goes — and a sub-dialog MUST NOT draw a border, an offset, or a shadow of its own. A text-field sub-dialog is not a column: it MUST be drawn as its own single-line panel beneath the frame, as a collected field is.
- The columns MUST be laid out left to right in the order they were opened, separated by a divider, and MUST share one band of rows so lists of different lengths start on the same row.
- An option declaring a sub-dialog MUST be marked on the right edge of its column, on the same edge for every marked row of that column, drawn as [Theming](../theming/)'s `marker` variable.
- A cell of an option MUST occupy exactly the width its field was measured at, by construction rather than by a later truncation of the row it sits in. A field too narrow to hold both its text and a marker MUST drop the marker rather than overrun, and the row-level truncation the frame performs MUST remain a guard against a panel narrower than its content rather than the thing that makes a cell fit.
- An option's cells MUST be aligned into fields shared by every option of its column, each field as wide as its widest cell in that column and its header where one is declared, separated by a fixed gap. A field whose text does not fit MUST be truncated at its end with an ellipsis, so a narrow dialog loses characters from a cell rather than shifting the fields after it.
- A declared header row MUST be drawn once at the top of its column's band, MUST NOT be selectable, MUST NOT be filtered, MUST NOT scroll with the options beneath it, and MUST cost the [viewport](#viewport) one option row of the rows it had.
- A column a sub-dialog has been opened from MUST keep showing what it was showing — the window its own filter text left it on, and its cursor bar on the choice it was left on — so the choices made on the way in stay readable beside the one being made now. The one thing that MUST move that window is the shared band shrinking under an entry panel, which shrinks it for every column at once, and the column MUST return to the window it was left on once the band grows back. It MUST be drawn at rest, with nothing on it animating. Its filter text and its hidden counts MUST NOT be drawn, because the edges that carry those belong to the column taking keys.
- Every column MUST draw its cursor bar identically: a column behind the driven one MUST NOT shade its bar or its label differently. Which column is being driven is said by where it sits — rightmost — and saying it a second time in a second way is what the reader has to unlearn.
- The frame's title MUST name the trail of the columns on screen.
- When the columns exceed the width available, the leftmost MUST be dropped first and the title MUST say that something was dropped. Dropping MUST stop at one column, which MUST be truncated to the width left rather than dropped.
- A frame MUST fit its content and MUST NOT exceed the width it has; a title or label wider than the inner width MUST be truncated at its end with an ellipsis rather than wrapped, and filter text or a value under entry wider than the inner width MUST keep its end visible, so the caret is never cut off.
- A dialog MUST draw only its own cells. A frame row — either edge, an option row, a header row, or a blank row of the band — MUST be drawn to its closing border however little content it carries. Where a hint line is drawn, it MUST be drawn from its first cell, the blank cell leading it included, to its last character. No cell beyond a row's own extent is drawn, so whatever lies there — the plugin's screen under a promise-form dialog, the surrounding nodes of a description — stays visible. An entry panel drawn beneath a select's frame MUST be drawn to its own frame and its own hint line where one is drawn, neither widening the select's rows nor widened by them.
- Twenty cells is the narrowest supported width: below it, a dialog MUST lay itself out as if it had twenty, and what does not fit is cut off as [UI: Cells and Layout](../ui/index.md#cells-and-layout) cuts off any content.
- Text entry and the filter MUST show a caret after the current text, and the caret SHOULD alternate between visible and hidden at an interval between 400 and 600 milliseconds while the dialog waits for input. Only a line still answering keystrokes MUST carry one: a filter that has stopped accepting edits because a field is being collected MUST keep its text and its prompt and give up its caret.
- Confirming a plain option SHOULD flash the active bar before the dialog settles; once confirmed, the dialog MUST settle within 250 milliseconds and MUST ignore every key, cancellation included, because the choice is already made.
- An overflow indicator SHOULD pulse between its `chrome` and `content` appearance at the caret's interval.
- Animations are the host's. The caret blink and the indicator pulse MUST NOT delay input: a keystroke MUST be reflected in the very next frame drawn regardless of their phase. Animating a dialog MUST NOT require the plugin to run.
- A dialog with no animated element on screen MUST NOT cause anything to be redrawn on a timer.
- No animation MUST outlive the dialog it belongs to.
- A rejected request MUST show nothing, frame included.

The glyphs are part of the contract, so tests and later changes have one source: the filter prompt is `›`, the caret is `█`, the overflow counts are `▲ N` on the top edge and `▼ N` on the bottom with `N` the hidden count, the no-match row reads `no match`, the marker on an option that opens a sub-dialog is `▸`, the divider between columns is `│`, the gap between the cell fields of one option is two spaces, and the trail in the title joins its columns with `›` and opens with `…` when columns have been dropped. The tick cell of a [multiple column](#multi-select) is `■` on a ticked option and `□` on an unticked one, followed by one space. The select hint line is assembled from `↑↓ move`, then `Space tick` when the column taking keys is multiple, then `→/Enter open` on a row that leads somewhere (`→/Tab open` under the Tab binding), then `Enter select` unless Enter opens that row, then `←/Esc back` once a column has been opened, then `type to filter`, then `Esc cancel` at the leftmost column only, joined with ` · `; the entry hint line reads `Enter submit · Esc cancel` where Escape cancels the dialog — a standalone input, and a field collected at the leftmost column — and `Enter submit · Esc back` where it backs out instead — a text leaf, and a field collected in a column opened over the leftmost one. An entry offers no left arrow of its own, so it names Escape alone where the select's line reads `←/Esc back`.

Reference rendering of a select given 80 cells of width and 9 rows of height, appearances omitted; the [viewport](#viewport) leaves six option rows because the dialog's other three rows — the two frame edges and the hint line — must fit alongside them. The filter and the counts are set into the edges the panel is already drawing, so neither takes a row:

```text
╔═ Which branch? ═════════════════ ▲ 1 ╗
║ release/1.4                          ║  ← cursor bar
║ release/1.5                          ║
║ release/1.6                          ║
║ release/2.0-rc                       ║
║ release/2.1                          ║
║ release/2.2                          ║
╚═ › rel█ ════════════════════════ ▼ 2 ╝
 ↑↓ move · Enter select · type to filter · Esc cancel
```

#### Scenario: Framed select with a title

- **GIVEN** a select whose message is `Which branch?`
- **WHEN** the dialog is shown
- **THEN** a double-line frame appears with `Which branch?` set into its top edge, the active option carries the cursor bar across the frame's inner width, and a key hint line follows the frame

#### Scenario: A header names its fields

- **GIVEN** a column of cell options declaring headers
- **WHEN** the reader scrolls the list
- **THEN** the header row stays at the top of the band, is never selected, and never narrows the list when the reader types

#### Scenario: A cell fits its field without rescue

- **GIVEN** a column narrowed until a marked option's field affords only one cell
- **WHEN** the row is laid out
- **THEN** its text occupies exactly one cell with the marker dropped, before the frame truncates anything

#### Scenario: Long label is truncated

- **GIVEN** a dialog given forty cells of width and an option label of sixty characters
- **WHEN** the dialog is shown
- **THEN** the frame is no wider than forty cells and the label ends in an ellipsis on one row

#### Scenario: Caret blinks without delaying input

- **GIVEN** an input dialog waiting for input
- **WHEN** the user types `x` while the caret is in its hidden phase
- **THEN** the next frame drawn shows `x` followed by the caret

#### Scenario: Selection flash stays within budget

- **GIVEN** a select with the second plain option active
- **WHEN** the user presses Enter and then Escape 50 milliseconds later
- **THEN** the active bar flashes, the Escape changes nothing, and the select settles with the second option's value within 250 milliseconds of the Enter

#### Scenario: Static dialog stays quiet

- **GIVEN** a select with three options, no filter on screen, and no overflow
- **WHEN** no input arrives for one second
- **THEN** nothing is redrawn and the plugin is not run

#### Scenario: A dialog covers only what it draws

- **GIVEN** a plugin's screen full of its own text, over which a promise-form select is shown whose hint line is wider than its frame, and later a promise-form input whose frame is wider than its hint line
- **WHEN** each is drawn
- **THEN** each frame row hides the screen's text up to its closing border and no further, and each hint line hides it from its first cell to its last character and no further

#### Scenario: An entry under a select covers its own width

- **GIVEN** a promise-form select over a screen full of text while it collects a field, once with the entry panel wider than the select's frame and once narrower
- **WHEN** it is drawn
- **THEN** the select's rows hide the screen's text up to the select's closing border, the entry's frame rows up to the entry's closing border, and its hint line up to its last character, and the screen's text shows beside the narrower of the two

### Dialog Nodes

A plugin whose screen is more than one question — a browser with a list beside a preview, a form with a prompt under a log — places a dialog inside its own [UI](../ui/) description. This section owns what is particular to that form; every other section applies to it through the substitutions [Dialog Forms](#dialog-forms) states.

- A `select` node and an `input` node MUST each carry an `id` and the `request` the promise form would take. [UI: Keys](../ui/index.md#keys) owns the rules an `id` obeys.
- A dialog node is an interactive node under [UI: Keys](../ui/index.md#keys), which owns routing: at most one node of a description is focused, a key is offered to it first, and a key it consumes does not reach the screen's `key` handler. `focus: true` marks the node as the one answering keys; an absent `focus` means it answers none.
- The keys a node consumes are decided by which key was pressed, not by whether it did anything where the reader is, so a screen can rely on them. A focused select MUST consume Up, Down, Home, End, Page Up, Page Down, Left, Right, Enter, Escape, Backspace, printable input, a paste, and — under the Tab binding only — Tab and Shift+Tab. A focused input MUST consume Enter, Escape, Backspace, printable input, and a paste. A node MUST NOT consume any other key: a key pressed with Ctrl, Alt, or Meta other than a paste shortcut, a function key, Tab under the Enter binding, and the arrow keys at an input all reach the screen's `key` handler.
- The host MUST keep a node's interaction state — active option, filter text, ticks, open columns, entered text, and the window each column is on — for as long as consecutive descriptions carry a node of the same type with the same `id` and a `request` equal in value to the previous one. A node whose `id` was not in the previous description, or whose `request` differs from the one last described under that `id`, MUST be a new dialog starting afresh, as MUST a node described again after a description that left it out. A change to `focus`, to `keyHints`, or to the space the node has MUST NOT restart it.
- A dialog MUST report at most one event. A `submit` event MUST carry exactly what the promise form would resolve with — a `SelectResult` for a select, the entered string for an input — and a `cancel` event MUST be reported where the promise form would resolve with `undefined`. Each event MUST carry the node's `id` and MUST be delivered through `Screen.event` once the dialog has settled.
- After its event, a node MUST consume no key, MUST run no animation, and MUST keep showing its last state until it becomes a new dialog. A plugin asks again by describing a new `id` or a different request.
- A node's size comes from [UI: Cells and Layout](../ui/index.md#cells-and-layout). Its content size is its frames fitted to their content together with its hint line where one is drawn: for an input, its frame's three rows and the hint line; for a select, what [Viewport](#viewport) shows with the ten-row maximum. Given a `width` or `height`, a node MUST lay itself out within exactly that, as [Viewport](#viewport) and [Presentation](#presentation) require of the height and width a dialog has, and a change in the space it has MUST be reflected the next time it is drawn.
- `keyHints` is optional and MUST default to true. With it false, the node MUST draw no key hint line under its frame, nor under any entry panel it collects a field or a text leaf in, and MUST be laid out in its frames' width alone; every other row it draws MUST be what it draws with it true. A plugin that turns it off owns telling the reader the keys.
- A node that is not focused MUST NOT answer any key, MUST draw no caret, and MUST run no animation; it MUST otherwise draw exactly what it would draw focused in the same state, in the same rows, hint line included where one is drawn, so moving focus moves nothing on screen. From the keystroke after it becomes focused, it MUST answer every key this specification gives it. A confirmation flash already under way MUST run out and report its `submit` event whatever `focus` becomes meanwhile, because the choice is already made.
- A description MAY carry several dialog nodes. Which one answers keys is the plugin's to say with `focus`, and each keeps its own state under its own `id`.

#### Scenario: A screen embeds a select

- **GIVEN** a description carrying a focused select node with `id` `branch`, forty cells wide and eight rows high, with three plain options
- **WHEN** the user presses Down and Enter
- **THEN** the cursor bar flashes, `Screen.event` is called once with `id` `branch`, type `submit`, and a result holding the second option's value, empty collected values, and that value alone as `selected`, and the screen's `key` handler was called for neither key

#### Scenario: Width bounds the frame

- **GIVEN** an input node thirty cells wide in a screen of 120 columns, with a message of sixty characters
- **WHEN** it is drawn
- **THEN** its frame is no wider than thirty cells and the title ends in an ellipsis

#### Scenario: Only the focused node takes keys

- **GIVEN** a description carrying two input nodes, the first focused and the second not
- **WHEN** the user types `x` and no further input arrives for one second
- **THEN** only the first shows `x`, and the second draws no caret at any time

#### Scenario: Focus moves nothing

- **GIVEN** an unfocused select node
- **WHEN** the next description marks it focused and the user presses Down
- **THEN** it occupies the same rows before and after, and the second option becomes active

#### Scenario: A new description keeps state

- **GIVEN** a select node whose filter text is `al`
- **WHEN** the screen is described again with the same `id`, an equal request built afresh, and a different width
- **THEN** the filter text and the active option are unchanged and the frame is laid out against the new width

#### Scenario: A changed request starts afresh

- **GIVEN** a select node whose filter text is `al` and whose second option is active
- **WHEN** the screen is described again with the same `id` and a request listing different options
- **THEN** the filter is empty, the first option is active, and the node may report an event again

#### Scenario: An invalid request fails the description

- **GIVEN** a description carrying a select node with an empty options list
- **WHEN** the host receives it
- **THEN** nothing of the description is drawn and the plugin fails as [UI: Failure Screen](../ui/index.md#failure-screen) describes, naming that node

#### Scenario: A finished node takes no more keys

- **GIVEN** a focused input node that has reported `submit` and is described again unchanged
- **WHEN** the user types and presses Enter again
- **THEN** no further event is reported, the drawn value does not change, and the keys reach the screen's `key` handler

#### Scenario: Cancel at the root

- **GIVEN** a focused select node with one sub-dialog column open
- **WHEN** the user presses Escape twice
- **THEN** the first Escape closes the column without an event, and the second reports one `cancel` event

#### Scenario: Keys the node does not use reach the screen

- **GIVEN** a focused select node under the default Enter binding, in a screen with a `key` handler
- **WHEN** the user presses Tab and then F2
- **THEN** the select is unchanged and `key` is called for both

#### Scenario: A select without key hints

- **GIVEN** a select node with thirty options, nine rows high, with `keyHints` false
- **WHEN** it is drawn and the user presses Page Down
- **THEN** it shows seven option rows inside nine rows in all, two edges and no hint line, the bottom edge counts twenty-three options below, no row names a key, and the eighth option becomes active

#### Scenario: An input without key hints

- **GIVEN** an input node with `keyHints` false above a row of the plugin's own text
- **WHEN** it is drawn
- **THEN** the input takes its frame's three rows and the row beneath its bottom edge shows the plugin's text

#### Scenario: An entry collected without key hints

- **GIVEN** a select node with `keyHints` false, collecting a field or showing a text leaf beneath its frame
- **WHEN** it is drawn
- **THEN** neither the select nor the entry draws a hint line, and a select with a long list and a height of 12 shows seven option rows rather than the six it shows with key hints

## Design

### Ownership

Dialogs are part of the host. The host validates a request, draws the dialog, keeps its state, animates it, and answers its keys; the plugin's isolate is not run between the request and the answer. [UI: Why Host-Owned Interactive Nodes](../ui/index.md#why-host-owned-interactive-nodes) gives the reason: the behavior is a lot to get right, every plugin should get the same one, and keeping key handling out of the isolate keeps it fast. The plugin decides whether cancellation is success, failure, or no action.

### Why Two Forms

A dialog is two things: the interaction — the list, the filter, the columns, the keys — and the occasion for it. A plugin that asks one question wants to say so in one line and wait, which is what `tx.select` and `tx.input` are. A plugin whose screen is built around a list wants the interaction as a part of that screen, sized and placed by its own layout and focused when it says so, which is what the nodes are. Both exist because the alternative to placing a dialog in a screen is re-implementing it there.

The plugin owns placement and focus because it is the only party that knows its own layout. A node that claimed the whole screen would cover a panel that has a third of it, and one that always took keys would answer keystrokes meant for the rest of the screen; the node's size, `focus`, and `keyHints` are the three things a plugin has to be able to say, and the last defaults to on so that a plugin that says nothing gets a dialog that tells its reader the keys.

### Why State Follows the Request

A description is rebuilt in full every time the host asks, so a node has no lifetime of its own to hang a filter or a cursor on. The `id` gives it one, and comparing requests by value lets a plugin rebuild the same request on every description without losing the reader's place. Treating a changed request as a new dialog keeps the state honest — a cursor on the third option means nothing once the options are different — and gives a plugin the one lever it needs to ask again: change the `id` or the request.

Reporting at most one event per dialog mirrors the promise form, which resolves once, so a plugin handles an answer the same way whichever form it used.

### Why Escape Is the Only Cancel Key

Keys arrive one at a time, as [UI: Keys](../ui/index.md#keys) delivers them, and a dialog consumes a fixed set chosen by which key was pressed. Escape is the cancel key. A key pressed with Ctrl, Alt, or Meta is not in that set, so Ctrl+C reaches the screen like any other modified key and a plugin is free to give it a meaning. Keeping the set fixed and small is what lets a screen with a dialog in it bind everything else.

Paste is the one place several characters arrive together. It is a deliberate act with its own rule: the host appends the text, leaves out control characters so a pasted line break cannot submit, and hands the plugin nothing but the eventual answer.

### Why Ticks Belong to a Column

`multiple` is per column for the reason `headers` and `filter` are: a column is its own request, and a browser whose levels list different things decides at each level whether several of them can be taken. Ticks are kept by the column they were made in, survive the filter because a reader narrowing to find the next thing to tick has not asked to lose the last one, and are taken from every column the reader opened, backed out of or not, so that one pass through a browser can tick in several branches: a filter dialog listing kinds of thing at its root and the things of each kind under them takes every kind's ticks on one Enter. Which column a value came from is the caller's to tell from the value it chose, which is what an opaque value is for. The completing option keeps its place as `value` and its path keeps its fields as `values`, so a caller that ignores `selected` reads a complete result; `selected` is a field of its own rather than a reuse of `values` because `values` already means the text collected along the path. Space is the tick key because it is the key every file manager and checkbox list uses, and taking it from the filter in a multiple column alone costs that column only the multi-term filter a typed space would have started.

### Composition

A caller that only needs a value asks for an input directly. A caller that offers known choices alongside "let me type it" declares the fields on the option that means that, so one dialog covers both. The host owns the transition between stages, which keeps the caller from stitching two dialogs together with its own cancellation handling in between.

Fields are the extension point. A field carries a discriminating type, so a later field kind is a new type rather than a new dialog or a second request shape, and [multi-select](#multi-select) reuses the same option and field declarations, adding only a column setting and a pre-tick. `text` is the only type that exists today; nothing about the model presumes the collection is a form, and nothing about it forecloses one.

Results carry the option's value and the collected values side by side because the two are different kinds of information: the value is opaque and the caller's own, while the collected values are strings the host gathered against names the caller chose. Merging them would require the host to interpret the caller's value.

### Why the Filter Is Plain

The filter has one job: let a user type a few characters and press Enter. That is why there is no focus model inside a dialog — the filter is always the thing typed text reaches, and arrows, Enter, and Escape keep the meanings they have in an unfiltered select. Substring matching on whitespace-separated terms is deliberately plain: it is predictable, needs no ranking, and every visible option keeps the position the caller gave it, so a list a caller ordered by relevance stays ordered by relevance under a filter. Options that declare fields are the caller's escape hatch, and a filter that could hide the escape hatch would defeat it, so they are always visible.

Filtering is always live because there is no second thing a printable character could sensibly mean at a list, and a reader who starts typing at one is asking for exactly one thing. What a caller can decide is only whether the filter takes up room before it has been used, which is a presentation question rather than a behavioral one — hence a setting about showing rather than about enabling.

### Why a Viewport

A bounded window is what makes a long list usable at all, filter or not, and it is what keeps drawing cost proportional to what is on screen rather than to the option count. The window scrolls minimally so the list does not jump under the cursor bar, and the indicators show how much is hidden so the user knows whether to keep scrolling or start typing.

### Why Norton Commander

The Norton Commander vocabulary — double-line panels, a title set into the frame, a cursor bar, a key bar — is familiar and reads well in a monospace grid without any colour. Speed is the constraint every visual choice answers to. Animations are confined to a blinking caret, a pulsing overflow indicator, and a bounded flash on confirmation; none may delay a keystroke, none run when nothing animated is on screen, and none outlive the dialog. The glyphs and hint wording are fixed here because tests assert on them; how they are drawn is the change documents' decision.

## Constraints

- Only `select`, `input`, their composition, and the two forms of each are in scope.
- Publishing the frame, its row and segment vocabulary, or any other drawing primitive is out of scope: a plugin shows a whole dialog or describes its own screen with [UI](../ui/) nodes.
- `text` is the only field type. Dropdown, checkbox, numeric, masked, and multi-line fields are out of scope, as is a form that presents several fields at once with focus movement between them. An option's cells are display text and are unrelated to fields: they collect nothing and take no focus.
- Field validation, required-field policy, defaults beyond an initial value, error messages, and re-prompting after a rejected value are out of scope; a caller validates what it receives.
- Caret movement, word or line deletion, copying or cutting from an entry, entry history, completion, and character masking are out of scope for text entry and for the filter. Pasting appends, and is the only clipboard interaction a dialog has. Selecting and copying what a dialog shows is the screen's, under [UI: Selection and Copying](../ui/index.md#selection-and-copying), not the dialog's.
- Fuzzy or prefix matching, match ranking, match highlighting, matching against option values, a caller-supplied matcher, an initial filter text, and a filter on an input are out of scope.
- Returning to an earlier stage, partial results, and any back-navigation key are out of scope, except that Escape and the left arrow close the rightmost sub-dialog column and return to the one that opened it.
- Multi-select beyond the per-column ticking [Multi-Select](#multi-select) owns — a cap on the number of ticks, select-all, and range ticking — is out of scope. Disabled or grouped options and caller-supplied option rendering are out of scope. Aligned cells and a header row are the only structure an option may have, and they are declared rather than drawn by the caller.
- Activating a row, opening a column or dismissing a dialog with the pointer, and touch input, are out of scope for 3.0.0. [UI: Pointer Input](../ui/index.md#pointer-input) delivers the pointer only to nodes that ask for it, and a dialog asks for none.
- Deciding an appearance is out of scope: [Theming](../theming/) owns the variables and the default theme.
- Per-field alignment, caller-specified field widths, per-field truncation policy, sorting or reordering by a field, and a header that can be activated are out of scope.
- A dialog in a headless command, more than one promise-form dialog at a time, and keeping a dialog's state across a reload of its plugin are out of scope. Several dialog nodes in one description are not concurrent dialogs in this sense: the plugin decides which one is focused.
- Where on the plugin's screen a promise-form dialog is placed is not specified.
- Accessibility of a drawn dialog is the gap [UI: Constraints](../ui/index.md#constraints) records for the whole interface.

## Open Questions

- A confirm dialog MAY be specified when a concrete plugin needs one.
- Further field types MAY reuse the field and option model when a concrete plugin needs them; none is specified here.
- Whether a multiple column SHOULD say how many of its options are ticked, and how many of those the filter hides, is undecided; the edges that could carry a count already carry the filter and the overflow counts.
- Whether an input SHOULD offer a form that can be submitted repeatedly, as a chat prompt would want, is undecided; today a plugin describes a new `id` for the next entry.
- Whether a reduced-motion preference SHOULD disable the caret blink, the indicator pulse, and the confirmation flash is undecided; all three are SHOULD-level, so adding one changes no MUST. [Theming](../theming/) is where such a preference would be resolved.
- Whether a filter that has been cleared back to empty should stay on screen for the column it was used in MAY be revisited once plugins present real lists.
- Whether a column left of the rightmost one SHOULD report its own hidden counts is undecided. Only the rightmost reports today, so a column behind it whose list runs past the band shows a list that stops without saying it was cut; the two edges have room for one column's pair, and a rule for the rest needs somewhere to put the numbers first.
- Highlighting the matched characters within a visible label MAY be specified later; it is presentation only and changes no result.
- Whether a column of cells SHOULD elide or drop a field, rather than truncating every field proportionally, when the dialog cannot afford the column is undecided; the answer likely depends on a real plugin's fields.
- Whether a header row SHOULD be repeated when a list is long enough to scroll past it is undecided; it does not scroll today, so the question is only whether a second one would ever help.
- How a row is activated, a column opened, and a dialog dismissed by pointer or touch is undecided, and waits on [UI: Open Questions](../ui/index.md#open-questions).
- Where a promise-form dialog SHOULD sit over the plugin's screen — centred, or anchored to a corner so it does not move as columns open — is undecided.

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [UI](../ui/)
- [Theming](../theming/)
- [Grid](../grid/)
- [Change 0056: Add Select and Input Nodes](../../changes/0056-add-select-and-input-nodes.md)
- [Change 0062: Deliver Pointer Events](../../changes/0062-deliver-pointer-events.md)
- [Change 0063: Select and Copy Text](../../changes/0063-select-and-copy-text.md)
- [Change 0068: Paste Into Screens](../../changes/0068-paste-into-screens.md)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0056-add-select-and-input-nodes](../../changes/0056-add-select-and-input-nodes.md) |
| 2026-12-12 | Correct the multiple-column reference rendering to the width a frame fitting its content gives | [0056-add-select-and-input-nodes](../../changes/0056-add-select-and-input-nodes.md) |
| 2026-12-13 | A dialog answers no pointer input while the rest of the screen may | [0062-deliver-pointer-events](../../changes/0062-deliver-pointer-events.md) |
| 2026-12-13 | Selecting and copying a dialog's text belongs to the screen | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | A paste is any of the paste shortcuts, or on the web any paste the page receives, as UI: Paste defines; an open dialog, and otherwise a focused select or input, still takes it before the screen, as before | [0068-paste-into-screens](../../changes/0068-paste-into-screens.md) |
| 2026-12-26 | The active option of a dialog node on a background in the colour of the cursor bar is drawn with the bar's two colours exchanged | — |
