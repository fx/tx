# 0107: Draw State in Colour

## Summary

Draw `positive`, `caution` and `danger` in green, yellow and red in the default theme, in three colours that stay apart from each other and from normal text for people with colour vision deficiency, and keep them legible on the cursor bar. Everything else stays greyscale. It takes two pull requests: the first draws a hue on the cursor bar in the background colour, as [Theming: Theme Variables](../specs/theming/index.md#theme-variables) states; the second gives the three roles their colours and amends [Theming: Default Theme](../specs/theming/index.md#default-theme).

**Spec:** [Theming](../specs/theming/)
**Status:** draft
**Depends On:** 0055, 0097

## Motivation

- A plugin names the roles `positive`, `caution` and `danger` so that a reader can tell states apart. The default theme draws all three as normal text, so a failed row looks as healthy as the rows around it.
- An author who wants the difference to show has to set explicit colours. Roles exist to prevent that: a colour a plugin chose is one the theme can never change.
- The theme already has a red, a green and a yellow for this, but no role uses them, and the green and the yellow look the same to many people with colour vision deficiency.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- The distances between the colours MUST be tested for normal vision and for each simulated deficiency, those among the three states also through each highlight, and their contrast on the background, through each highlight and on the cursor bar.
- The cursor bar rule MUST be tested for every kind of node that draws in its variable's colour, for a node with another background of its own, and for nodes that inherit the variable onto the bar's colour and off it.
- Printed output MUST be tested with hues enabled and disabled, without depending on the environment the tests run in.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- A hue on the cursor bar MUST be drawn as [Theming: Theme Variables](../specs/theming/index.md#theme-variables) states, whichever theme gives it.
- The default theme MUST draw `positive` in green, `caution` in yellow and `danger` in red, with the colours given under [Design](#design), and every other role in greyscale. The pull request that does so MUST amend [Theming: Default Theme](../specs/theming/index.md#default-theme) and record the colours in [Theming: Default Theme Colours](../specs/theming/index.md#default-theme-colours).
- The page of a web face MUST carry the new colours in its copy of the theme.

## Design

`positive` takes the hue `green`, `caution` takes `yellow` and `danger` takes `red`, and nothing else about their appearance changes.

The palette's red, green and yellow change with them. No other role names them and a plugin cannot name a palette colour, so nothing else is drawn differently.

| Hue | Before | New |
|-----|--------|-----|
| `red` | `#e06c75` | `#fb5c3d` |
| `green` | `#98c379` | `#6ed892` |
| `yellow` | `#e5c07b` | `#f7d710` |

The colours were chosen by simulating each kind of dichromacy, the strongest form of colour vision deficiency, with the matrices of Machado et al. (2009) at full severity, applied to linear RGB. The distance between two simulated colours is CIE76, the plain distance in CIELAB under D65; the results were cross-checked with CIEDE2000, which ranks the two palettes the same way. The smallest distances are:

| Vision | Among the three, before | Among the three, new | From normal and dimmed text, new |
|--------|-------------------------|----------------------|----------------------------------|
| Normal | 33 | 73 | 53 |
| Protanopia | 3 | 30 | 32 |
| Deuteranopia | 12 | 35 | 23 |
| Tritanopia | 39 | 60 | 24 |

These distances are taken on the colours themselves. A highlight brings all colours beneath it closer together: the smallest distance among the three is 26 through the hover highlight and 22 through the selection highlight, both for protanopia, but the green comes within 19.6 and 15.9 of normal text for deuteranopia. This is accepted, because a highlight tints everything beneath it alike and is laid only on what the user points at or has selected.

The previous green and yellow are 3 apart for protanopia, which is hardly visible in a line of text. For deuteranopia the previous green and red are 14 apart, and the green and yellow 12.

The contrast ratios on the background, and through each of the two highlights laid over it alone, are:

| Hue | Background | Hover | Selection |
|-----|------------|-------|-----------|
| `green` | 10.6:1 | 8.0:1 | 5.6:1 |
| `yellow` | 13.1:1 | 9.7:1 | 6.6:1 |
| `red` | 6.0:1 | 4.7:1 | 3.5:1 |

The hover highlight can also lie over a selection, when the pointer rests on a selected click target. Through both at once green has 4.3:1, yellow 4.9:1 and red 2.8:1. Dimmed text already has 2.9:1 there. This is accepted, because it lasts only while the pointer stays.

The cursor bar is as light as normal text. On it the green, the yellow and the red would have ratios of 1.2:1, 1.0:1 and 2.1:1, which is not legible. So a variable with a hue takes the theme's background colour there, as the bar's own text does: 12.6:1, 9.4:1 through the hover highlight and 6.5:1 through the selection highlight.

Whether a hue is on the bar is decided again at every node that is drawn, not once where the variable is named. A container hands its children the hue itself, beside the colour it was drawn in, so a child with another background gets the hue back and a child on the bar's colour is drawn dark. An explicit foreground ends that: from there on the children inherit the explicit colour.

The work ships as two pull requests, in this order:

1. The rule for the cursor bar. No role of the default theme has a hue yet, so nothing looks different.
2. The hues of the three roles and the new palette colours, together with the copy a web face's page carries, which has to equal the theme.

The rule comes first so that state is legible on the bar from the moment it has a colour.

### Effects

All of them come with the second pull request:

- A printed grid carries the terminal's own green, yellow and red where hues are enabled. The shades are the terminal's, so the distances above do not apply to them. Output without hues does not change.
- A web face that uses `--tx-positive`, `--tx-caution` or `--tx-danger` changes with the marketplace that serves its page.

### Decisions

- **State gets hues.** A glyph or bold text for each state was rejected: a glyph takes room the plugin did not plan for, and bold already means `strong`. This replaces, for these three roles, the decision in 0055 to keep the default greyscale. Every other role stays greyscale.
- **The palette's own red, green and yellow change.** Keeping them and adding three more colours was rejected: it would leave a palette whose green and yellow look alike, although nothing uses them.
- **A lighter red was rejected.** A red of the same hue that reaches 3:1 through both highlights, such as `#ff6647`, comes closer to the green: 27 instead of 30 for protanopia, and 32 instead of 35 for deuteranopia. Moving it towards orange, such as `#ff6736`, keeps it away from the green but brings it closer to the yellow: 30 instead of 35 for deuteranopia. Dimmed text has nearly the same ratio there as the red chosen.
- **One dark text colour on the cursor bar.** A second, darker palette for the bar was rejected: a dark yellow is hard to tell from a dark red or a dark green, and the bar in a dialog already draws all its text in one colour.
- **The nearest background decides.** What counts is the background a node is drawn on: its own, or else that of its closest ancestor that has one. It counts for a node that inherits its variable as for one that names it. Deciding only where the variable is named was rejected: a child with a dark background inside a `danger` cell on the bar would inherit the dark text and be invisible, and a child on the bar's colour inside a `danger` container would keep a hue that is not legible there. A node with the bar's colour as its own background is drawn dark wherever it is.
- **Colour is not the only sign.** It does not reach everyone: people with total colour blindness, a terminal without hues, or a reader looking at the row under the cursor. The second pull request has the manual tell authors to say the state in words too.

### Non-Goals

- A theme the user selects, a light theme, and a high-contrast setting.
- Colours for any other role, and bold or glyph cues on these three.
- How printed grids choose the terminal's named colours, and the order that decides whether hues are printed.
- `muted` and `content` text a plugin puts on a cursor bar, which looks as it did.
- Text drawn over a bar that is its sibling in a `layer` rather than its container. It keeps its hue.

## Tasks

- [x] The cursor bar, one pull request
  - [x] Draw a hue on the cursor bar in the background colour, inherited or not, with tests for each kind of node
  - [x] State the rule in the Theming spec
- [ ] The colours, one pull request, after the cursor bar
  - [ ] Give the three roles their hues and the palette its new red, green and yellow, in the theme and in the copy web faces get, with tests of distance and contrast
  - [ ] Test printed output with and without hues, whatever the environment
  - [ ] Amend the Theming and Dialogs specs and the plugin guide

## Open Questions

None.

## References

- Spec: [Theming: Theme Variables](../specs/theming/index.md#theme-variables), [Theming: Default Theme](../specs/theming/index.md#default-theme), [Theming: Default Theme Colours](../specs/theming/index.md#default-theme-colours)
- Related changes: [0055-theme-the-application](./0055-theme-the-application.md), whose decision to keep the default greyscale this change replaces for the three state roles; [0097-serve-web-faces](./0097-serve-web-faces.md)
- [A Physiologically-based Model for Simulation of Color Vision Deficiency](https://doi.org/10.1109/TVCG.2009.113), Machado, Oliveira and Fernandes, 2009
