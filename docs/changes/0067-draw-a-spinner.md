# 0067: Draw a Spinner

## Summary

Add a `spinner` node: one cell showing an activity indicator that the host turns through `◐`, `◓`, `◑` and `◒`, one step every 125 milliseconds on its own clock, without running the plugin or asking for a description. Nothing is redrawn on a timer while no spinner is on screen, a spinner never delays input, tests read a known glyph for a clock they set, and a spinner's glyph copies as a space. Implements [UI: Animation](../specs/ui/index.md#animation), the `spinner` node of [UI: Description](../specs/ui/index.md#description), and what [UI: Drawing](../specs/ui/index.md#drawing) and [UI: Selection and Copying](../specs/ui/index.md#selection-and-copying) now say of a spinner's cell.

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0049, 0061, 0063

## Motivation

- A plugin waiting on a network response, a program or another plugin has nothing to show that it is working. To animate anything it would have to run on a timer and redraw its whole screen for one moving cell.
- [UI](../specs/ui/) left open whether a description could ask for animation, such as a spinner, without the plugin running a timer. The decision is a node the host animates, under the discipline the dialogs' caret and indicator already follow.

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

[UI: Animation](../specs/ui/index.md#animation), the `spinner` node and its bullet in [UI: Description](../specs/ui/index.md#description), the spinner's cell in [UI: Drawing](../specs/ui/index.md#drawing), and the spinner in the word and copy rules of [UI: Selection and Copying](../specs/ui/index.md#selection-and-copying) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Validating and laying out the node, choosing its glyph from the clock, painting it into its cell with the mark that the host drew it, and deciding when a spinner is on screen MUST be done in `tx-ui`, with no dependency on the UI framework, so they meet the coverage bar and behave the same on both targets. `tx-render` MUST only draw the cells it is given.
- The spinner MUST take its time from the clock `tx-ui`'s sessions already use for the dialogs' animations, and the session's next deadline MUST include the spinner's next step only while a spinner is on screen. Turning a spinner MUST redraw from the description the session already holds, never by asking the plugin.
- The mark a cell carries for a line glyph the host drew MUST cover a spinner's glyph as well, so selection copies it as a space and stops a word at it without a second rule.
- `plugins/api/tx.d.ts` MUST gain `SpinnerNode` in the `Node` union, in the same pull request as the host.
- The demonstration plugin MUST show a spinner, and one inside a row of text, on its drawing screen.
- `docs/manual/plugins.md` MUST describe the `spinner` node, its glyphs and step, that it runs without the plugin, and that other animation is the plugin's own, with new descriptions.

## Design

### Approach

`tx-ui` accepts `{ type: "spinner" }` with the members every styled, sized node has, lays it out as one cell, and paints the glyph for the clock's current time into that cell with the host-drawn mark and the node's style. While painting it notes whether any spinner's cell is visible; the session then offers, as its next deadline, the earlier of the dialogs' next blink and the spinner's next step. When that deadline passes, the session repaints the description it holds with the new time and hands the frame to the shell, exactly as a caret blink does, without calling the plugin.

### Decisions

- **Decision**: A node, `{ type: "spinner" }`, rather than a style member such as `spin: true`.
  - **Why**: A spinner is content — one glyph in one cell — not a way of drawing other content, and a node keeps its size and its cell plain. Its appearance comes from the style members every node already has.
  - **Alternatives considered**: A style member on text that cycles the text's characters, which makes the text's width and copying depend on the animation; a general animation member with frames and a rate, which hands plugins a timer in another form.
- **Decision**: The glyphs `◐`, `◓`, `◑`, `◒`.
  - **Why**: The bundled font has them, they read as rotation in a single cell, and they are distinct from every glyph the host already draws. The braille spinners common in terminals are not in the bundled font.
  - **Alternatives considered**: `|`, `/`, `-`, `\`, which reads as text and as a frame's lines; braille dots, which the bundled font lacks.
- **Decision**: One step every 125 milliseconds.
  - **Why**: A full turn of four glyphs every half second reads as motion without drawing the eye, coincides with each blink of a dialog's caret so the two share their redraws, and redraws one cell eight times a second.
  - **Alternatives considered**: 80 milliseconds, the common rate for ten-glyph terminal spinners, which with four glyphs spins too fast to read as calm; 250 milliseconds, which reads as stuttering.
- **Decision**: One phase for every spinner, from the host's clock.
  - **Why**: A description is replaced whole and a spinner in it has no identity to keep a phase with, so a phase per spinner would restart with every description and freeze a spinner on a screen that streams. One clock keeps every spinner steady and in step, and lets tests set the time.
  - **Alternatives considered**: A phase per spinner keyed by an id the plugin gives, which adds a member every plugin must remember for a case that never needs two phases.
- **Decision**: A spinner's glyph copies as a space and bounds a word.
  - **Why**: It is the host's decoration and changes moment to moment; text selected beside it keeps its columns, as it does beside a frame.
  - **Alternatives considered**: Copying the glyph shown at the moment of copying, which puts a meaningless character into copied text.

### Verification Gates

- The shell on each target is expected to draw a new frame when the session's deadline passes with no input, as it does for the dialogs' caret. The implementer MUST confirm in the browser test harness, under WebGPU and under WebGL 2, that a spinner's cell changes glyph over half a second with nothing delivered, and that the page draws no new frame for a second once the description holds no spinner, before relying on it.

### Non-Goals

- Other glyph sequences, rates, or a spinner the plugin styles beyond the members every node has.
- Progress bars, and any animation other than the spinner.
- Pausing animation for a user's reduced-motion setting.
- Showing a spinner on the approval screen or in a diagnostic.

## Tasks

- [x] The node in `tx-ui`
  - [x] Validate `spinner`; lay it out as one cell by one; paint the glyph for the clock's time into its cell with the host-drawn mark and its style
  - [x] The session's next deadline includes the spinner's next step only while a spinner's cell is visible; turning repaints without running the plugin; tests with the clock set for each glyph, the phase across replaced descriptions, no deadline once no spinner is visible or every one is cut off, and a key answered in the very next frame mid-step
  - [x] Selection copies a spinner's cell as a space and stops a word at it; tests beside text and beside a plugin's own `◐`
- [x] The shell on both targets
  - [x] `tx-render` draws the frames the session hands it at each deadline on the desktop and the web
  - [x] Browser scenarios under WebGPU and WebGL 2 for every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `SpinnerNode` in `Node`
  - [x] Show a spinner, and one inside a row of text, on the demonstration's drawing screen
  - [x] Describe the spinner in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## Shared Sections

This change and [0065](./0065-stream-fetch-responses.md) each add a requirement to [UI](../specs/ui/) — this one the Animation section and the spinner's place in Description, Drawing and Selection and Copying, 0065 a bullet in Screens — and each add a row to its changelog. Neither depends on the other. [0068](./0068-paste-into-screens.md) also adds a section and rows to the UI changelog, and depends on neither, nor they on it. Whichever lands later merges its changelog row beside the earlier's.

## References

- Spec: [UI](../specs/ui/), [Dialogs: Presentation](../specs/dialogs/index.md#presentation)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md), [0061-draw-shapes-and-layers](./0061-draw-shapes-and-layers.md), [0063-select-and-copy-text](./0063-select-and-copy-text.md)
