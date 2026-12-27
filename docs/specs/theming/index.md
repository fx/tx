# Theming

## Overview

Theming is the one place `tx` decides what its interface looks like. A theme is a set of named appearance variables — roles such as chrome, content, and the cursor bar — together with the colours of the canvas they are drawn on and the highlights the host lays over it in answer to the pointer. Everything the host draws MUST ask the theme for a role rather than name an appearance itself, and a plugin names a role on a node and leaves what it looks like to the theme.

The default theme is the greyscale Norton Commander palette, a dark canvas with light text, and one exception to it: content whose state is good, needs attention or is bad is drawn in green, yellow or red.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0055](../../changes/0055-theme-the-application.md) plans the work; [Change 0062](../../changes/0062-deliver-pointer-events.md) the hover highlight, and [Change 0063](../../changes/0063-select-and-copy-text.md) the selection highlight, and [Change 0069](../../changes/0069-open-links-on-nodes.md) the appearance of the address lines. [Change 0107](../../changes/0107-draw-state-in-colour.md) gives state its colours and says how a hue is drawn on the cursor bar. [Change 0112](../../changes/0112-turn-off-the-hover-highlight.md) lets a click target turn its hover highlight off.

## Background

Two surfaces need this, for opposite reasons.

[Dialogs](../dialogs/) draws in greyscale: a dimmed frame edge, an inverted cursor bar, and no hue anywhere. That is right for a dialog and it is the default, but written into the dialog as an absolute prohibition it could never be varied without editing the requirement.

[Grid](../grid/) needs the opposite. A grid of rows carrying state — healthy, degraded, failed — wants those distinguishable, and a plugin that cannot ask `tx` for a role ends up naming a colour itself. That is the outcome theming exists to prevent: an appearance decision made in a plugin is one `tx` can never change, restyle, or turn off.

Theming resolves both by giving the decision one owner. `tx` draws its own interface, so nothing beneath it supplies a background, a default text colour, or a meaning for "red" or "dim": the theme supplies those too. A plugin does not draw: it describes a screen, so it has no theme to resolve — it writes the name of a variable into a node and the host does the rest.

## Requirements

### Themes

- Exactly one theme MUST be in effect for the application, and everything the host draws — the approval screen, every diagnostic, every node of a plugin's description — MUST take its appearance from it.
- A theme MUST define the canvas: the background colour, the default foreground colour, the colour each named hue is drawn in, and the colour dimmed text is drawn in. It MUST also define every highlight [Highlights](#highlights) names.
- A theme MUST define an appearance for every variable [Theme Variables](#theme-variables) names, so nothing that names one has to handle an unresolved variable.
- The host MUST NOT name a colour, a dim, a bold, or an inversion itself where a variable exists for the role it is drawing.
- A plugin names a variable in the `variable` member [UI: Description](../ui/index.md#description) gives every styled node, or on a cell where [Grid](../grid/) allows one. That is the whole of a plugin's access to the theme: there is no theme API, no capability, and no way for a plugin to read the appearance or the colour a variable resolves to. A [web face](../web-faces/index.md#the-page) is drawn by a browser and not by the host, so its page carries a copy of the default theme's canvas colours, which [Web Faces](../web-faces/) owns; the copy MUST equal what [Default Theme Colours](#default-theme-colours) states. How a node's `variable` combines with its explicit colours and with its container's style is UI's.
- A `variable` whose value is not a variable this spec defines MUST be drawn as `content`, so a description written for a later `tx` degrades rather than fails.

The shape is conceptual:

```ts
type Appearance = {
  readonly dim?: boolean
  readonly bold?: boolean
  readonly inverse?: boolean
  readonly hue?: Hue
}

type Hue =
  | "black" | "red" | "green" | "yellow"
  | "blue" | "magenta" | "cyan" | "white"
  | "gray"

// The names a plugin may write into a node's `variable`.
type ThemeVariable =
  | "chrome" | "content" | "cursor" | "marker"
  | "muted" | "strong"
  | "positive" | "caution" | "danger"

// A colour laid over an area at an opacity above 0 and below 1.
type Highlight = {
  readonly color: Color
  readonly opacity: number
}

// The highlights the host draws. Not a name a plugin may write anywhere.
type HighlightName = "hover" | "selection"

// What a theme holds. This is the host's, not something a plugin can reach.
// `Color` is defined by UI: Description.
type Theme = {
  readonly background: Color
  readonly foreground: Color
  readonly dim: Color
  readonly hues: Readonly<Record<Hue, Color>>
  readonly variables: Readonly<Record<ThemeVariable, Appearance>>
  readonly highlights: Readonly<Record<HighlightName, Highlight>>
}
```

#### Scenario: A plugin names a role and nothing else

- **GIVEN** a plugin whose description holds a text node with `variable: "danger"` and no colour
- **WHEN** the screen is drawn
- **THEN** the text is drawn as the theme's `danger`, and the plugin neither chose nor learned a colour

#### Scenario: A variable from a later release

- **GIVEN** a description naming a variable this release does not define
- **WHEN** the screen is drawn
- **THEN** that node is drawn as `content` and nothing fails

### Theme Variables

The variables are semantic roles, not appearances. A caller names what a piece of text *is*; the theme decides what it looks like.

- An appearance MUST assert only what it carries: an absent `dim`, `bold`, or `inverse` MUST mean that attribute is not applied, and an absent `hue` MUST mean the text is drawn in the default foreground. An absent field is never an unresolved or inherited value, which is what lets the default theme resolve every variable while giving a hue only to state.
- In the application, an appearance MUST be drawn from the theme's canvas: text with no hue in the default foreground colour, text with a hue in the colour the theme gives that hue, and `dim` in the theme's dimmed colour, all three except on a background in the colour of the cursor bar; `bold` in the bold face of the bundled font; `inverse` with its colour as the background, except for the active row the rule for `cursor` below exchanges, and its text drawn as the next two rules state.
- What takes its colour from a variable, inverted or not, MUST be drawn in the theme's background colour where the background it is drawn on is the colour of the cursor bar. Everywhere else, what takes its colour from a variable that is not inverted MUST be drawn in the variable's own colour. The bar is as light as normal text, and neither normal text, dimmed text nor a hue is legible on it, because all are chosen for a dark canvas. The background that counts is the nearest one: the node's own, or else that of its closest ancestor that has one. This MUST hold also for a node that inherits the variable from an ancestor, so each node is drawn for the background it is on and not for the one its ancestor is on. An explicit foreground, the node's own or an inherited one, is drawn as it is.
- What takes its colour from an inverted variable, named or inherited, MUST be drawn on every other background in the theme's background colour or in the variable's own colour, whichever has the higher contrast ratio with that background as WCAG 2 defines it, and in the theme's background colour where the two are equal. So text that inherits `cursor` is light on a dark background of its own and dark on a light one. The cursor bar's own text is in the theme's background colour, whatever lies beneath the bar, with one exception: an active row whose two colours are exchanged, as the rule for `cursor` below states.
- `chrome` MUST name every part a surface draws around its content: frame edges, corners, titles, dividers, key hints, prompts, overflow counts, and the address lines the host shows for links under [UI: Links](../ui/index.md#links).
- `content` MUST name a surface's own text: an option label, a grid cell, and text the user has entered.
- `cursor` MUST name the bar marking the active row. Where a select or grid select that a screen embeds draws its active row on a background that already has the colour of the bar, that row MUST have the bar's two colours exchanged: the theme's background colour as its background, and its text in the colour of the bar. For that text, the row's own background is the nearest one. Nothing else that names `cursor` is exchanged.
- `marker` MUST name a glyph that annotates a row rather than belonging to it, such as the one saying a row leads somewhere.
- `muted` and `strong` MUST name content de-emphasized and emphasized relative to `content`, carrying no further meaning.
- `positive`, `caution`, and `danger` MUST name content whose state is good, needs attention, and is bad, and MUST NOT be given any meaning beyond that.
- The variable set MAY grow with a backward-compatible addition; removing or repurposing one MUST be treated as a breaking change to the plugin API, under [Plugin System: Plugin API](../plugin-system/index.md#plugin-api).

#### Scenario: A caller names a role, not an appearance

- **GIVEN** a plugin shows a row it considers failed
- **WHEN** it marks that row's text with the `danger` variable
- **THEN** the theme decides how it is drawn, and the plugin never chooses a hue, a dim, or an inversion itself

#### Scenario: A hue on the cursor bar stays legible

- **GIVEN** a theme that gives `danger` a hue, and a row drawn as `cursor` that holds a column naming `danger` with two text nodes, the second with the theme's background colour as its own `bg`
- **WHEN** the row is drawn
- **THEN** the first text is drawn in the theme's background colour on the bar, as the row's own text is, and the second in the hue of `danger`

#### Scenario: A background of its own on the cursor bar

- **GIVEN** a row drawn as `cursor` that holds two text nodes naming no variable, the first with the `bg` `#202020` and the second with the `bg` `#c0c0c0`
- **WHEN** the row is drawn with the default theme
- **THEN** the first text is drawn in the colour of the bar and the second in the theme's background colour, each on its own background

#### Scenario: A select on the cursor bar shows its active row

- **GIVEN** a row drawn as `cursor` that holds a select with two options
- **WHEN** the row is drawn with the default theme
- **THEN** the active option is drawn in the colour of the bar on the theme's background colour, and the other option in the theme's background colour on the bar

#### Scenario: Every variable on the cursor bar is legible

- **GIVEN** a row drawn as `cursor` that holds three text nodes naming `content`, `muted` and `cursor`, and a column naming `muted` with a text node that has a dark background of its own
- **WHEN** the row is drawn with the default theme
- **THEN** the first three texts are drawn in the theme's background colour on the bar, and the last in the dimmed colour on its own background

### Highlights

A highlight is what the host lays over part of a screen to answer the pointer. It is not a variable: it has no meaning a plugin could give its own content, and a plugin can neither name one nor draw one.

- The theme's `hover` highlight MUST be what the host lays over the topmost click target under the pointer, unless that target turns it off, under [UI: Pointer Input](../ui/index.md#pointer-input).
- The theme's `selection` highlight MUST be what the host lays over selected cells, under [UI: Selection and Copying](../ui/index.md#selection-and-copying).
- A highlight MUST be drawn as its colour laid over its area at its opacity, over everything beneath it — backgrounds, lines, text and images — so all of it shows through, tinted. Where it sits among the layers of a screen is [UI: Drawing](../ui/index.md#drawing)'s.
- A highlight MUST appear only where the host lays it. No `variable`, style member or node makes a plugin's own content look highlighted by the theme's highlight, and a plugin cannot read a highlight's colour.

#### Scenario: A highlight leaves the plugin's colours showing

- **GIVEN** a click target that leaves its highlight on, with its own background colour, text in an explicit foreground colour, and an image
- **WHEN** the pointer moves over it
- **THEN** the hover highlight is laid over the whole target, and its background, its text and its image all show through it, each tinted by the highlight's colour at its opacity

### Default Theme

- The default theme MUST be the greyscale presentation [Dialogs: Presentation](../dialogs/index.md#presentation) describes: `chrome`, `muted`, and `marker` dimmed, `content` in the default foreground, `strong` bold, and `cursor` inverted. State is the one exception: `positive` MUST be drawn in the hue `green`, `caution` in `yellow` and `danger` in `red`. On a background in the colour of the cursor bar every variable is drawn in the background colour instead, as [Theme Variables](#theme-variables) states, and `strong` MUST stay bold there. Text of `cursor` on any other background, that of an exchanged active row included, is drawn in the background colour or in the foreground, by the same rules.
- The default theme MUST resolve no hue for any other variable or for a highlight, so a `tx` whose content marks no state draws only its foreground and background, their dimmed and bold forms, their inversion, and those beneath a highlight.
- The colours of the three states MUST be distinguishable from each other, from the default foreground and from the dimmed colour, for normal vision and for simulated protanopia, deuteranopia and tritanopia, as [Default Theme Colours](#default-theme-colours) measures it on the colours themselves, without a highlight. Through the hover highlight alone and through the selection highlight alone, the three MUST stay distinguishable from each other by the same measure.
- The colours of the three states MUST have a contrast ratio of at least 4.5:1 against the background, and MUST keep it through the hover highlight.
- Every highlight of the default theme MUST be its dimmed colour, at an opacity that leaves text in the default foreground legible through it.
- The default theme's canvas MUST be greyscale too: a dark background, a light foreground, and a dimmed colour between them, none carrying a hue. Dimmed text MUST remain legible against the background.
- The default theme MUST still give every named hue a colour, so a theme or a variable that later uses one has a defined result.

#### Scenario: Only state carries a hue

- **GIVEN** the default theme
- **WHEN** a diagnostic, a select, and a grid naming `positive`, `caution`, and `danger` are drawn, the grid drawn on the theme's background
- **THEN** the cells naming the three states are drawn in green, yellow and red, and every other cell on screen is the background, the foreground, the dimmed colour, or the inversion of one of them

### Colour Enablement

Whether hues reach printed text is one rule, applied by one owner — not a flag each plugin re-derives. It applies only to text a [headless command](../plugin-system/index.md#plugin-commands) prints through [Grid: Printing](../grid/index.md#printing): that text goes to a terminal or a pipe `tx` does not own, in the terminal's own colours. In the application, where `tx` draws on its own canvas, colour is always on and none of the inputs below is consulted.

- The host MUST resolve whether hues are emitted, and everything it prints MUST already reflect that decision, so a plugin never tests for colour itself. A plugin MUST NOT be able to learn the decision: a plugin given the answer is a plugin that can branch on it.
- Printed text MUST carry an appearance as the terminal's own attributes — its dim, its bold, its inversion, and its named colour for a hue. The theme's canvas colours MUST NOT be emitted: what a hue looks like in a terminal is the terminal's.
- The five inputs MUST be consulted in one fixed order, and the first that decides MUST settle the question with the rest unread. No pair of inputs may be left to interact, because a rule stated as a set of independent conditions leaves every conflicting pair — `TERM=dumb` beside `FORCE_COLOR=1`, an explicit request beside `NO_COLOR` — without an answer. Highest first:
  1. The caller's own request, where the printing call made one: `false` MUST disable hues and `true` MUST enable them. It is the most specific statement of intent there is, and a command that offers the flag has already decided the flag wins. A request counts as made only where the print request's `colour` member, which [Grid](../grid/) passes through unchanged, is exactly `true` or exactly `false`; a `colour` that is absent or `undefined` MUST mean no request was made and MUST be passed over, leaving the question to the inputs below it.
  2. `NO_COLOR` present in the environment with any value, including an empty one, MUST disable hues.
  3. `FORCE_COLOR` MUST decide in both directions: `0` or `false` MUST disable hues even on a terminal, and any other value MUST enable them even off one. A `FORCE_COLOR` that is absent, empty, or only whitespace decides nothing and MUST be passed over, leaving the question to the inputs below it.
  4. `TERM` being `dumb` MUST disable hues.
  5. The command's standard output not being a terminal MUST disable hues.
- Where no input decides, hues MUST be enabled.
- The environment inputs MUST be read by the host from the process environment. A plugin has no environment, per [Plugin System: Isolation](../plugin-system/index.md#isolation), and supplies only the first input.
- Two consequences of that order are worth stating outright, because both are cases an implementation will be asked about: `NO_COLOR` beats `FORCE_COLOR`, and `FORCE_COLOR=1` beats `TERM=dumb` and beats redirected output, which is what makes it a way of forcing colour rather than a hint.
- With hues disabled, dim, bold, and inverse MUST still be emitted, so printed text keeps its structure when it loses its colour.

#### Scenario: NO_COLOR wins

- **GIVEN** `NO_COLOR` is set to an empty string and `FORCE_COLOR` is set to `1`
- **WHEN** a command prints a grid
- **THEN** no hue is emitted and dim, bold, and inverse still apply

#### Scenario: Forced colour off a terminal

- **GIVEN** a command's output is redirected to a file and `FORCE_COLOR` is set to `1`
- **WHEN** it prints a grid
- **THEN** hues are emitted, so capturing colour deliberately stays possible

#### Scenario: Redirected output drops colour

- **GIVEN** a command's output is redirected and no colour variable is set
- **WHEN** it prints a grid
- **THEN** no hue is emitted and the visible text is the text a terminal would show

#### Scenario: Forced colour beats a dumb terminal

- **GIVEN** `TERM` is `dumb` and `FORCE_COLOR` is set to `1`
- **WHEN** a command prints a grid
- **THEN** hues are emitted, because `FORCE_COLOR` is consulted before `TERM`

#### Scenario: An explicit request beats the environment

- **GIVEN** a command prints a grid with `colour: true` and `NO_COLOR` is set
- **WHEN** the grid is printed
- **THEN** hues are emitted, because the caller's own request is consulted first

#### Scenario: The application ignores the environment

- **GIVEN** `NO_COLOR` is set and `TERM` is `dumb`
- **WHEN** the application is opened
- **THEN** every screen is drawn exactly as the theme defines it

## Design

### Ownership

The host owns the variable set, the theme in effect, the canvas, and the colour-enablement decision. Resolving a variable is a pure function of the theme, and the colour decision a pure function of one request, three environment variables, and whether standard output is a terminal, which keeps both testable without a window or a terminal.

Plugins own the mapping from their own content to a variable. Only the plugin knows that a particular row is failed; only the theme knows what failed should look like.

### Default Theme Colours

The default theme's canvas is three greys and its hues are a palette chosen to stay legible on that background. Dimmed text has a contrast ratio of about 5.4:1 against the background, above the 4.5:1 that [WCAG 2.2](https://www.w3.org/TR/WCAG22/#contrast-minimum) asks of body text.

| Role | Colour |
|------|--------|
| Background | `#121212` |
| Foreground | `#d4d4d4` |
| Dimmed | `#8a8a8a` |
| `black` | `#3a3a3a` |
| `red` | `#fb5c3d` |
| `green` | `#6ed892` |
| `yellow` | `#f7d710` |
| `blue` | `#61afef` |
| `magenta` | `#c678dd` |
| `cyan` | `#56b6c2` |
| `white` | `#f0f0f0` |
| `gray` | `#9e9e9e` |

`black` is a dark grey rather than the background itself, so a theme or a variable that later names it still draws something visible.

`red`, `green` and `yellow` mark state, so they are chosen to stay apart for people with colour vision deficiency. The measure is CIE76, the distance between two colours in CIELAB under D65, after each colour is simulated in linear RGB with the matrices of [Machado et al. (2009)](https://doi.org/10.1109/TVCG.2009.113) at full severity. The distances are taken on the colours themselves, without a highlight, and each of the three MUST be at least 20 from the other two, from the foreground and from the dimmed colour. The smallest distances are:

| Vision | Among the three | From the foreground and the dimmed colour |
|--------|-----------------|-------------------------------------------|
| Normal | 73 | 53 |
| Protanopia | 30 | 32 |
| Deuteranopia | 35 | 23 |
| Tritanopia | 60 | 24 |

A highlight is translucent, so it brings all colours beneath it closer together. The three states MUST still be at least 20 from each other through the hover highlight alone and through the selection highlight alone. The smallest distances among the three are:

| Vision | Hover | Selection |
|--------|-------|-----------|
| Normal | 66 | 58 |
| Protanopia | 26 | 22 |
| Deuteranopia | 30 | 24 |
| Tritanopia | 56 | 47 |

A highlight also brings state closer to normal text, and there the limit of 20 does not apply. The smallest distance from the foreground and the dimmed colour is 19.6 through the hover highlight and 15.9 through the selection highlight, both between `green` and the foreground for deuteranopia. That is accepted, because a highlight tints everything beneath it alike and is laid only on what the user points at or has selected.

Against the background, `green` has a contrast ratio of about 10.6:1, `yellow` 13.1:1 and `red` 6.0:1. On a background in the colour of the cursor bar, which is as light as normal text, they would have 1.2:1, 1.0:1 and 2.1:1, normal text 1.0:1 and dimmed text 2.3:1, so every variable is drawn there in the background colour, at about 12.6:1. Text of an inverted variable on another background is drawn in the better of the background and the foreground, which gives about 11.0:1 on `#202020` and 10.3:1 on `#c0c0c0`. With only two colours to choose from, it stays below 4.5:1 on some backgrounds of medium brightness, but never falls below 3.5:1. An active row with the bar's two colours exchanged has the same 12.6:1. A second, darker set for the bar would not help: a dark yellow is hard to tell from a dark red or a dark green. The state of the row under the cursor is therefore not shown by colour, and a plugin should say it in words as well. Dimming is not shown there either.

| Highlight | Colour | Opacity | Over the background |
|-----------|--------|---------|---------------------|
| `hover` | `#8a8a8a` | 0.15 | `#242424` |
| `selection` | `#8a8a8a` | 0.3 | `#363636` |

A highlight tints the text beneath it as much as the background, so on the background, text in the default foreground keeps a contrast ratio of about 9.4:1 through the hover highlight and about 6.5:1 through the selection highlight; dimmed text keeps about 4.5:1 and 3.5:1. Through each of the two alone, `green` keeps about 8.0:1 and 5.6:1, `yellow` 9.7:1 and 6.6:1, `red` 4.7:1 and 3.5:1, and text in the background colour on the cursor bar 9.4:1 and 6.5:1. The selection is the stronger of the two so that it reads as chosen rather than pointed at, and through it alone dimmed and red text stay above 3:1 while the selection, which the user made and clears with any key, is shown. The hover highlight can lie over a selection too. Through both at once `red` has about 2.8:1, dimmed text 2.9:1, `green` 4.3:1, and `yellow`, text in the default foreground and text in the background colour on the cursor bar 4.9:1. That is accepted, because it lasts only while the pointer rests on a selected click target. The highlights take the dimmed colour rather than the foreground so that they stay visible over the inverted cursor bar, whose background is the foreground unless its colours are exchanged.

### Why Roles Rather Than a Palette

A palette exposed to plugins is a palette plugins embed. Naming `red` in a plugin makes the colour a fact about that plugin, and a later decision to restyle `tx`, to offer a light theme, or to drop hue entirely then has to be made once per plugin. Naming `danger` leaves every one of those decisions with the theme.

It is also what keeps the look a decision of the theme rather than a restriction. That everything but state is greyscale is a property of one theme rather than a prohibition written into a layout rule. The three states show what that is worth: the default theme drew them as normal text at first, and giving them colours took no change to any plugin that names them.

A plugin can still set explicit colours on its own nodes, because a chart or a brand mark has colours that mean nothing as a role. Those are the plugin's, they do not follow the theme, and a plugin that uses them for state gives up what the variables would have given it.

### Why Plugins Cannot Restyle the Application

A plugin styles its own nodes, with variables or with explicit colours, and nothing else. The application's appearance belongs to the user: a plugin able to change the theme would change how every other plugin and the host's own screens look, which is not something approval could describe to a user. Who may change the theme itself is an open question whose first answer is the user, not a plugin.

### Why Only Printed Text Follows the Terminal's Colour Conventions

The colour-enablement order exists because a terminal belongs to someone else: it may be a pipe, it may not render colour, and the user may have said they want none. All of that describes a headless command's standard output, so printed text follows those conventions. None of it describes the application's own canvas, where `tx` knows exactly what it is drawing on. Consulting `NO_COLOR` there would let a variable set for unrelated terminal programs strip a theme the user chose.

### Why a Web Face Gets a Copy

A face draws with the browser's own styles, so it cannot name a role and leave the rest to the host. It gets the colours as custom properties named after the roles, and a face that uses them still says what a thing is rather than what it looks like. A copy is right for as long as there is one theme. Once a theme can be chosen, the copy would be wrong, and only then is an interface for reading the theme worth adding.

## Constraints

- A user-selectable theme, a theme name, a configuration key, and any persistence of a theme choice are out of scope for 3.0.0. There is one theme, and it is the default.
- A plugin cannot change the theme, the canvas, or how any other plugin or the host is drawn. It styles its own nodes with variables or explicit colours.
- There is no plugin-facing theme API and no theme capability. A plugin cannot read a resolved appearance, a canvas colour, or whether printed colour is enabled. The page of a web face holds a copy of the default theme's, not what is in effect.
- Underline, italic, strikethrough, and blink are out of scope; the appearance vocabulary is dim, bold, inverse, and one of the eight named hues — `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, and `white` — plus `gray`, nine in all. A variable cannot carry a background colour of its own; a node can, through the explicit colours [UI](../ui/) owns.
- Terminal capability detection beyond `TERM` being `dumb` is out of scope for printed text; `tx` does not probe the terminal.
- Per-surface variable sets, theme inheritance, cascading scopes, and any selector language are out of scope. There is one variable set and one theme per application.
- Runtime theme switching and re-drawing on a theme change are out of scope.
- Glyph choice is not a theme variable. The glyphs [Dialogs: Presentation](../dialogs/index.md#presentation) fixes remain part of that contract.

## Open Questions

- Whether a user SHOULD be able to select or adjust a theme through [Config](../config/) is undecided. It is the obvious eventual want and the only route to a different look; nothing here forecloses it.
- Whether a reduced-motion or high-contrast preference SHOULD be resolved by the theme, given both are accessibility decisions about appearance, is undecided.
- Whether `strong` and `muted` earn their place, or whether they collapse into `content`, is undecided; the grid's header and summary are their first users.
- Whether a variable a description names but this spec does not define SHOULD be a plugin failure rather than drawn as `content` is undecided. Drawing it as `content` favours a plugin written for a later `tx`; failing favours a plugin with a typing mistake. The published declarations already make the mistake a type error for an author who checks.
- How dimmed text that also carries a hue is drawn is undecided. The default theme never produces the combination.
- Whether the application SHOULD offer a light theme, or follow the platform's light or dark preference, is undecided.

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [UI](../ui/)
- [Dialogs](../dialogs/)
- [Grid](../grid/)
- [Config](../config/)
- [Web Faces](../web-faces/)
- [Change 0055: Theme the Application](../../changes/0055-theme-the-application.md)
- [Change 0062: Deliver Pointer Events](../../changes/0062-deliver-pointer-events.md)
- [Change 0063: Select and Copy Text](../../changes/0063-select-and-copy-text.md)
- [Change 0069: Open Links on Nodes](../../changes/0069-open-links-on-nodes.md)
- [Change 0097: Serve Web Faces](../../changes/0097-serve-web-faces.md)
- [Change 0107: Draw State in Colour](../../changes/0107-draw-state-in-colour.md)
- [Change 0112: Turn Off the Hover Highlight](../../changes/0112-turn-off-the-hover-highlight.md)
- [NO_COLOR](https://no-color.org/)
- [A Physiologically-based Model for Simulation of Color Vision Deficiency](https://doi.org/10.1109/TVCG.2009.113)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0055-theme-the-application](../../changes/0055-theme-the-application.md) |
| 2026-12-12 | Recorded the default theme's colours | [0055-theme-the-application](../../changes/0055-theme-the-application.md) |
| 2026-12-13 | Add highlights, and the hover highlight with its default colour | [0062-deliver-pointer-events](../../changes/0062-deliver-pointer-events.md) |
| 2026-12-13 | Add the selection highlight with its default colour | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | `chrome` names the address lines the host shows for links | [0069-open-links-on-nodes](../../changes/0069-open-links-on-nodes.md) |
| 2026-12-25 | The page of a web face carries a copy of the default theme's canvas colours; the host still offers no way to read a theme | [0097-serve-web-faces](../../changes/0097-serve-web-faces.md) |
| 2026-12-26 | A hue on the cursor bar is drawn in the background colour | [0107-draw-state-in-colour](../../changes/0107-draw-state-in-colour.md) |
| 2026-12-26 | The default theme draws `positive`, `caution` and `danger` in green, yellow and red that stay apart with colour vision deficiency | [0107-draw-state-in-colour](../../changes/0107-draw-state-in-colour.md) |
| 2026-12-26 | Every variable is drawn in the background colour on the cursor bar, inverted or not, and not only one with a hue | — |
| 2026-12-26 | Text of an inverted variable is drawn in the better of two colours on a background other than the bar's, and the active row of a select or grid select on a background in the bar's colour has the bar's two colours exchanged | — |
| 2026-12-27 | The hover highlight is laid over the topmost click target under the pointer unless that target turns it off | [0112-turn-off-the-hover-highlight](../../changes/0112-turn-off-the-hover-highlight.md) |
