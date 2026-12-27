# 0112: Turn Off the Hover Highlight

## Summary

A click target can set `highlight: false`, and then the host draws no hover highlight while it is the topmost target under the pointer. Its clicks, the pointing cursor and its `hover` events stay, so a plugin can draw feedback of its own. Implements the amended [UI: Pointer Input](../specs/ui/index.md#pointer-input) and [Theming: Highlights](../specs/theming/index.md#highlights).

**Spec:** [UI](../specs/ui/)
**Status:** complete
**Depends On:** 0062, 0069

## Motivation

- The host paints the theme's hover highlight over the whole area of every click target. That suits rows and tabs, but a large clickable area, such as a panel or a picture, lights up entirely.
- A plugin can already draw its own feedback from `hover` events, but the highlight is laid over it, and nothing turns the highlight off.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; the web target MUST be tested through the built bundle in a real browser engine.
- A target that turns its highlight off MUST be tested over another target and with a target nested in it, and MUST be tested to keep its clicks, its `enter` and `leave`, and the pointing cursor. A link and an image that turn it off MUST be tested to keep their address line and to open.
- A `highlight` that is not a boolean MUST be tested to fail the description, on a styled node and on an image.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Pointer Input](../specs/ui/index.md#pointer-input) and the `highlight` member of [UI: Description](../specs/ui/index.md#description) own the behavior this change implements. What implementing them requires of this change:

- A click target that does not set `highlight` MUST look as it did.
- Which target is highlighted MUST be decided in `tx-ui`, so it is the same on the desktop and on the web.
- `plugins/api/tx.d.ts` MUST gain `highlight` on the styled nodes and on images, in the same pull request as the host.
- The demonstration plugin MUST gain a target that turns its highlight off and draws its own feedback, whose click a key also does, and `docs/manual/plugins.md` MUST describe `highlight`.

## Design

Each click target carries whether it is highlighted. The pointer answers two questions about the frame drawn: which target is under it, and which target to highlight. The second is the first, unless that target turned its highlight off. The renderer shows the pointing cursor, and decides whether a movement needs a new frame, by the first, and lays the highlight by the second.

### Decisions

- **A boolean, not only `false`.** A plugin can compute the value, and `round` and `outline` already take `false` for what leaving them out means.
- **Every click target takes it, links and images included.** A picture that opens its full-size version is a large area too, and is tinted entirely. On a node that is not a click target the member is checked and does nothing, so a plugin may leave it in place while it adds and removes `click`.
- **Only the topmost target counts.** When it has no highlight, nothing beneath it lights up. Rejected: highlighting the next target beneath, which would point at a target the click does not reach.
- **Not inherited.** A button inside a large quiet area should still light up, and `click` itself is not inherited either.
- **No other look.** The theme alone decides how a highlight looks. A plugin that wants another look draws it from `hover` with `outline`, `bg` or a variable. The member can take more values later without breaking a plugin.

### Non-Goals

- Turning off the selection highlight.
- Letting a node choose a colour or a shape for the highlight.
- `click`, `hover` or `wheel` on an image. A container around it takes them.

## Tasks

- [x] `highlight` in the description, the pointer and the renderer, with tests in `tx-ui` and in the browser
- [x] The declarations, the demonstration plugin, the plugin guide and the specs

## Open Questions

None.

## References

- Specs: [UI: Pointer Input](../specs/ui/index.md#pointer-input), [Theming: Highlights](../specs/theming/index.md#highlights)
- Related changes: [0062-deliver-pointer-events](./0062-deliver-pointer-events.md), [0069-open-links-on-nodes](./0069-open-links-on-nodes.md)
