# 0068: Paste Into Screens

## Summary

Let the user paste text into a plugin's own screen. A screen offers an optional `paste(text)` handler; Ctrl+V, Ctrl+Shift+V and Shift+Insert paste on every target, and on the web every paste the browser raises on the page does too, taking the text from the page's paste event and never reading the clipboard. An open dialog takes a paste first, and otherwise a focused select or input does, before the screen. Text delivered to `paste` keeps its line breaks as line feeds and its tabs, loses other control characters, and is dropped past 1 MiB. Pasting needs no capability, gives the plugin nothing else of the clipboard, and does not count as a key press for writing to the clipboard or opening a plugin. Implements [UI: Paste](../specs/ui/index.md#paste), the `paste` member of [UI: Screens](../specs/ui/index.md#screens), the paste shortcuts in [UI: Keys](../specs/ui/index.md#keys), what [Dialogs: Text Input](../specs/dialogs/index.md#text-input) and the consumed keys in [Dialogs](../specs/dialogs/) now say of a paste, and the paste row of [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0050, 0056, 0063

## Motivation

- A plugin's screen cannot take pasted text. Ctrl+V reaches it as the key `v` with Ctrl, and a plugin that wants the clipboard's text, such as a chat plugin taking a pasted prompt or a plugin taking a pasted API key, has no way to get it short of making the user retype it into a dialog.
- Pasting into a dialog does not work on the web today. The shell reads the clipboard when Ctrl+V is pressed, and a browser gives a page no clipboard text at that moment, so the dialog receives nothing. A browser hands the page the text only inside its paste event.
- Ctrl+Shift+V and Shift+Insert, the paste keys of terminals on Linux, reach the plugin as ordinary keys.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Capabilities MUST be tested on their refusal paths, not only their grant; here, the clipboard write and the opening of a plugin while a plugin answers `paste`.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Paste](../specs/ui/index.md#paste) and its scenarios, the `paste` member and the description after a paste in [UI: Screens](../specs/ui/index.md#screens), the paste shortcuts in [UI: Keys](../specs/ui/index.md#keys), the paste rules of [Dialogs: Text Input](../specs/dialogs/index.md#text-input) and the consumed keys in [Dialogs](../specs/dialogs/), and the paste bound in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Recognising the three paste shortcuts, normalising pasted text, measuring it against the bound, and routing a paste — to an open dialog only, otherwise to the focused node, then to `paste`, or to nothing — MUST be done in `tx-ui`, with no dependency on the UI framework, so they meet the coverage bar and behave the same on both targets. `tx-render` MUST only hand `tx-ui` the pasted text.
- On the desktop, the shell MUST read the system clipboard's text when a paste shortcut is pressed, as it does for Ctrl+V today.
- On the web, the shell MUST take the text from the page's paste event and MUST NOT call the browser's clipboard reading API. A paste shortcut MUST NOT be delivered as a key on the web, and the page MUST NOT cancel the key press in a way that stops the browser raising its paste event. A paste the browser raises from its own menu MUST be delivered the same way.
- The same web path MUST serve a dialog's paste, so pasting into a dialog works on the web.
- A call to `paste` MUST be answered — the handler run and the next description drawn — before the next key, paste or pointer event is delivered, through the queue keys and pointer events already share.
- The isolate MUST treat a call to `paste` as not answering a key, so the clipboard write and `tx.plugins.open` are refused in it, through the same check that refuses them while a plugin answers a pointer event.
- `plugins/api/tx.d.ts` MUST gain `paste?(text: string): void` on `Screen`, in the same pull request as the host.
- The demonstration marketplace MUST exercise `paste`: a screen that shows the text last pasted, its length in characters and its line count, beside a focused input that takes a paste first, and a key that moves focus off the input so the screen's handler receives the next paste.
- `docs/manual/plugins.md` MUST describe `paste`, the paste shortcuts, the web's paste event, what is normalised, the bound and that a larger paste is dropped silently, that an open dialog takes a paste first and otherwise a focused node does, that a screen without `paste` receives nothing, and that a paste does not count as a key press for the clipboard or for opening a plugin.

## Design

### Approach

`tx-ui`'s key handling already turns Ctrl+V into a press that carries the clipboard's text, and the session already offers it to an open dialog, and otherwise to the focused node, before passing it on. This change widens that press to the three shortcuts, adds a press that carries text with no key for the web's paste event and the browser's menu, and replaces the final step: where a paste no node consumed is passed to the screen's `key` handler today, it is normalised, measured, and offered to the screen's `paste` handler, or dropped when the screen has none. The approval screen and diagnostics already ignore a paste. On the web, the shell stops reading the clipboard on the key press, which always yields nothing there, and delivers instead the text of the paste event that follows.

### Decisions

- **Decision**: A separate optional `paste(text)` handler on the screen, rather than the pasted text on the key value.
  - **Why**: A plugin that does not know about pasting never sees Ctrl+V as the letter v and never receives a block of text where it expects one keystroke; one that does gets the text whole in one call.
  - **Alternatives considered**: A `text` member on the `Key` delivered for Ctrl+V, which a plugin that ignores it handles as `v`, and which on the web would have to arrive without a key at all for a paste from the menu.
- **Decision**: Pasting is the host's; the plugin gets only the pasted text, needs no capability, and reading the clipboard stays not offered.
  - **Why**: The user chose what to paste and when, exactly as with a dialog's paste, which already needs no capability. Under [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture) the user decides what to install, and a paste gives a plugin no more than typing would, so asking for approval adds nothing.
  - **Alternatives considered**: A `clipboard` read capability, which would let a plugin read the clipboard when the user has not pasted; requiring the existing `clipboard` capability for a paste, which ties receiving text to writing it.
- **Decision**: Ctrl+V, Ctrl+Shift+V and Shift+Insert on every target, and on the web the page's paste event.
  - **Why**: The three are the paste keys of terminals and editors on Linux, the look `tx` takes. A browser gives a page the clipboard's text only inside its paste event; its clipboard reading API asks the user for a permission and is unavailable outside secure contexts.
  - **Alternatives considered**: Ctrl+V alone, which leaves the terminal habits reaching the plugin as keys; reading the clipboard through the browser's API on the key press, which prompts the user and fails on a plain-HTTP deployment.
- **Decision**: An open dialog takes a paste first, and only it; otherwise a focused select or input takes it; otherwise it goes to `paste`; a screen without `paste` gets nothing.
  - **Why**: That is the order keys already take — an open dialog holds every key and a node beneath it receives none, and a focused node's keys are decided before the screen's — and a dialog's paste is already specified, so nothing changes for a plugin that uses them, and a paste never lands in a node the dialog covers. Delivering nothing to a screen without `paste` keeps the paste shortcuts from meaning one thing to one plugin and another to the next.
  - **Alternatives considered**: Delivering the shortcut as a key when the screen has no `paste`, which brings back the letter-v confusion this handler exists to avoid.
- **Decision**: Line breaks kept and normalised to a line feed, tabs kept, other control characters removed; an empty paste delivers nothing.
  - **Why**: Unlike a dialog's single line, a screen often wants a pasted block; one line ending whatever the source platform wrote saves every plugin a split on three endings. Tabs carry pasted tables. Other control characters, such as a terminal's escape sequences, are never drawn and no plugin should have to strip them.
  - **Alternatives considered**: Delivering the text exactly as the clipboard holds it, which pushes the same normalising into every plugin; removing line breaks as a dialog does, which loses the structure of a pasted block.
- **Decision**: One paste delivered to a screen is at most 1 MiB, in UTF-8 once normalised; a larger one is dropped, the user is shown nothing, and the plugin is told nothing.
  - **Why**: It matches the bound on one clipboard write, keeps one call's argument well within what crosses the isolate boundary, and is far beyond any text a user means to type. The host has no place to show a message over a plugin's screen, and a partial paste would hand a plugin text the user did not choose.
  - **Alternatives considered**: Truncating to the bound, which delivers text cut at an arbitrary point; telling the plugin a paste was dropped, which adds a second shape to the handler for a case no one meets on purpose.
- **Decision**: A paste does not count as a key press for writing to the clipboard and for opening a plugin.
  - **Why**: On the web a paste can come from the browser's menu with no key at all, so counting it would differ between targets or between ways of pasting. It is the narrowest rule, matches how a pointer event is treated, and can be widened later without breaking a plugin.
  - **Alternatives considered**: Counting a paste from a shortcut as a key press and one from the menu as not, which makes a plugin's clipboard write work or fail by how the user pasted.

### Verification Gates

- A browser is expected to raise a paste event on the page for each of Ctrl+V, Ctrl+Shift+V and Shift+Insert, carrying the clipboard's plain text, as long as the page does not cancel the key press. The implementer MUST confirm, in the browser test harness under WebGPU and under WebGL 2, that each of the three raises a paste event that the host delivers, with the clipboard filled through the browser itself rather than a paste event the test constructs, and that the key press is not also delivered as a key. If a shortcut raises no paste event in the tested browser, stop and report to the maintainer before working around it.

### Non-Goals

- Reading the clipboard on the plugin's initiative, or a capability for it.
- Pasting images, files or formatted text.
- The primary selection on the Linux desktop, pasted with the middle button; [UI: Open Questions](../specs/ui/index.md#open-questions) keeps it open.
- Changing what a dialog does with pasted text, beyond the shortcuts that paste and pasting on the web.
- A paste counting as a key press for any capability.

## Tasks

- [x] Paste routing in `tx-ui`
  - [x] Recognise Ctrl+V, Ctrl+Shift+V and Shift+Insert, each with no other modifier, as paste shortcuts; a press that carries pasted text with no key, for the web
  - [x] Normalise the text for `paste`: carriage return and line feed, and a lone carriage return, to a line feed; keep line feeds and tabs; remove other control characters; drop empty text; drop text past 1 MiB in UTF-8 once normalised; unit tests for each, for text of exactly the bound and one byte past it, and for a character of several bytes straddling the bound
  - [x] Route a paste to an open dialog only, otherwise to the focused node, then to `paste`, or to nothing when the screen has none, never as a key; nothing on the approval screen or a diagnostic; clear the selection; session tests with a fake engine for each of the UI: Paste scenarios — among them a dialog open over a focused input, where the paste reaches the dialog alone — and for a paste queued behind a key and a pointer event
- [x] The isolate on both targets
  - [x] Call the screen's `paste` handler, and ask for a description after it
  - [x] Treat a call to `paste` as not answering a key; refusal tests on both targets for a clipboard write and for `tx.plugins.open` from `paste`
- [x] The shell on both targets
  - [x] Desktop: read the clipboard's text for each of the three shortcuts
  - [x] Web: take the text from the page's paste event, stop reading the clipboard on the key press, never deliver a paste shortcut as a key, and deliver a paste the browser raises from its menu
  - [x] Browser scenarios under WebGPU and WebGL 2: each shortcut pastes into a screen's `paste` and into a dialog's input; a screen without `paste` receives nothing; a paste past the bound is dropped; every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `paste?(text: string): void` on `Screen`
  - [x] A demonstration screen that shows the last paste, its length and its line count, beside a focused input, with a key that moves focus off the input
  - [x] Describe pasting in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## Shared Sections

This change adds a row to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), as [0064](./0064-move-plugin-storage-out-of-the-document.md), [0065](./0065-stream-fetch-responses.md) and [0066](./0066-let-plugins-sleep.md) do; adds a member to `Screen` in [UI: Screens](../specs/ui/index.md#screens) and touches the bullet that lists what asks for a description, beside the bullet [0065](./0065-stream-fetch-responses.md) adds there; adds rows to the changelogs of [UI](../specs/ui/), which [0065](./0065-stream-fetch-responses.md) and [0067](./0067-draw-a-spinner.md) also change, and of [Plugin System](../specs/plugin-system/); and changes the plugin API declarations and the manual, as 0064, 0065 and 0066 do. It depends on none of 0064 to 0067, and none of them on it; whichever lands later merges its rows and members beside the earlier's.

## References

- Spec: [UI](../specs/ui/), [Dialogs](../specs/dialogs/), [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0050-add-the-web-target](./0050-add-the-web-target.md), [0056-add-select-and-input-nodes](./0056-add-select-and-input-nodes.md), [0062-deliver-pointer-events](./0062-deliver-pointer-events.md), [0063-select-and-copy-text](./0063-select-and-copy-text.md)
