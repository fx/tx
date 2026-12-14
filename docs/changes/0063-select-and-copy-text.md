# 0063: Select and Copy Text

## Summary

Let the user select what is on any screen with the pointer and copy it as text: a drag selects a stream of cells, an Alt-drag a rectangle, a double click a word and a triple click a row; releasing copies, and so does Ctrl+Shift+C, which becomes a reserved key on every target. Line glyphs the host drew for frames and rules copy as spaces, while the same characters in a plugin's text copy as written, and any other key clears the selection. Implements [UI: Selection and Copying](../specs/ui/index.md#selection-and-copying), the reserved key in [Architecture: Application Shell](../specs/architecture/index.md#application-shell), and the selection highlight of [Theming: Highlights](../specs/theming/index.md#highlights).

**Spec:** [UI](../specs/ui/)
**Status:** draft
**Depends On:** 0061, 0062

## Motivation

- Everything `tx` shows is drawn, so nothing on screen can be selected: a user cannot copy an error from a diagnostic, an address from a plugin's screen, or a line of a transcript. A plugin can offer copying only through the `clipboard` capability, one action at a time, and only for text it decides on.
- [UI](../specs/ui/) left open whether text on screen should be selectable. The decision is that it is, by the host, on every screen.
- The prototype selected and copied on the desktop. It reserved Ctrl+Shift+C only in the renderer, named its highlight colour there, selected a word on a double click even over a click target so that the click's count of 2 never reached the plugin, highlighted a cell for a double click on a blank, and never ran on the web.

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

[UI: Selection and Copying](../specs/ui/index.md#selection-and-copying), the Ctrl+Shift+C reservation in [Architecture: Application Shell](../specs/architecture/index.md#application-shell) and [UI: Keys](../specs/ui/index.md#keys), and the selection highlight of [Theming: Highlights](../specs/theming/index.md#highlights) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The selection — its anchor and head, its stream and block shapes, the word and the row, what is shown, the copied text built from the frame's cells, and what clears it — MUST live in `tx-ui`, with no dependency on the UI framework, so it meets the coverage bar and behaves the same on both targets. It MUST extend the pointer state machine of [0062](./0062-deliver-pointer-events.md) rather than run beside it, so a press is decided once: a click, a moved press that selects, or a double or triple click that selects or is delivered.
- Ctrl+Shift+C MUST become a reserved key where the host maps key presses, beside F8, F9 and F10, on both targets, so it never reaches a plugin whichever renderer received it. The existing tests that reserved keys never reach a plugin MUST cover it, on both targets.
- The clipboard write MUST be the host's own, in `tx-render`, outside the `clipboard` capability's gate. On the web it MUST happen while the page is still handling the release or the key press that asked for it, because a browser honours a clipboard write only during the user's action.
- The selection highlight MUST be drawn from the theme's `selection` highlight; the renderer MUST NOT name its colour or opacity. The default value is the one [Theming: Default Theme Colours](../specs/theming/index.md#default-theme-colours) records.
- Root usage and the diagnostics MUST keep naming only F8, F9 and F10, as [Architecture: Application Shell](../specs/architecture/index.md#application-shell) now says.
- Whether a cell is a line the host drew MUST be read from the record [0061](./0061-draw-shapes-and-layers.md) keeps, never from the character the cell shows, for copying and for word boundaries alike.
- The demonstration plugin MUST show text inside boxes and beside rules, so selecting across them shows the line glyphs left out, and a text node holding its own `─`, which copies as written; its key hint MUST mention dragging to select and Ctrl+Shift+C.
- `docs/manual/plugins.md` MUST describe selecting and copying, that it needs no capability and tells the plugin nothing, and Ctrl+Shift+C beside the other reserved keys.

## Design

### Approach

The pointer state machine from [0062](./0062-deliver-pointer-events.md) gains a selection: a press records its cell and, with Alt held, the block shape; the first movement to another cell starts the selection and makes the press a drag; a second or third click away from any click target selects the word or the row at once. Releasing a drag, or a double or triple click that selected something, asks the shell to copy the text `tx-ui` builds from the frame now shown. Key presses pass the same machine first: Ctrl+Shift+C asks for a copy and goes no further, and any other key clears the selection before it is delivered as usual. The shell draws the theme's selection highlight over the selected cells.

### Decisions

- **Decision**: Selection is the host's, works on every screen, and is invisible to plugins.
  - **Why**: The user is reading the screen, whoever drew it; a diagnostic's message is the text most worth copying, and its plugin has failed. A plugin that learnt what was selected or copied would learn what the user took from other screens too.
  - **Alternatives considered**: A selection API for plugins, which every plugin would have to adopt and which a failed plugin cannot offer.
- **Decision**: Copy on release and on Ctrl+Shift+C, which is reserved even with nothing selected.
  - **Why**: Both are what terminals on Linux do. A key reserved only while something is selected would reach a plugin or not depending on state the plugin cannot see.
  - **Alternatives considered**: Ctrl+C while a selection exists, which takes a key plugins use and makes its meaning depend on a selection.
- **Decision**: Line glyphs the host drew and blank cells copy as spaces, and trailing spaces are removed from every row. A box-drawing character a text node supplied copies as itself.
  - **Why**: A frame never ends up in copied text, and text beside a frame keeps its column, as the prototype's tests showed. Deciding by the cell's record rather than its character keeps a plugin's own `─` or `│` in what the user copies.
  - **Alternatives considered**: Removing line glyphs outright, which joins the text on either side of a frame. Treating every box-drawing character as a line, which loses plugin text.
- **Decision**: A double or triple click over a click target is a click and selects nothing.
  - **Why**: A plugin that opens a row on a double click must receive the count of 2; the prototype selected a word instead, and the count never arrived. Text in a target is still selected by dragging.
  - **Alternatives considered**: Selecting and delivering both, which copies text the user did not mean to copy every time they open a row.
- **Decision**: A word is a run of cells showing a character other than a space, bounded by blank cells and line glyphs the host drew.
  - **Why**: It is what terminals select, and it needs no knowledge of a language's word boundaries.
  - **Alternatives considered**: Word boundaries from [Unicode Standard Annex #29](https://www.unicode.org/reports/tr29/), which would split an address or a path at its punctuation.
- **Decision**: Alt held at the press selects a rectangle.
  - **Why**: It is the common terminal convention. A window manager that takes Alt with a drag leaves the rectangle unavailable, which [UI: Constraints](../specs/ui/index.md#constraints) records.
  - **Alternatives considered**: Ctrl with a drag, which other terminals use and which a plugin's click handling would more often collide with.

### Verification Gates

- The browser test harness dispatches key presses below the browser's own shortcuts, so it cannot show that a browser lets the page take Ctrl+Shift+C; a browser may bind it to its developer tools. The maintainer confirms by hand, in each browser [Change 0050](./0050-add-the-web-target.md) tested, that the page receives it. A browser that withholds it fails the requirement that Ctrl+Shift+C is reserved and copies on every target, and this change cannot be completed in that state: stop and report to the maintainer. Only a maintainer's decision, recorded as an amendment to [Architecture: Application Shell](../specs/architecture/index.md#application-shell) and [UI: Keys](../specs/ui/index.md#keys) — another key, or a documented exception on the web — can change the requirement. Copying on release does not depend on the key and is unaffected, but it does not satisfy the requirement in the key's place.
- Copying on the web goes through the browser's asynchronous clipboard, which needs a secure context and the user's action. The harness serves the bundle from a local address, which browsers treat as secure; the implementer MUST read the clipboard back in the harness — granting the page clipboard access there — after a drag, a double click, a triple click, an Alt-drag and Ctrl+Shift+C, under WebGPU and under WebGL 2. If the write does not arrive, stop and report to the maintainer before working around it outside the framework.

### Non-Goals

- The Linux primary selection and pasting with the middle button, which [UI: Open Questions](../specs/ui/index.md#open-questions) keeps open.
- Selecting with the keyboard, extending a selection with Shift and a click, and scrolling while dragging.
- Copying styled text, or anything but plain text.
- Telling a plugin about a selection, or letting a plugin select.
- Touch input.
- The `console`, `chat` and `fxchat` demonstration plugins.

## Tasks

- [x] Selection in `tx-ui`
  - [x] Stream and block selection from a moved press, the same cells for a drag either way between two cells and for a rectangle to any corner; word and row from a double and a triple click away from click targets; nothing for a double click on a blank or a line glyph; a text node's own box-drawing characters inside a word; clicks delivered with their count over a target
  - [x] The copied text: spaces for blanks and host-drawn line glyphs, a text node's `─` and `│` copied as themselves, whole two-cell characters, a space for either remaining cell of a two-cell character a later node painted half over, trailing spaces removed, rows joined by line feeds, nothing written when empty
  - [x] What clears the selection — any other key, a click without moving, a new selection — with the key still delivered; the selection kept on its cells across descriptions and cut to a smaller screen
  - [x] Ctrl+Shift+C as a reserved key on both targets, with the reserved-key tests extended
- [ ] The shell on both targets
  - [x] `tx-render`: the selection highlight from the theme, over the hover highlight and every other layer, images included, as [UI: Drawing](../specs/ui/index.md#drawing) orders them; the clipboard write on release and on Ctrl+Shift+C, inside the user's action on the web
  - [x] The theme's `selection` highlight with its default value in `tx-ui`
  - [x] Browser scenarios under WebGPU and WebGL 2 that read the clipboard back after each way of selecting, including a backward drag and an Alt-drag up and left, and across a text node holding `─` and `│` that come back as written, and that check Ctrl+Shift+C never reaches a plugin
  - [ ] Record the maintainer's confirmation that each tested browser lets the page take Ctrl+Shift+C, in the pull request
- [x] Demonstration and manual
  - [x] Text inside boxes and beside rules on the demonstration plugin's screen, and the key hint
  - [x] Describe selecting, copying and Ctrl+Shift+C in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None. Whether a selection should also become the Linux primary selection is open in [UI: Open Questions](../specs/ui/index.md#open-questions), and this change does not depend on the answer.

## References

- Spec: [UI](../specs/ui/), [Architecture](../specs/architecture/), [Theming](../specs/theming/)
- Related changes: [0050-add-the-web-target](./0050-add-the-web-target.md), [0061-draw-shapes-and-layers](./0061-draw-shapes-and-layers.md), [0062-deliver-pointer-events](./0062-deliver-pointer-events.md)
